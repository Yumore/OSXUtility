use app_core::cancellation::CancellationToken;
use app_core::kudu_config::{resolve_settings_for_locale, setting_at_path, KuduSettingsProvider};
use app_core::kudu_system_cleaner::{
    validate_system_clean_request, validate_system_clean_scan, KuduSystemCleanExecutionResult,
    KuduSystemCleanItem, KuduSystemCleanProgress, KuduSystemCleanRetryResult,
    KuduSystemCleanScanResult, KuduSystemCleanTargetResult, KuduSystemCleanerProvider,
    KUDU_SYSTEM_CLEANER_DELETE_CONFIRMATION, KUDU_SYSTEM_CLEANER_MAX_ITEMS,
};
use app_core::operation_id::OperationId;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use sysinfo::{
    Pid, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, Signal, System, UpdateKind,
};

const MAX_SCAN_TARGETS: usize = 128;
const MAX_CHILD_SCAN_ROOTS: usize = 10_000;
const MAX_SCAN_DEPTH: usize = 50;
const MAX_SCAN_ENTRIES: usize = 250_000;
const MAX_SCAN_DURATION: Duration = Duration::from_secs(120);
const SCAN_PROGRESS_INTERVAL: Duration = Duration::from_millis(500);
const MAX_SKIP_RECENT_MINUTES: f64 = 525_600.0;
const DEFAULT_SKIP_RECENT_MINUTES: u64 = 60;
const MAX_RESULT_PATH_BYTES: usize = 32 * 1024;
const MAX_CACHED_CLEANUP_RETRIES: usize = 100;
const CLEANUP_RETRY_LIFETIME: Duration = Duration::from_secs(30 * 60);
const BROWSER_TERMINATION_TIMEOUT: Duration = Duration::from_secs(5);
const BROWSER_TERMINATION_POLL_INTERVAL: Duration = Duration::from_millis(50);

#[cfg(target_os = "macos")]
const KUDU_BROWSER_PROCESS_NAMES: &[&str] = &[
    "Google Chrome",
    "Microsoft Edge",
    "Brave Browser",
    "Vivaldi",
    "Opera",
    "firefox",
    "Arc",
    "Chromium",
    "Thorium",
    "Supermium",
    "Helium",
    "Cromite",
    "CatsXP",
    "LibreWolf",
    "Waterfox",
    "Floorp",
    "Zen Browser",
    "Safari",
];

#[cfg(target_os = "linux")]
const KUDU_BROWSER_PROCESS_NAMES: &[&str] = &[
    "google-chrome",
    "google-chrome-stable",
    "chromium",
    "chromium-browser",
    "msedge",
    "brave-browser",
    "vivaldi-bin",
    "opera",
    "firefox",
    "firefox-esr",
    "thorium",
    "thorium-browser",
    "supermium",
    "helium",
    "cromite",
    "catsxp",
    "librewolf",
    "waterfox",
    "floorp",
    "zen",
];
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
const KUDU_BROWSER_PROCESS_NAMES: &[&str] = &[];

#[cfg(target_os = "macos")]
const SYSTEM_RULES: &str =
    include_str!("../../../../../scripts/kudu/upstream/rules/darwin/system.json");
