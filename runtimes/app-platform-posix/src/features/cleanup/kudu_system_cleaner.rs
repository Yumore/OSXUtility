use app_core::cancellation::CancellationToken;
use app_core::kudu_config::{resolve_settings_for_locale, setting_at_path, KuduSettingsProvider};
use app_core::kudu_system_cleaner::{
    validate_system_clean_scan, KuduSystemCleanExecutionResult, KuduSystemCleanItem,
    KuduSystemCleanProgress, KuduSystemCleanScanResult, KuduSystemCleanTargetResult,
    KuduSystemCleanerProvider, KUDU_SYSTEM_CLEANER_MAX_ITEMS,
};
use app_core::operation_id::OperationId;
use serde::Deserialize;
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_SCAN_TARGETS: usize = 128;
const MAX_CHILD_SCAN_ROOTS: usize = 10_000;
const MAX_SCAN_DEPTH: usize = 50;
const MAX_SCAN_ENTRIES: usize = 250_000;
const MAX_SCAN_DURATION: Duration = Duration::from_secs(120);
const SCAN_PROGRESS_INTERVAL: Duration = Duration::from_millis(500);
const MAX_SKIP_RECENT_MINUTES: f64 = 525_600.0;
const DEFAULT_SKIP_RECENT_MINUTES: u64 = 60;
const MAX_RESULT_PATH_BYTES: usize = 32 * 1024;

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

/// POSIX Kudu system cleaner currently reports candidates only. Recycle requests are refused.
pub struct PosixKuduSystemCleaner {
    settings: Arc<dyn KuduSettingsProvider>,
}

impl PosixKuduSystemCleaner {
    pub fn new(settings: Arc<dyn KuduSettingsProvider>) -> Self {
        Self { settings }
    }

    fn skip_recent_duration(&self) -> Result<Duration, String> {
        let config = self.settings.read_config()?;
        let settings =
            resolve_settings_for_locale(config, self.settings.system_locale().as_deref())?;
        let minutes = setting_at_path(&settings, "cleaner.skipRecentMinutes")
            .and_then(serde_json::Value::as_f64)
            .filter(|minutes| minutes.is_finite() && *minutes >= 0.0)
            .map(|minutes| minutes.min(MAX_SKIP_RECENT_MINUTES))
            .unwrap_or(DEFAULT_SKIP_RECENT_MINUTES as f64);
        Ok(Duration::from_secs_f64(minutes * 60.0))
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

            let skip_recent_duration = self.skip_recent_duration()?;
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
                            SingleFileScan::RecentlyModified => {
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
            Ok(result)
        }
    }

    fn recycle_selected(
        &self,
        _scan_id: &str,
        _ids: &[String],
        _confirmation: &str,
        _close_browsers_before_clean: bool,
    ) -> Result<KuduSystemCleanExecutionResult, String> {
        Err("POSIX Kudu 系统清理目前仅支持扫描，不支持移入回收站。".to_owned())
    }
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
    Found(KuduSystemCleanItem),
    RecentlyModified,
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
) -> Result<KuduSystemCleanItem, String> {
    let path = path
        .to_str()
        .ok_or_else(|| "Kudu POSIX 系统清理候选路径不是有效 UTF-8，已跳过该目标。".to_owned())?;
    if path.is_empty() || path.len() > MAX_RESULT_PATH_BYTES || subcategory.len() > 200 {
        return Err("Kudu POSIX 系统清理候选超出结果字段上限。".to_owned());
    }
    Ok(KuduSystemCleanItem {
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
    })
}

fn add_item(
    target: &mut KuduSystemCleanTargetResult,
    item: KuduSystemCleanItem,
    context: &mut ScanContext<'_>,
) -> Result<(), String> {
    if context.items_found >= KUDU_SYSTEM_CLEANER_MAX_ITEMS {
        return Err("Kudu POSIX 系统清理扫描结果超过 100,000 项安全上限。".to_owned());
    }
    target.total_size_bytes = target.total_size_bytes.saturating_add(item.size_bytes);
    context.items_found = context.items_found.saturating_add(1);
    context.bytes_found = context.bytes_found.saturating_add(item.size_bytes);
    target.items.push(item);
    Ok(())
}

fn system_time_unix_ms(value: &SystemTime) -> u64 {
    value
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(u128::from(u64::MAX)) as u64)
        .unwrap_or_default()
}