#[cfg(target_os = "linux")]
const SYSTEM_RULES: &str =
    include_str!("../../../../../scripts/kudu/upstream/rules/linux/system.json");
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
const SYSTEM_RULES: &str = "{}";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SystemRules {
    clean_targets: Vec<SystemTarget>,
    #[serde(default)]
    single_file_targets: Vec<SingleFileTarget>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SystemTarget {
    path: String,
    subcategory: String,
    #[serde(default)]
    needs_admin: bool,
    #[serde(default)]
    child_subdir: Option<String>,
    #[serde(default)]
    cleanup_action: Option<String>,
    #[serde(default)]
    cache_reset: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SingleFileTarget {
    path: String,
    subcategory: String,
}

/// POSIX Kudu system cleaner with identity-checked, recoverable candidate recycling.
pub struct PosixKuduSystemCleaner {
    settings: Arc<dyn KuduSettingsProvider>,
    scan: std::sync::Mutex<Option<PosixSystemCleanSession>>,
    retry_runs: std::sync::Mutex<HashMap<String, CleanupRetryRun>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct FileIdentity {
    device: u64,
    inode: u64,
    size: u64,
    modified_seconds: i64,
    modified_nanoseconds: i64,
    changed_seconds: i64,
    changed_nanoseconds: i64,
    links: u64,
}

impl FileIdentity {
    fn from_metadata(metadata: &fs::Metadata) -> Option<Self> {
        (metadata.is_file() && !metadata.file_type().is_symlink()).then(|| Self {
            device: metadata.dev(),
            inode: metadata.ino(),
            size: metadata.len(),
            modified_seconds: metadata.mtime(),
            modified_nanoseconds: metadata.mtime_nsec(),
            changed_seconds: metadata.ctime(),
            changed_nanoseconds: metadata.ctime_nsec(),
            links: metadata.nlink(),
        })
    }

    fn matches(self, metadata: &fs::Metadata) -> bool {
        Self::from_metadata(metadata) == Some(self)
    }

    fn matches_same_file(self, metadata: &fs::Metadata) -> bool {
        Self::from_metadata(metadata).is_some_and(|current| {
            self.device == current.device
                && self.inode == current.inode
                && self.size == current.size
                && self.modified_seconds == current.modified_seconds
                && self.modified_nanoseconds == current.modified_nanoseconds
        })
    }

    fn matches_after_link(self, metadata: &fs::Metadata) -> bool {
        self.matches_same_file(metadata) && self.links.checked_add(1) == Some(metadata.nlink())
    }
}

#[derive(Clone)]
struct PosixSystemCleanCandidate {
    item: KuduSystemCleanItem,
    identity: FileIdentity,
}

#[derive(Clone)]
struct PosixSystemCleanSession {
    scan_id: String,
    candidates: HashMap<String, PosixSystemCleanCandidate>,
}

#[derive(Clone)]
struct CleanupRetryRun {
    scan_id: String,
    ids: Vec<String>,
    expires_at: Instant,
}

#[derive(Clone)]
struct BrowserProcessSnapshot {
    pid: Pid,
    name: String,
    start_time: u64,
}

impl PosixKuduSystemCleaner {
    pub fn new(settings: Arc<dyn KuduSettingsProvider>) -> Self {
        Self {
            settings,
            scan: std::sync::Mutex::new(None),
            retry_runs: std::sync::Mutex::new(HashMap::new()),
        }
    }

    fn cleanup_settings(&self) -> Result<(Duration, Vec<String>, bool), String> {
        let config = self.settings.read_config()?;
        let settings =
            resolve_settings_for_locale(config, self.settings.system_locale().as_deref())?;
        let minutes = setting_at_path(&settings, "cleaner.skipRecentMinutes")
            .and_then(serde_json::Value::as_f64)
            .filter(|minutes| minutes.is_finite() && *minutes >= 0.0)
            .map(|minutes| minutes.min(MAX_SKIP_RECENT_MINUTES))
            .unwrap_or(DEFAULT_SKIP_RECENT_MINUTES as f64);
        let close_browsers = setting_at_path(&settings, "cleaner.closeBrowsersBeforeClean")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let exclusions = setting_at_path(&settings, "exclusions")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| "Kudu 设置 exclusions 必须是字符串数组。".to_owned())?
            .iter()
            .map(|entry| {
                entry
                    .as_str()
                    .filter(|value| !value.trim().is_empty())
                    .map(str::to_owned)
                    .ok_or_else(|| "Kudu 设置 exclusions 包含无效项目。".to_owned())
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok((
            Duration::from_secs_f64(minutes * 60.0),
            expand_exclusions(&exclusions),
            close_browsers,
        ))
    }
}

impl KuduSystemCleanerProvider for PosixKuduSystemCleaner {
    fn scan(
        &self,
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduSystemCleanProgress),
    ) -> Result<KuduSystemCleanScanResult, String> {
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            let _ = (cancellation, progress);
            return Err("Kudu POSIX 系统清理扫描仅支持 macOS 和 Linux。".to_owned());
        }

        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            let started = Instant::now();
            let rules: SystemRules = serde_json::from_str(SYSTEM_RULES)
                .map_err(|error| format!("解析 Kudu POSIX 系统清理规则失败：{error}"))?;
            let total_targets = rules
                .clean_targets
                .len()
                .saturating_add(rules.single_file_targets.len());
            if total_targets == 0 || total_targets > MAX_SCAN_TARGETS {
                return Err("Kudu POSIX 系统清理目标数量无效或超过安全上限。".to_owned());
            }
            if rules
                .clean_targets
                .iter()
                .map(|target| target.subcategory.as_str())
                .chain(
                    rules
                        .single_file_targets
                        .iter()
                        .map(|target| target.subcategory.as_str()),
                )
                .any(|subcategory| subcategory.is_empty() || subcategory.len() > 200)
            {
                return Err("Kudu POSIX 系统清理规则包含无效目标名称。".to_owned());
            }

            let (skip_recent_duration, exclusions, _) = self.cleanup_settings()?;
            *self
                .scan
                .lock()
                .map_err(|_| "Kudu POSIX 系统清理扫描状态锁已损坏。".to_owned())? = None;
            self.retry_runs
                .lock()
                .map_err(|_| "Kudu POSIX 清理收据重试缓存锁已损坏。".to_owned())?
                .clear();
            let cutoff = SystemTime::now()
                .checked_sub(skip_recent_duration)
                .unwrap_or(UNIX_EPOCH);
            let mut context = ScanContext {
                started,
                cancellation,
                progress,
                total_targets,
                entries_seen: 0,
                items_found: 0,
                bytes_found: 0,
                completed_targets: 0,
                last_progress: Instant::now(),
                current_path: String::new(),
                exclusions,
                candidates: HashMap::new(),
            };
            let mut result = KuduSystemCleanScanResult {
                scan_id: OperationId::new().to_string(),
                native_managed_actions_allowed: false,
                ..KuduSystemCleanScanResult::default()
            };
            let mut unsupported = HashSet::new();

            for target in &rules.clean_targets {
                context.checkpoint(&target.path)?;
                if target.cleanup_action.is_some() {
                    add_unsupported(&mut result, &mut unsupported, &target.subcategory);
                    context.complete_target(&target.path);
                    continue;
                }
                if target.needs_admin {
                    result
                        .skipped_for_elevation
                        .push(target.subcategory.clone());
                    context.complete_target(&target.path);
                    continue;
                }

                let mut target_result = KuduSystemCleanTargetResult {
                    subcategory: target.subcategory.clone(),
                    optional_cache_reset: target.cache_reset,
                    ..KuduSystemCleanTargetResult::default()
                };
                let scan_status = match resolve_rule_path(&target.path) {
                    Ok(root) => {
                        let roots = match target.child_subdir.as_deref() {
                            Some(child_subdir) => {
                                resolve_child_roots(&root, child_subdir, &mut context)?
                            }
                            None => resolve_single_root(&root),
                        };
                        match roots {
                            Ok(roots) if !roots.is_empty() => {
                                let mut complete = true;
                                for root in roots {
                                    complete &= scan_root(
                                        &root,
                                        &target.subcategory,
                                        cutoff,
                                        &mut target_result,
                                        &mut context,
                                    )?;
                                }
                                complete
                            }
                            Ok(_) | Err(_) => false,
                        }
                    }
                    Err(_) => false,
                };
                if !scan_status {
                    add_unsupported(&mut result, &mut unsupported, &target.subcategory);
                }
                // Keep empty successful targets: an empty result is meaningful only when the
                // target was actually reached and traversed without an unsupported condition.
                if scan_status || !target_result.items.is_empty() {
                    result.targets.push(target_result);
                }
                context.complete_target(&target.path);
            }

            for target in &rules.single_file_targets {
                context.checkpoint(&target.path)?;
                match resolve_rule_path(&target.path) {
                    Ok(path) => {
                        match scan_single_file(&path, &target.subcategory, cutoff, &mut context)? {
                            SingleFileScan::Found(item) => {
                                let mut target_result = KuduSystemCleanTargetResult {
                                    subcategory: target.subcategory.clone(),
                                    ..KuduSystemCleanTargetResult::default()
                                };
                                add_item(&mut target_result, item, &mut context)?;
                                result.targets.push(target_result);
                            }
                            SingleFileScan::RecentlyModified | SingleFileScan::Excluded => {
                                result.targets.push(KuduSystemCleanTargetResult {
                                    subcategory: target.subcategory.clone(),
                                    ..KuduSystemCleanTargetResult::default()
                                });
                            }
                            SingleFileScan::Unsupported => {
                                add_unsupported(&mut result, &mut unsupported, &target.subcategory);
                            }
                        }
                    }
                    Err(_) => {
                        add_unsupported(&mut result, &mut unsupported, &target.subcategory);
                    }
                }
                context.complete_target(&target.path);
            }

            let last_path = context.current_path.clone();
            context.checkpoint(&last_path)?;
            context.emit_progress();
            result.duration_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
            validate_system_clean_scan(&result)?;
            *self
                .scan
                .lock()
                .map_err(|_| "Kudu POSIX 系统清理扫描状态锁已损坏。".to_owned())? =
                Some(PosixSystemCleanSession {
                    scan_id: result.scan_id.clone(),
                    candidates: context.candidates,
                });
            Ok(result)
        }
    }

    fn recycle_selected(
        &self,
        scan_id: &str,
        ids: &[String],
        confirmation: &str,
        close_browsers_before_clean: bool,
    ) -> Result<KuduSystemCleanExecutionResult, String> {
        validate_system_clean_request(scan_id, ids, confirmation)?;
        let session = self
            .scan
            .lock()
            .map_err(|_| "Kudu POSIX 系统清理扫描状态锁已损坏。".to_owned())?
            .clone()
            .ok_or_else(|| "Kudu POSIX 系统清理扫描已过期，请重新扫描。".to_owned())?;
        if session.scan_id != scan_id {
            return Err("Kudu POSIX 系统清理扫描会话已过期，请重新扫描。".to_owned());
        }
        let (skip_recent_duration, exclusions, _) = self.cleanup_settings()?;
        let current_cutoff = SystemTime::now()
            .checked_sub(skip_recent_duration)
            .unwrap_or(UNIX_EPOCH);
        let mut unique = HashSet::new();
        let mut selected = Vec::with_capacity(ids.len());
        for id in ids {
            if !unique.insert(id) {
                return Err(format!("清理候选 {id} 重复，已拒绝处置。"));
            }
            let candidate = session
                .candidates
                .get(id)
                .ok_or_else(|| format!("清理候选 {id} 不属于当前扫描会话。"))?;
            selected.push(candidate.clone());
        }

        let mut result = KuduSystemCleanExecutionResult::default();
        if close_browsers_before_clean {
            let (terminated, failures) = close_posix_browser_processes();
            result.browser_processes_terminated = terminated;
            result.browser_process_termination_failures = failures;
        }
        for candidate in selected {
            let path = PathBuf::from(&candidate.item.path);
            let scan_cutoff = system_time_from_unix_ms(candidate.item.recency_cutoff_unix_ms);
            let cutoff = current_cutoff.min(scan_cutoff);
            match recycle_candidate(&path, &candidate, &exclusions, cutoff) {
                Ok(()) => {
                    result.bytes_recovered = result
                        .bytes_recovered
                        .saturating_add(candidate.item.size_bytes);
                    result.recycled_ids.push(candidate.item.id);
                }
                Err(error) => result.failed.push((candidate.item.id, error)),
            }
        }
        if let Ok(mut active) = self.scan.lock() {
            if let Some(active) = active.as_mut().filter(|active| active.scan_id == scan_id) {
                for id in &result.recycled_ids {
                    active.candidates.remove(id);
                }
            }
        }
        Ok(result)
    }

    fn cache_failed_cleanup_receipt(&self, receipt_id: &str, scan_id: &str, failed_ids: &[String]) {
        if !app_core::kudu_history::valid_receipt_id(receipt_id) || failed_ids.is_empty() {
            return;
        }
        let Ok(session) = self.scan.lock() else {
            return;
        };
        let Some(session) = session
            .as_ref()
            .filter(|session| session.scan_id == scan_id)
        else {
            return;
        };
        let ids = failed_ids
            .iter()
            .filter(|id| session.candidates.contains_key(*id))
            .cloned()
            .collect::<HashSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        if ids.is_empty() {
            return;
        }
        let Ok(mut runs) = self.retry_runs.lock() else {
            return;
        };
        let now = Instant::now();
        runs.retain(|_, run| run.expires_at > now);
        runs.insert(
            receipt_id.to_owned(),
            CleanupRetryRun {
                scan_id: scan_id.to_owned(),
                ids,
                expires_at: now + CLEANUP_RETRY_LIFETIME,
            },
        );
        while runs.len() > MAX_CACHED_CLEANUP_RETRIES {
            let oldest = runs
                .iter()
                .min_by_key(|(_, run)| run.expires_at)
                .map(|(id, _)| id.clone());
            if let Some(oldest) = oldest {
                runs.remove(&oldest);
            } else {
                break;
            }
        }
    }

    fn cleanup_receipt_retryable_count(&self, receipt_id: &str) -> usize {
        let Ok(session) = self.scan.lock() else {
            return 0;
        };
        let Some(session) = session.as_ref() else {
            return 0;
        };
        let Ok(mut runs) = self.retry_runs.lock() else {
            return 0;
        };
        let now = Instant::now();
        runs.retain(|_, run| run.expires_at > now);
        let Some(run) = runs
            .get(receipt_id)
            .filter(|run| run.scan_id == session.scan_id)
        else {
            return 0;
        };
        run.ids
            .iter()
            .filter(|id| session.candidates.contains_key(*id))
            .count()
    }

    fn retry_cleanup_receipt(
        &self,
        receipt_id: &str,
        confirmed: bool,
    ) -> Result<KuduSystemCleanRetryResult, String> {
        if !confirmed {
            return Err("重试清理收据需要用户明确确认。".to_owned());
        }
        if !app_core::kudu_history::valid_receipt_id(receipt_id) {
            return Err("清理收据 ID 无效。".to_owned());
        }
        let (scan_id, candidates) = {
            let session = self
                .scan
                .lock()
                .map_err(|_| "Kudu POSIX 扫描状态锁已损坏。".to_owned())?;
            let session = session
                .as_ref()
                .ok_or_else(|| "清理扫描已过期，请重新扫描。".to_owned())?;
            let mut runs = self
                .retry_runs
                .lock()
                .map_err(|_| "Kudu POSIX 清理收据缓存锁已损坏。".to_owned())?;
            let now = Instant::now();
            runs.retain(|_, run| run.expires_at > now);
            let run = runs
                .get(receipt_id)
                .ok_or_else(|| "清理收据重试期限已过，或失败候选已失效。".to_owned())?;
            if run.scan_id != session.scan_id {
                return Err("清理收据对应的扫描会话已过期，请重新扫描。".to_owned());
            }
            let candidates = run
                .ids
                .iter()
                .filter_map(|id| session.candidates.get(id).cloned())
                .collect::<Vec<_>>();
            if candidates.is_empty() {
                return Err("失败候选已失效，请重新扫描。".to_owned());
            }
            (session.scan_id.clone(), candidates)
        };
        let items = candidates
            .iter()
            .map(|candidate| candidate.item.clone())
            .collect::<Vec<_>>();
        let ids = candidates
            .iter()
            .map(|candidate| candidate.item.id.clone())
            .collect::<Vec<_>>();
        let close_browsers = self
            .cleanup_settings()
            .map(|(_, _, close_browsers)| close_browsers)
            .unwrap_or(false);
        let execution = self.recycle_selected(
            &scan_id,
            &ids,
            KUDU_SYSTEM_CLEANER_DELETE_CONFIRMATION,
            close_browsers,
        )?;
        Ok(KuduSystemCleanRetryResult {
            scan_id,
            items,
            execution,
        })
    }

    fn clear_cleanup_receipt_retries(&self) {
        if let Ok(mut runs) = self.retry_runs.lock() {
            runs.clear();
        }
    }
}

fn close_posix_browser_processes() -> (Vec<String>, Vec<(String, String)>) {
    let refresh_kind = ProcessRefreshKind::nothing()
        .with_user(UpdateKind::Always)
        .without_tasks();
    let current_user = unsafe { libc::getuid() };
    let mut system = match System::new() {
        Ok(system) => system,
        Err(error) => {
            return (
                Vec::new(),
                vec![(
                    "浏览器进程列表".to_owned(),
                    format!("读取进程列表失败：{error}"),
                )],
            );
        }
    };
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, refresh_kind);

    let mut terminated = Vec::new();
    let mut failures = Vec::new();
    let mut candidates = Vec::new();
    for (pid, process) in system.processes() {
        let name = process.name().to_string_lossy().into_owned();
        if !KUDU_BROWSER_PROCESS_NAMES.contains(&name.as_str()) {
            continue;
        }
        let display_name = format!("{name} (PID {pid})");
        if !process
            .user_id()
            .is_some_and(|user_id| **user_id == current_user)
        {
            failures.push((
                display_name,
                "无法验证该浏览器属于当前用户，已跳过。".to_owned(),
            ));
            continue;
        }
        if process.start_time() == 0 {
            failures.push((
                display_name,
                "无法验证浏览器进程启动时间，已跳过。".to_owned(),
            ));
            continue;
        }
        candidates.push(BrowserProcessSnapshot {
            pid: *pid,
            name,
            start_time: process.start_time(),
        });
    }

    let mut pending = Vec::new();
    for candidate in candidates {
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[candidate.pid]),
            true,
            refresh_kind,
        );
        let display_name = browser_process_display_name(&candidate);
        let Some(process) = system.process(candidate.pid) else {
            terminated.push(display_name);
            continue;
        };
        if process.start_time() != candidate.start_time {
            terminated.push(display_name);
            continue;
        }
        if !browser_process_matches(process, &candidate, current_user) {
            failures.push((display_name, "浏览器进程身份已变化，已跳过。".to_owned()));
            continue;
        }
        match process.kill_with(Signal::Term) {
            Some(true) => pending.push(candidate),
            Some(false) => failures.push((display_name, "发送浏览器终止信号失败。".to_owned())),
            None => failures.push((display_name, "当前平台不支持浏览器终止信号。".to_owned())),
        }
    }

    let deadline = Instant::now() + BROWSER_TERMINATION_TIMEOUT;
    while !pending.is_empty() && Instant::now() < deadline {
        let pids = pending
            .iter()
            .map(|candidate| candidate.pid)
            .collect::<Vec<_>>();
        system.refresh_processes_specifics(ProcessesToUpdate::Some(&pids), true, refresh_kind);
        let mut remaining = Vec::new();
        for candidate in pending {
            match system.process(candidate.pid) {
                None => terminated.push(browser_process_display_name(&candidate)),
                Some(process)
                    if process.start_time() != candidate.start_time
                        || matches!(
                            process.status(),
                            ProcessStatus::Zombie | ProcessStatus::Dead
                        ) =>
                {
                    terminated.push(browser_process_display_name(&candidate));
                }
                Some(_) => remaining.push(candidate),
            }
        }
        pending = remaining;
        if !pending.is_empty() {
            std::thread::sleep(BROWSER_TERMINATION_POLL_INTERVAL);
        }
    }
    for candidate in pending {
        failures.push((
            browser_process_display_name(&candidate),
            "浏览器进程未在 5 秒内退出。".to_owned(),
        ));
    }
    (terminated, failures)
}

fn browser_process_matches(
    process: &sysinfo::Process,
    candidate: &BrowserProcessSnapshot,
    current_user: libc::uid_t,
) -> bool {
    process.start_time() == candidate.start_time
        && process.name().to_string_lossy() == candidate.name
        && process
            .user_id()
            .is_some_and(|user_id| **user_id == current_user)
}

fn browser_process_display_name(candidate: &BrowserProcessSnapshot) -> String {
    format!("{} (PID {})", candidate.name, candidate.pid)
}

struct ScanContext<'a> {
    started: Instant,
    cancellation: &'a CancellationToken,
    progress: &'a dyn Fn(KuduSystemCleanProgress),
    total_targets: usize,
    entries_seen: usize,
    items_found: usize,
    bytes_found: u64,
    completed_targets: usize,
    last_progress: Instant,
    current_path: String,
    exclusions: Vec<String>,
    candidates: HashMap<String, PosixSystemCleanCandidate>,
}

impl ScanContext<'_> {
    fn checkpoint(&mut self, path: &str) -> Result<(), String> {
        if self.cancellation.is_cancelled() {
            return Err("Kudu POSIX 系统清理扫描已取消。".to_owned());
        }
        if self.started.elapsed() >= MAX_SCAN_DURATION {
            return Err("Kudu POSIX 系统清理扫描超过 120 秒安全上限。".to_owned());
        }
        self.current_path = path.to_owned();
        if self.last_progress.elapsed() >= SCAN_PROGRESS_INTERVAL {
            self.emit_progress();
        }
        Ok(())
    }

    fn count_entry(&mut self, path: &Path) -> Result<(), String> {
        self.entries_seen = self.entries_seen.saturating_add(1);
        if self.entries_seen > MAX_SCAN_ENTRIES {
            return Err("Kudu POSIX 系统清理扫描超过 250,000 个目录项安全上限。".to_owned());
        }
        self.checkpoint(&path.to_string_lossy())
    }

    fn complete_target(&mut self, path: &str) {
        self.completed_targets = self.completed_targets.saturating_add(1);
        if !path.is_empty() {
            self.current_path = path.to_owned();
        }
        self.emit_progress();
    }

    fn emit_progress(&mut self) {
        (self.progress)(KuduSystemCleanProgress {
            current_path: self.current_path.clone(),
            completed_targets: self.completed_targets,
            total_targets: self.total_targets,
            items_found: self.items_found,
            bytes_found: self.bytes_found,
        });
        self.last_progress = Instant::now();
    }
}

fn add_unsupported(
    result: &mut KuduSystemCleanScanResult,
    seen: &mut HashSet<String>,
    subcategory: &str,
) {
    if seen.insert(subcategory.to_owned()) {
        result.unsupported_targets.push(subcategory.to_owned());
    }
}

fn resolve_rule_path(rule_path: &str) -> Result<PathBuf, String> {
    let home = if rule_path.contains("${HOME}")
        || rule_path.contains("${LIBRARY}")
        || rule_path.contains("${CACHES}")
        || rule_path.contains("${CACHE}")
    {
        Some(absolute_env_path("HOME")?)
    } else {
        None
    };
    #[cfg(target_os = "macos")]
    let library = home.as_ref().map(|home| home.join("Library"));
    #[cfg(target_os = "macos")]
    let caches = library.as_ref().map(|library| library.join("Caches"));
    #[cfg(target_os = "linux")]
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| home.as_ref().map(|home| home.join(".cache")));
    let temp = std::env::var_os("TMPDIR")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(std::env::temp_dir);

    let mut expanded = rule_path.to_owned();
    if let Some(home) = &home {
        expanded = expanded.replace("${HOME}", &home.to_string_lossy());
    }
    expanded = expanded.replace("${TMPDIR}", &temp.to_string_lossy());
    #[cfg(target_os = "macos")]
    {
        if let Some(library) = &library {
            expanded = expanded.replace("${LIBRARY}", &library.to_string_lossy());
        }
        if let Some(caches) = &caches {
            expanded = expanded.replace("${CACHES}", &caches.to_string_lossy());
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(cache) = &cache {
            expanded = expanded.replace("${CACHE}", &cache.to_string_lossy());
        }
    }
    if expanded.contains("${") {
        return Err("Kudu POSIX 系统清理规则包含不支持的路径变量。".to_owned());
    }
    let path = PathBuf::from(expanded);
    validate_absolute_path(&path)?;
    Ok(path)
}

fn absolute_env_path(name: &str) -> Result<PathBuf, String> {
    let path = std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| format!("无法解析 Kudu POSIX 系统清理路径变量 {name}。"))?;
    validate_absolute_path(&path)?;
    Ok(path)
}

fn validate_absolute_path(path: &Path) -> Result<(), String> {
    if !path.is_absolute()
        || path == Path::new("/")
        || path.to_string_lossy().len() > MAX_RESULT_PATH_BYTES
        || path.components().any(|component| {
            matches!(
                component,
                Component::CurDir | Component::ParentDir | Component::Prefix(_)
            )
        })
    {
        return Err("Kudu POSIX 系统清理目标路径不是安全的绝对路径。".to_owned());
    }
    Ok(())
}

fn validate_relative_subdirectory(value: &str) -> Result<Vec<&str>, String> {
    let path = Path::new(value);
    if value.is_empty() || path.is_absolute() {
        return Err("Kudu POSIX 子目录规则无效。".to_owned());
    }
    let mut components = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(name) => components.push(
                name.to_str()
                    .filter(|name| !name.is_empty())
                    .ok_or_else(|| "Kudu POSIX 子目录规则包含无效名称。".to_owned())?,
            ),
            _ => return Err("Kudu POSIX 子目录规则包含不安全路径组件。".to_owned()),
        }
    }
    if components.is_empty() {
        return Err("Kudu POSIX 子目录规则无效。".to_owned());
    }
    Ok(components)
}

fn resolve_single_root(root: &Path) -> Result<Vec<PathBuf>, String> {
    let metadata = fs::symlink_metadata(root).map_err(|_| "扫描根目录不可用。".to_owned())?;
    if metadata.file_type().is_symlink() {
        return Err("扫描根目录是符号链接。".to_owned());
    }
    let canonical = fs::canonicalize(root).map_err(|_| "无法解析扫描根目录。".to_owned())?;
    validate_absolute_path(&canonical)?;
    let canonical_metadata =
        fs::symlink_metadata(&canonical).map_err(|_| "无法复核扫描根目录。".to_owned())?;
    if canonical_metadata.file_type().is_symlink()
        || !(canonical_metadata.is_dir() || canonical_metadata.is_file())
    {
        return Err("扫描根目录不是普通文件或目录。".to_owned());
    }
    Ok(vec![canonical])
}

fn resolve_child_roots(
    root: &Path,
    child_subdir: &str,
    context: &mut ScanContext<'_>,
) -> Result<Result<Vec<PathBuf>, String>, String> {
    let child_components = validate_relative_subdirectory(child_subdir)?;
    let root_metadata = match fs::symlink_metadata(root) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => metadata,
        _ => return Ok(Err("子目录扫描根目录不可用。".to_owned())),
    };
    drop(root_metadata);
    let canonical_root = match fs::canonicalize(root) {
        Ok(path) => path,
        Err(_) => return Ok(Err("无法解析子目录扫描根目录。".to_owned())),
    };
    if validate_absolute_path(&canonical_root).is_err() {
        return Ok(Err("拒绝扫描文件系统根目录。".to_owned()));
    }
    if !fs::symlink_metadata(&canonical_root)
        .is_ok_and(|metadata| metadata.is_dir() && !metadata.file_type().is_symlink())
    {
        return Ok(Err("子目录扫描根目录类型或链接状态无效。".to_owned()));
    }
    let entries = match fs::read_dir(&canonical_root) {
        Ok(entries) => entries,
        Err(_) => return Ok(Err("无法枚举子目录扫描根目录。".to_owned())),
    };
    let mut roots = Vec::new();
    let mut incomplete = false;
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => {
                incomplete = true;
                continue;
            }
        };
        let path = entry.path();
        context.count_entry(&path)?;
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(_) => {
                incomplete = true;
                continue;
            }
        };
        if metadata.file_type().is_symlink() {
            incomplete = true;
            continue;
        }
        if !metadata.is_dir() {
            continue;
        }
        let mut candidate = path;
        let mut candidate_valid = true;
        for component in &child_components {
            candidate.push(component);
            match fs::symlink_metadata(&candidate) {
                Ok(metadata) if metadata.file_type().is_symlink() => {
                    incomplete = true;
                    candidate_valid = false;
                    break;
                }
                Ok(metadata) if metadata.is_dir() => {}
                Ok(_) => {
                    candidate_valid = false;
                    break;
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    candidate_valid = false;
                    break;
                }
                Err(_) => {
                    incomplete = true;
                    candidate_valid = false;
                    break;
                }
            }
        }
        if !candidate_valid {
            continue;
        }
        let canonical = match fs::canonicalize(&candidate) {
            Ok(path)
                if path.starts_with(&canonical_root) && validate_absolute_path(&path).is_ok() =>
            {
                path
            }
            _ => {
                incomplete = true;
                continue;
            }
        };
        roots.push(canonical);
        if roots.len() > MAX_CHILD_SCAN_ROOTS {
            return Err("Kudu POSIX 子目录扫描超过 10,000 个目标安全上限。".to_owned());
        }
    }
    roots.sort();
    roots.dedup();
    if incomplete || roots.is_empty() {
        return Ok(Err("部分子目录不可访问或没有可确认的扫描目标。".to_owned()));
    }
    Ok(Ok(roots))
}

fn scan_root(
    root: &Path,
    subcategory: &str,
    cutoff: SystemTime,
    target: &mut KuduSystemCleanTargetResult,
    context: &mut ScanContext<'_>,
) -> Result<bool, String> {
    context.checkpoint(&root.to_string_lossy())?;
    if is_excluded_path(root, &context.exclusions) {
        return Ok(true);
    }
    let metadata = match fs::symlink_metadata(root) {
        Ok(metadata) if !metadata.file_type().is_symlink() => metadata,
        _ => return Ok(false),
    };
    if metadata.is_file() {
        match is_old_enough(&metadata, cutoff) {
            Some(true) => {
                let item = item_from_metadata(root, subcategory, &metadata, cutoff)?;
                add_item(target, item, context)?;
            }
            Some(false) => {}
            None => return Ok(false),
        }
        return Ok(true);
    }
    if !metadata.is_dir() {
        return Ok(false);
    }
    scan_directory(root, root, subcategory, cutoff, 0, target, context)
}

fn scan_directory(
    scan_root: &Path,
    directory: &Path,
    subcategory: &str,
    cutoff: SystemTime,
    depth: usize,
    target: &mut KuduSystemCleanTargetResult,
    context: &mut ScanContext<'_>,
) -> Result<bool, String> {
    if depth >= MAX_SCAN_DEPTH {
        return Err("Kudu POSIX 系统清理扫描达到 50 层深度安全上限。".to_owned());
    }
    context.checkpoint(&directory.to_string_lossy())?;
    let canonical_directory = match fs::canonicalize(directory) {
        Ok(path) if path.starts_with(scan_root) => path,
        _ => return Ok(false),
    };
    let directory_metadata = match fs::symlink_metadata(&canonical_directory) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => metadata,
        _ => return Ok(false),
    };
    drop(directory_metadata);
    let entries = match fs::read_dir(&canonical_directory) {
        Ok(entries) => entries,
        Err(_) => return Ok(false),
    };
    let mut complete = true;
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => {
                complete = false;
                continue;
            }
        };
        let path = entry.path();
        context.count_entry(&path)?;
        if is_excluded_path(&path, &context.exclusions) {
            continue;
        }
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(_) => {
                complete = false;
                continue;
            }
        };
        if metadata.file_type().is_symlink() {
            complete = false;
            continue;
        }
        if metadata.is_dir() {
            complete &= scan_directory(
                scan_root,
                &path,
                subcategory,
                cutoff,
                depth + 1,
                target,
                context,
            )?;
        } else if metadata.is_file() {
            match is_old_enough(&metadata, cutoff) {
                Some(true) => {
                    let item = item_from_metadata(&path, subcategory, &metadata, cutoff)?;
                    add_item(target, item, context)?;
                }
                Some(false) => {}
                None => complete = false,
            }
        } else {
            complete = false;
        }
    }
    Ok(complete)
}

fn scan_single_file(
    path: &Path,
    subcategory: &str,
    cutoff: SystemTime,
    context: &mut ScanContext<'_>,
) -> Result<SingleFileScan, String> {
    context.checkpoint(&path.to_string_lossy())?;
    if is_excluded_resolved(path, &context.exclusions) {
        return Ok(SingleFileScan::Excluded);
    }
    context.entries_seen = context.entries_seen.saturating_add(1);
    if context.entries_seen > MAX_SCAN_ENTRIES {
        return Err("Kudu POSIX 系统清理扫描超过 250,000 个目录项安全上限。".to_owned());
    }
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => metadata,
        _ => return Ok(SingleFileScan::Unsupported),
    };
    match is_old_enough(&metadata, cutoff) {
        Some(false) => return Ok(SingleFileScan::RecentlyModified),
        None => return Ok(SingleFileScan::Unsupported),
        Some(true) => {}
    }
    let canonical = match fs::canonicalize(path) {
        Ok(path) if validate_absolute_path(&path).is_ok() => path,
        _ => return Ok(SingleFileScan::Unsupported),
    };
    let canonical_metadata = match fs::symlink_metadata(&canonical) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => metadata,
        _ => return Ok(SingleFileScan::Unsupported),
    };
    item_from_metadata(&canonical, subcategory, &canonical_metadata, cutoff)
        .map(SingleFileScan::Found)
}

enum SingleFileScan {
    Found(PosixSystemCleanCandidate),
    RecentlyModified,
    Excluded,
    Unsupported,
}

fn is_old_enough(metadata: &fs::Metadata, cutoff: SystemTime) -> Option<bool> {
    metadata.modified().ok().map(|modified| modified <= cutoff)
}

fn item_from_metadata(
    path: &Path,
    subcategory: &str,
    metadata: &fs::Metadata,
    cutoff: SystemTime,
) -> Result<PosixSystemCleanCandidate, String> {
    let path = path
        .to_str()
        .ok_or_else(|| "Kudu POSIX 系统清理候选路径不是有效 UTF-8，已跳过该目标。".to_owned())?;
    if path.is_empty() || path.len() > MAX_RESULT_PATH_BYTES || subcategory.len() > 200 {
        return Err("Kudu POSIX 系统清理候选超出结果字段上限。".to_owned());
    }
    let identity = FileIdentity::from_metadata(metadata)
        .ok_or_else(|| "Kudu POSIX 清理候选不是普通文件。".to_owned())?;
    let item = KuduSystemCleanItem {
        id: OperationId::new().to_string(),
        subcategory: subcategory.to_owned(),
        path: path.to_owned(),
        size_bytes: metadata.len(),
        modified_unix_ms: metadata
            .modified()
            .ok()
            .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis().min(u128::from(u64::MAX)) as u64)
            .unwrap_or_default(),
        recency_cutoff_unix_ms: system_time_unix_ms(&cutoff),
        bypass_recency_cutoff: false,
        selected: false,
    };
    Ok(PosixSystemCleanCandidate { item, identity })
}

fn add_item(
    target: &mut KuduSystemCleanTargetResult,
    candidate: PosixSystemCleanCandidate,
    context: &mut ScanContext<'_>,
) -> Result<(), String> {
    if context.items_found >= KUDU_SYSTEM_CLEANER_MAX_ITEMS {
        return Err("Kudu POSIX 系统清理扫描结果超过 100,000 项安全上限。".to_owned());
    }
    target.total_size_bytes = target
        .total_size_bytes
        .saturating_add(candidate.item.size_bytes);
    context.items_found = context.items_found.saturating_add(1);
    context.bytes_found = context
        .bytes_found
        .saturating_add(candidate.item.size_bytes);
    context
        .candidates
        .insert(candidate.item.id.clone(), candidate.clone());
    target.items.push(candidate.item);
    Ok(())
}

fn expand_exclusions(exclusions: &[String]) -> Vec<String> {
    let mut expanded = exclusions.iter().cloned().collect::<HashSet<_>>();
    for exclusion in exclusions {
        if exclusion.starts_with("*.") {
            continue;
        }
        if let Some(real) = canonicalize_longest_prefix(Path::new(exclusion)) {
            expanded.insert(real.to_string_lossy().into_owned());
        }
    }
    expanded.into_iter().collect()
}

fn canonicalize_longest_prefix(path: &Path) -> Option<PathBuf> {
    let mut current = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(path)
    };
    let mut missing = Vec::new();
    loop {
        match fs::canonicalize(&current) {
            Ok(real) => {
                for component in missing.iter().rev() {
                    current = real.join(component);
                }
                return Some(current);
            }
            Err(_) => {
                let name = current.file_name()?.to_os_string();
                missing.push(name);
                if !current.pop() {
                    return None;
                }
            }
        }
    }
}

fn is_excluded_path(path: &Path, exclusions: &[String]) -> bool {
    let candidate = normalize_posix_path(path);
    exclusions.iter().any(|exclusion| {
        let pattern = exclusion.replace('\\', "/").to_lowercase();
        if pattern.starts_with("*.") {
            candidate.ends_with(&pattern[1..])
        } else {
            let root = pattern.trim_end_matches('/');
            candidate == root || candidate.starts_with(&format!("{root}/"))
        }
    })
}

fn normalize_posix_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").to_lowercase()
}

fn is_excluded_resolved(path: &Path, exclusions: &[String]) -> bool {
    if exclusions.is_empty() {
        return false;
    }
    is_excluded_path(path, exclusions)
        || fs::canonicalize(path)
            .ok()
            .is_some_and(|real| is_excluded_path(&real, exclusions))
}

fn system_time_from_unix_ms(value: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(value)
}

fn recycle_candidate(
    path: &Path,
    candidate: &PosixSystemCleanCandidate,
    exclusions: &[String],
    cutoff: SystemTime,
) -> Result<(), String> {
    if is_excluded_resolved(path, exclusions) {
        return Err("候选已被排除规则保护。".to_owned());
    }
    let metadata =
        fs::symlink_metadata(path).map_err(|error| format!("读取清理候选状态失败：{error}"))?;
    if !candidate.identity.matches(&metadata)
        || !metadata.is_file()
        || metadata.len() != candidate.item.size_bytes
        || modified_unix_ms(&metadata) != candidate.item.modified_unix_ms
    {
        return Err("候选文件身份、大小或修改时间已变化，请重新扫描。".to_owned());
    }
    if !metadata.modified().is_ok_and(|modified| modified <= cutoff) {
        return Err("候选文件受最近修改保护，已跳过。".to_owned());
    }

    let parent = path
        .parent()
        .ok_or_else(|| "清理候选没有有效父目录。".to_owned())?;
    let real_parent =
        fs::canonicalize(parent).map_err(|error| format!("复核清理候选父目录失败：{error}"))?;
    if real_parent != parent {
        return Err("清理候选父目录路径发生变化，请重新扫描。".to_owned());
    }
    let file_name = path
        .file_name()
        .ok_or_else(|| "清理候选缺少文件名。".to_owned())?;
    let staging = tempfile::Builder::new()
        .prefix(".osxutility-kudu-clean-")
        .tempdir_in(parent)
        .map_err(|error| format!("创建清理暂存目录失败：{error}"))?;
    let backup_path = staging.path().join(file_name);
    fs::hard_link(path, &backup_path).map_err(|error| format!("保留候选恢复副本失败：{error}"))?;
    let backup_metadata = match fs::symlink_metadata(&backup_path) {
        Ok(metadata) => metadata,
        Err(error) => {
            return preserve_cleanup_backup(
                staging,
                &backup_path,
                format!("复核候选恢复副本失败：{error}"),
            );
        }
    };
    let current_metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) => {
            return preserve_cleanup_backup(
                staging,
                &backup_path,
                format!("复核清理候选状态失败：{error}"),
            );
        }
    };
    if !candidate.identity.matches_same_file(&backup_metadata)
        || !candidate.identity.matches_after_link(&current_metadata)
        || is_excluded_resolved(path, exclusions)
        || !current_metadata
            .modified()
            .is_ok_and(|modified| modified <= cutoff)
    {
        return finish_cleanup_backup(
            staging,
            &backup_path,
            "候选在创建恢复副本期间发生变化，已跳过。".to_owned(),
        );
    }

    match trash::delete(path) {
        Ok(()) => match fs::symlink_metadata(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                remove_cleanup_backup(staging, &backup_path)
            }
            Ok(metadata) if candidate.identity.matches_same_file(&metadata) => {
                finish_cleanup_backup(
                    staging,
                    &backup_path,
                    "回收站 API 返回成功，但候选仍在原路径。".to_owned(),
                )
            }
            _ => {
                let retained = staging.keep();
                Err(format!(
                    "回收站 API 已返回成功，但原路径状态发生变化；候选恢复副本保留在：{}",
                    retained.join(file_name).display()
                ))
            }
        },
        Err(error) => restore_after_trash_failure(
            staging,
            &backup_path,
            path,
            candidate.identity,
            format!("移入系统回收站失败：{error}"),
        ),
    }
}

fn remove_cleanup_backup(staging: tempfile::TempDir, backup_path: &Path) -> Result<(), String> {
    if let Err(error) = fs::remove_file(backup_path) {
        let file_name = backup_path.file_name().unwrap_or_default();
        let retained = staging.keep();
        return Err(format!(
            "清理候选恢复副本失败（{error}），副本仍保留在：{}",
            retained.join(file_name).display()
        ));
    }
    let _ = staging.close();
    Ok(())
}

fn preserve_cleanup_backup(
    staging: tempfile::TempDir,
    backup_path: &Path,
    reason: String,
) -> Result<(), String> {
    let file_name = backup_path.file_name().unwrap_or_default();
    let retained = staging.keep();
    Err(format!(
        "{reason} 候选恢复副本保留在：{}",
        retained.join(file_name).display()
    ))
}

fn finish_cleanup_backup(
    staging: tempfile::TempDir,
    backup_path: &Path,
    reason: String,
) -> Result<(), String> {
    remove_cleanup_backup(staging, backup_path)?;
    Err(reason)
}

fn restore_after_trash_failure(
    staging: tempfile::TempDir,
    backup_path: &Path,
    original: &Path,
    identity: FileIdentity,
    reason: String,
) -> Result<(), String> {
    match fs::symlink_metadata(original) {
        Ok(metadata) if identity.matches_same_file(&metadata) => {
            finish_cleanup_backup(staging, backup_path, format!("{reason} 候选仍在原路径。"))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if let Err(restore_error) = fs::hard_link(backup_path, original) {
                let file_name = backup_path.file_name().unwrap_or_default();
                let retained = staging.keep();
                return Err(format!(
                    "{reason} 自动恢复失败（{restore_error}），候选恢复副本保留在：{}",
                    retained.join(file_name).display()
                ));
            }
            finish_cleanup_backup(
                staging,
                backup_path,
                format!("{reason} 候选已恢复到原路径。"),
            )
        }
        _ => {
            let file_name = backup_path.file_name().unwrap_or_default();
            let retained = staging.keep();
            Err(format!(
                "{reason} 原路径已变化，未覆盖该路径；候选恢复副本保留在：{}",
                retained.join(file_name).display()
            ))
        }
    }
}

fn modified_unix_ms(metadata: &fs::Metadata) -> u64 {
    metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis().min(u128::from(u64::MAX)) as u64)
        .unwrap_or_default()
}

fn system_time_unix_ms(value: &SystemTime) -> u64 {
    value
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(u128::from(u64::MAX)) as u64)
        .unwrap_or_default()
}
