use crate::downloads_review::FileIdentity;
use crate::{scan_kudu_uninstaller_inventory, WindowsProcessProvider};
use app_core::c_cleaner_uninstall::SoftwareUninstallEntry;
use app_core::high_resource_process::HighResourceProcessProvider;
use app_core::kudu_leftovers::{
    add_process_path_tokens, build_match_tokens, is_candidate_owner_folder,
    is_disposable_directory, is_eligible_disposable_tree, is_protected_save_file, is_safe_folder,
    merge_owner_history, normalize_name, normalize_windows_path, normalize_windows_path_exact,
    owner_is_absent_candidate, unique_owners, validate_leftovers_clean_request,
    KuduLeftoverCategoryResult, KuduLeftoverCleanError, KuduLeftoverItem, KuduLeftoverOwner,
    KuduLeftoversCleanResult, KuduLeftoversCleaner, KuduLeftoversScanResult, KuduLeftoversScanner,
    MAX_DISPOSABLE_TREE_DEPTH, MAX_DISPOSABLE_TREE_ENTRIES, MAX_LEFTOVER_ITEMS_PER_TARGET,
    MAX_OWNER_HISTORY_ENTRIES,
};
use app_core::kudu_system_cleaner::KuduSystemCleanItem;
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_OWNER_HISTORY_BYTES: u64 = 8 * 1024 * 1024;
const MAX_OWNER_FIELD_CHARS: usize = 32_768;
const MAX_LEFTOVER_SCAN_ENTRIES: usize = 50_000;
const MAX_LEFTOVER_SCAN_DURATION: Duration = Duration::from_secs(90);

#[derive(Clone, Default)]
struct LeftoversSession {
    result: KuduLeftoversScanResult,
    identities: HashMap<String, FileIdentity>,
}

#[derive(Default)]
pub struct WindowsKuduLeftoversScanner {
    operation: Mutex<()>,
    session: Mutex<Option<LeftoversSession>>,
}

impl KuduLeftoversScanner for WindowsKuduLeftoversScanner {
    fn scan(&self) -> Result<KuduLeftoversScanResult, String> {
        #[cfg(windows)]
        {
            let _operation = self
                .operation
                .lock()
                .map_err(|_| "Kudu 卸载残留扫描状态锁已损坏。".to_owned())?;
            let mut result = scan_windows_leftovers()?;
            let identities = retain_stable_leftover_candidates(&mut result);
            result.session_id = app_core::operation_id::OperationId::new().to_string();
            *self
                .session
                .lock()
                .map_err(|_| "Kudu 卸载残留扫描状态锁已损坏。".to_owned())? =
                Some(LeftoversSession {
                    result: result.clone(),
                    identities,
                });
            Ok(result)
        }
        #[cfg(not(windows))]
        {
            let _ = self;
            Err("Kudu uninstall leftovers scan is only available on Windows.".to_owned())
        }
    }
}

impl KuduLeftoversCleaner for WindowsKuduLeftoversScanner {
    fn clean_selected_paths(
        &self,
        scan_id: &str,
        selected_paths: &[String],
    ) -> Result<KuduLeftoversCleanResult, String> {
        #[cfg(windows)]
        {
            clean_selected_leftovers(self, scan_id, selected_paths)
        }
        #[cfg(not(windows))]
        {
            let _ = (self, scan_id, selected_paths);
            Err("Kudu uninstall leftovers cleanup is only available on Windows.".to_owned())
        }
    }
}

fn retain_stable_leftover_candidates(
    result: &mut KuduLeftoversScanResult,
) -> HashMap<String, FileIdentity> {
    let mut identities = HashMap::new();
    for category in &mut result.results {
        category.items.retain(|item| {
            let path = Path::new(&item.path);
            normal_path_metadata(path).is_ok_and(|metadata| metadata.is_dir())
                && FileIdentity::from_path(path, false).is_ok_and(|identity| {
                    identities.insert(item.id.clone(), identity);
                    true
                })
        });
        category.item_count = category.items.len();
        category.total_size = category
            .items
            .iter()
            .fold(0_u64, |total, item| total.saturating_add(item.size));
    }
    result.results.retain(|category| !category.items.is_empty());
    result.total_items = result.results.iter().fold(0_usize, |total, category| {
        total.saturating_add(category.item_count)
    });
    result.total_size = result.results.iter().fold(0_u64, |total, category| {
        total.saturating_add(category.total_size)
    });
    identities
}

#[cfg(windows)]
fn clean_selected_leftovers(
    scanner: &WindowsKuduLeftoversScanner,
    scan_id: &str,
    selected_paths: &[String],
) -> Result<KuduLeftoversCleanResult, String> {
    let _operation = scanner
        .operation
        .lock()
        .map_err(|_| "Kudu 卸载残留扫描状态锁已损坏。".to_owned())?;
    let selected_paths = validate_leftovers_clean_request(scan_id, selected_paths)?;
    let session = scanner
        .session
        .lock()
        .map_err(|_| "Kudu 卸载残留扫描状态锁已损坏。".to_owned())?
        .clone()
        .ok_or_else(|| "卸载残留扫描会话已过期，请重新扫描。".to_owned())?;
    if session.result.session_id != scan_id {
        return Err("卸载残留扫描会话已过期，请重新扫描。".to_owned());
    }

    let session_items = unique_leftover_index(
        session
            .result
            .results
            .iter()
            .flat_map(|category| category.items.iter()),
    )?;
    let mut selected = Vec::with_capacity(selected_paths.len());
    for path in &selected_paths {
        let key = normalize_path_key(path);
        let item = session_items
            .get(&key)
            .ok_or_else(stale_leftover_selection)?;
        if normalize_exact_path_key(&item.path) != *path {
            return Err(stale_leftover_selection());
        }
        let identity = session
            .identities
            .get(&item.id)
            .ok_or_else(|| format!("扫描候选缺少稳定文件身份：{}", item.path))?;
        selected.push(((*item).clone(), identity.clone()));
    }
    if selected.len() != selected_paths.len() {
        return Err(stale_leftover_selection());
    }

    // Match the upstream CLI's all-or-nothing exact-path selection against the
    // current safe scan again immediately before any filesystem mutation.
    let mut current = scan_windows_leftovers()?;
    retain_stable_leftover_candidates(&mut current);
    let current_items = unique_leftover_index(
        current
            .results
            .iter()
            .flat_map(|category| category.items.iter()),
    )?;
    let mut verified = Vec::with_capacity(selected.len());
    for (item, expected_identity) in selected {
        let key = normalize_path_key(&item.path);
        let current_item = current_items
            .get(&key)
            .ok_or_else(stale_leftover_selection)?;
        if normalize_exact_path_key(&current_item.path) != normalize_exact_path_key(&item.path) {
            return Err(stale_leftover_selection());
        }
        if current_item.size != item.size
            || current_item.last_modified != item.last_modified
            || current_item.category != item.category
            || current_item.subcategory != item.subcategory
        {
            return Err(stale_leftover_selection());
        }
        let current_identity = FileIdentity::from_path(Path::new(&item.path), false)
            .map_err(|_| stale_leftover_selection())?;
        if current_identity != expected_identity {
            return Err(stale_leftover_selection());
        }
        verified.push((item, expected_identity));
    }

    let exclusions = super::downloads_review::load_kudu_exclusions()?;
    let skip_recent_minutes = super::downloads_review::load_kudu_skip_recent_minutes()?;
    let system_cutoff = SystemTime::now()
        .checked_sub(Duration::from_secs(skip_recent_minutes.saturating_mul(60)))
        .unwrap_or(UNIX_EPOCH);
    let mut result = KuduLeftoversCleanResult::default();
    for (item, identity) in verified {
        let cutoff = system_time_from_unix_ms(item.recency_cutoff).min(system_cutoff);
        let system_item = KuduSystemCleanItem {
            id: item.id.clone(),
            subcategory: item.subcategory.clone(),
            path: item.path.clone(),
            size_bytes: item.size,
            modified_unix_ms: item.last_modified,
            recency_cutoff_unix_ms: item.recency_cutoff,
            bypass_recency_cutoff: false,
            selected: true,
        };
        let expected_size = item.size;
        let validate_disposable_tree =
            |claimed: &Path| validate_leftover_tree_candidate(claimed, expected_size, cutoff);
        match super::kudu_system_cleaner::recycle_candidate_with_extra_validation(
            Path::new(&item.path),
            &system_item,
            &identity,
            &exclusions,
            cutoff,
            validate_disposable_tree,
        ) {
            Ok(()) => {
                result.files_deleted = result.files_deleted.saturating_add(1);
                result.total_cleaned = result.total_cleaned.saturating_add(item.size);
            }
            Err(error) => {
                result.files_skipped = result.files_skipped.saturating_add(1);
                result.needs_elevation |= error.needs_elevation;
                result.errors.push(KuduLeftoverCleanError {
                    path: item.path,
                    reason: error.message,
                });
            }
        }
    }
    Ok(result)
}

#[cfg(windows)]
fn system_time_from_unix_ms(milliseconds: u64) -> SystemTime {
    UNIX_EPOCH
        .checked_add(Duration::from_millis(milliseconds))
        .unwrap_or(UNIX_EPOCH)
}

fn normalize_path_key(path: &str) -> String {
    normalize_windows_path(path)
        .trim_end_matches(['\\', '/'])
        .to_owned()
}

fn normalize_exact_path_key(path: &str) -> String {
    normalize_windows_path_exact(path)
        .trim_end_matches(['\\', '/'])
        .to_owned()
}

fn unique_leftover_index<'a>(
    items: impl Iterator<Item = &'a KuduLeftoverItem>,
) -> Result<HashMap<String, &'a KuduLeftoverItem>, String> {
    let mut index = HashMap::new();
    for item in items {
        let key = normalize_path_key(&item.path);
        if index.insert(key, item).is_some() {
            return Err(
                "扫描结果含有仅大小写不同或重复的路径；为防止清理错选，已拒绝本次处置，请重新扫描。"
                    .to_owned(),
            );
        }
    }
    Ok(index)
}

fn stale_leftover_selection() -> String {
    "Selected paths are not present in the current safe leftover scan. Run leftovers scan --json and review the paths again.".to_owned()
}

fn validate_leftover_tree_candidate(
    path: &Path,
    expected_size: u64,
    cutoff: SystemTime,
) -> Result<(), String> {
    super::portable_migration::ensure_no_reparse_ancestors(path)?;
    let mut budget = TreeBudget {
        remaining: MAX_DISPOSABLE_TREE_ENTRIES,
    };
    let mut scan_budget = LeftoverScanBudget::new();
    let size = inspect_disposable_tree(path, cutoff, 0, &mut budget, &mut scan_budget);
    scan_budget.ensure_within_limits()?;
    match size {
        Some(size) if size == expected_size => Ok(()),
        _ => Err("残留缓存树内容、时效或受保护存档状态已变化。".to_owned()),
    }
}

#[derive(Clone, Debug)]
struct ScanTarget {
    name: &'static str,
    path: PathBuf,
    protects_program_names: bool,
}

#[derive(Clone, Copy)]
struct TreeBudget {
    remaining: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ScanLimit {
    Entries,
    Duration,
}

struct LeftoverScanBudget {
    remaining: usize,
    deadline: Instant,
    exceeded: Option<ScanLimit>,
}

impl LeftoverScanBudget {
    fn new() -> Self {
        Self::with_limits(MAX_LEFTOVER_SCAN_ENTRIES, MAX_LEFTOVER_SCAN_DURATION)
    }

    fn with_limits(max_entries: usize, max_duration: Duration) -> Self {
        Self {
            remaining: max_entries,
            deadline: Instant::now() + max_duration,
            exceeded: None,
        }
    }

    fn consume(&mut self) -> bool {
        if self.exceeded.is_some() {
            return false;
        }
        if Instant::now() >= self.deadline {
            self.exceeded = Some(ScanLimit::Duration);
            return false;
        }
        if self.remaining == 0 {
            self.exceeded = Some(ScanLimit::Entries);
            return false;
        }
        self.remaining -= 1;
        true
    }

    fn ensure_within_limits(&mut self) -> Result<(), String> {
        if self.exceeded.is_none() && Instant::now() >= self.deadline {
            self.exceeded = Some(ScanLimit::Duration);
        }
        match self.exceeded {
            Some(_) => Err(self.failure()),
            None => Ok(()),
        }
    }

    fn failure(&self) -> String {
        match self.exceeded {
            Some(ScanLimit::Entries) => format!(
                "卸载残留扫描超过 {} 项目录/文件安全上限，未更新 owner 历史；请缩小系统目录后重试。",
                MAX_LEFTOVER_SCAN_ENTRIES
            ),
            Some(ScanLimit::Duration) => format!(
                "卸载残留扫描超过 {} 秒时限，未更新 owner 历史；请稍后重试。",
                MAX_LEFTOVER_SCAN_DURATION.as_secs()
            ),
            None => "卸载残留扫描已达到安全预算。".to_owned(),
        }
    }
}

fn scan_windows_leftovers() -> Result<KuduLeftoversScanResult, String> {
    let inventory = scan_kudu_uninstaller_inventory()
        .map_err(|error| format!("读取已安装程序清单失败：{error}"))?;
    if inventory.entries.is_empty() {
        return Err("已安装程序清单为空，已停止卸载残留扫描。".to_owned());
    }
    if inventory.scan_error_count > 0 || inventory.omitted_count > 0 {
        return Err(format!(
            "已安装程序清单不完整（{} 项读取错误，{} 项被省略），已停止扫描以避免误报。",
            inventory.scan_error_count, inventory.omitted_count
        ));
    }
    let current_owners = inventory
        .entries
        .iter()
        .filter_map(owner_from_uninstall_entry)
        .collect::<Vec<_>>();
    if current_owners.is_empty() {
        return Err("没有可用于证明软件所有权的已安装程序记录，已停止扫描。".to_owned());
    }

    let processes = WindowsProcessProvider
        .snapshot()
        .map_err(|error| format!("读取运行进程路径失败：{error}"))?;
    let process_paths = processes
        .iter()
        .filter_map(|process| process.image_path.as_deref())
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .collect::<Vec<_>>();
    if process_paths.is_empty() {
        return Err("运行进程路径清单为空，已停止卸载残留扫描。".to_owned());
    }

    let targets = windows_leftover_targets()?;
    let mut scan_budget = LeftoverScanBudget::new();
    let mut installed_tokens = build_match_tokens(&current_owners);
    for path in process_paths {
        add_process_path_tokens(&mut installed_tokens, path);
    }
    add_program_files_tokens(&targets, &mut installed_tokens, &mut scan_budget)?;

    let history_path = owner_history_path()?;
    let previous_owners = unique_owners(&read_owner_history(&history_path)?);
    let mut absent_owners = Vec::new();
    for owner in &previous_owners {
        if !scan_budget.consume() {
            return Err(scan_budget.failure());
        }
        if !app_core::kudu_leftovers::is_windows_absolute_path(&owner.install_location)
            || owner.display_name.trim().is_empty()
        {
            continue;
        }
        let absent = matches!(
            fs::symlink_metadata(&owner.install_location),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound
        );
        if owner_is_absent_candidate(owner, &installed_tokens, absent) {
            absent_owners.push(owner.clone());
        }
    }

    let now = SystemTime::now();
    let cutoff = now
        .checked_sub(Duration::from_millis(
            app_core::kudu_leftovers::LEFTOVER_RECENCY_MILLISECONDS,
        ))
        .unwrap_or(UNIX_EPOCH);
    let cutoff_ms = system_time_milliseconds(cutoff);
    let mut results = Vec::new();
    for target in targets
        .iter()
        .filter(|target| !target.protects_program_names)
    {
        if let Some(result) = scan_leftover_target(
            target,
            &absent_owners,
            &installed_tokens,
            cutoff,
            cutoff_ms,
            &mut scan_budget,
        )? {
            results.push(result);
        }
    }
    scan_budget.ensure_within_limits()?;

    let merged_history = merge_owner_history(&previous_owners, &current_owners);
    write_owner_history(&history_path, &merged_history)?;
    Ok(KuduLeftoversScanResult::from_results(results))
}

fn owner_from_uninstall_entry(entry: &SoftwareUninstallEntry) -> Option<KuduLeftoverOwner> {
    (!entry.name.trim().is_empty()).then(|| KuduLeftoverOwner {
        display_name: entry.name.clone(),
        publisher: entry.publisher.clone(),
        install_location: entry.direct_install_location.clone(),
    })
}

fn windows_leftover_targets() -> Result<Vec<ScanTarget>, String> {
    let home = std::env::var_os("USERPROFILE")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            let drive = std::env::var_os("HOMEDRIVE")?;
            let path = std::env::var_os("HOMEPATH")?;
            Some(PathBuf::from(drive).join(path))
        })
        .filter(|path| path.is_absolute())
        .ok_or_else(|| "无法定位当前用户目录，已停止卸载残留扫描。".to_owned())?;

    let env_or = |key: &str, fallback: PathBuf| {
        std::env::var_os(key)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or(fallback)
    };
    let targets = vec![
        ScanTarget {
            name: "AppData Local",
            path: env_or("LOCALAPPDATA", home.join("AppData").join("Local")),
            protects_program_names: false,
        },
        ScanTarget {
            name: "AppData Roaming",
            path: env_or("APPDATA", home.join("AppData").join("Roaming")),
            protects_program_names: false,
        },
        ScanTarget {
            name: "Program Files",
            path: env_or("ProgramFiles", PathBuf::from(r"C:\Program Files")),
            protects_program_names: true,
        },
        ScanTarget {
            name: "Program Files (x86)",
            path: env_or(
                "ProgramFiles(x86)",
                PathBuf::from(r"C:\Program Files (x86)"),
            ),
            protects_program_names: true,
        },
        ScanTarget {
            name: "ProgramData",
            path: env_or("ProgramData", PathBuf::from(r"C:\ProgramData")),
            protects_program_names: false,
        },
    ];
    if targets.iter().any(|target| !target.path.is_absolute()) {
        return Err("卸载残留扫描目录必须使用绝对路径。".to_owned());
    }
    Ok(targets)
}

fn add_program_files_tokens(
    targets: &[ScanTarget],
    installed_tokens: &mut std::collections::HashSet<String>,
    scan_budget: &mut LeftoverScanBudget,
) -> Result<(), String> {
    for target in targets
        .iter()
        .filter(|target| target.protects_program_names)
    {
        let root_metadata = match fs::symlink_metadata(&target.path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(format!(
                    "无法验证 {} 根目录：{error}",
                    target.path.display()
                ));
            }
        };
        if !root_metadata.is_dir() || FileIdentity::from_path(&target.path, false).is_err() {
            return Err(format!(
                "无法验证 {} 根目录是否为普通目录。",
                target.path.display()
            ));
        }
        let entries = fs::read_dir(&target.path)
            .map_err(|error| format!("枚举 {} 根目录失败：{error}", target.path.display()))?;
        for entry in entries {
            if !scan_budget.consume() {
                return scan_budget.ensure_within_limits();
            }
            let entry = entry.map_err(|error| {
                format!("枚举 {} 根目录项目失败：{error}", target.path.display())
            })?;
            let path = entry.path();
            let file_type = entry.file_type().ok();
            let is_directory = file_type.as_ref().is_some_and(|kind| kind.is_dir());
            let is_link_or_reparse = FileIdentity::from_path(&path, false).is_err();
            if is_directory
                || file_type.as_ref().is_some_and(|kind| kind.is_symlink())
                || is_link_or_reparse
            {
                installed_tokens.insert(normalize_name(&entry.file_name().to_string_lossy()));
            }
        }
    }
    Ok(())
}

fn scan_leftover_target(
    target: &ScanTarget,
    absent_owners: &[KuduLeftoverOwner],
    installed_tokens: &std::collections::HashSet<String>,
    cutoff: SystemTime,
    cutoff_ms: u64,
    scan_budget: &mut LeftoverScanBudget,
) -> Result<Option<KuduLeftoverCategoryResult>, String> {
    let root_metadata = match fs::symlink_metadata(&target.path) {
        Ok(metadata) => metadata,
        Err(_) => return Ok(None),
    };
    if !root_metadata.is_dir() || FileIdentity::from_path(&target.path, false).is_err() {
        return Ok(None);
    }
    let entries = match fs::read_dir(&target.path) {
        Ok(entries) => entries,
        Err(_) => return Ok(None),
    };
    let mut items = Vec::new();
    for entry in entries {
        if !scan_budget.consume() {
            return scan_budget.ensure_within_limits().map(|()| None);
        }
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => continue,
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if !entry.file_type().is_ok_and(|file_type| file_type.is_dir())
            || is_safe_folder(&name)
            || app_core::kudu_leftovers::matches_installed_program(&name, installed_tokens)
            || !is_candidate_owner_folder(&name, absent_owners)
        {
            continue;
        }

        let parent = entry.path();
        match normal_path_metadata(&parent) {
            Ok(metadata) if metadata.is_dir() => {}
            _ => continue,
        }
        let children = match fs::read_dir(&parent) {
            Ok(children) => children,
            Err(_) => continue,
        };
        for child in children {
            if !scan_budget.consume() {
                return scan_budget.ensure_within_limits().map(|()| None);
            }
            let child = match child {
                Ok(child) => child,
                Err(_) => continue,
            };
            let child_name = child.file_name().to_string_lossy().into_owned();
            if !child.file_type().is_ok_and(|file_type| file_type.is_dir())
                || !is_disposable_directory(&child_name)
            {
                continue;
            }
            let path = child.path();
            let before_identity = match FileIdentity::from_path(&path, false) {
                Ok(identity) => identity,
                Err(_) => continue,
            };
            let before_metadata = match normal_path_metadata(&path) {
                Ok(metadata) if metadata.is_dir() => metadata,
                _ => continue,
            };
            let mut budget = TreeBudget {
                remaining: MAX_DISPOSABLE_TREE_ENTRIES,
            };
            let total_size = inspect_disposable_tree(&path, cutoff, 0, &mut budget, scan_budget);
            scan_budget.ensure_within_limits()?;
            let after_identity = FileIdentity::from_path(&path, false).ok();
            let Some(after_identity) = after_identity else {
                continue;
            };
            if !before_identity.matches_after_move(&after_identity) {
                continue;
            }
            let modified = before_metadata.modified().ok();
            let Some(modified) = modified else {
                continue;
            };
            let last_modified = system_time_milliseconds(modified);
            if !is_eligible_disposable_tree(total_size, last_modified, cutoff_ms) {
                continue;
            }
            let Some(total_size) = total_size else {
                continue;
            };
            items.push(KuduLeftoverItem {
                id: app_core::operation_id::OperationId::new().to_string(),
                path: path.to_string_lossy().into_owned(),
                size: total_size,
                category: app_core::kudu_leftovers::KUDU_LEFTOVERS_CATEGORY.to_owned(),
                subcategory: target.name.to_owned(),
                last_modified,
                recency_cutoff: cutoff_ms,
                selected: false,
            });
            if items.len() >= MAX_LEFTOVER_ITEMS_PER_TARGET {
                break;
            }
        }
        if items.len() >= MAX_LEFTOVER_ITEMS_PER_TARGET {
            break;
        }
    }
    scan_budget.ensure_within_limits()?;
    if items.is_empty() {
        Ok(None)
    } else {
        Ok(Some(KuduLeftoverCategoryResult::from_items(
            target.name,
            items,
        )))
    }
}

fn inspect_disposable_tree(
    path: &Path,
    cutoff: SystemTime,
    depth: usize,
    budget: &mut TreeBudget,
    scan_budget: &mut LeftoverScanBudget,
) -> Option<u64> {
    if budget.remaining == 0 {
        return None;
    }
    if !scan_budget.consume() {
        return None;
    }
    budget.remaining -= 1;
    let metadata = normal_path_metadata(path).ok()?;
    let identity = FileIdentity::from_path(path, false).ok()?;
    let modified = metadata.modified().ok()?;
    if modified > cutoff {
        return None;
    }
    if metadata.is_file() {
        return (!is_protected_save_file(&path.to_string_lossy())).then_some(identity.size);
    }
    if !metadata.is_dir() || depth > MAX_DISPOSABLE_TREE_DEPTH {
        return None;
    }
    let entries = fs::read_dir(path).ok()?;
    let mut total = 0u64;
    for entry in entries {
        let child = entry.ok()?;
        let size = inspect_disposable_tree(&child.path(), cutoff, depth + 1, budget, scan_budget)?;
        total = total.saturating_add(size);
    }
    Some(total)
}

fn normal_path_metadata(path: &Path) -> Result<fs::Metadata, String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("读取扫描路径失败 {}：{error}", path.display()))?;
    if metadata.file_type().is_symlink() || FileIdentity::from_path(path, false).is_err() {
        return Err(format!(
            "扫描路径是重解析点或文件身份不可用：{}",
            path.display()
        ));
    }
    Ok(metadata)
}

fn system_time_milliseconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u128::from(u64::MAX)) as u64
}

fn owner_history_path() -> Result<PathBuf, String> {
    let directory = crate::kudu_user_data_directory()?;
    let roaming = std::env::var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "未设置 APPDATA，无法定位 Kudu owner 历史。".to_owned())?;
    if !roaming.is_absolute() || directory.strip_prefix(&roaming).is_err() {
        return Err("Kudu owner 历史目录不在当前用户 APPDATA 下。".to_owned());
    }
    Ok(directory.join("leftover-owners.json"))
}

fn read_owner_history(path: &Path) -> Result<Vec<KuduLeftoverOwner>, String> {
    if let Some(directory) = path.parent() {
        validate_owner_history_directory(directory)?;
    }
    read_owner_history_file(path)
}

fn read_owner_history_file(path: &Path) -> Result<Vec<KuduLeftoverOwner>, String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("读取 Kudu owner 历史失败：{error}")),
    };
    if !metadata.is_file()
        || metadata.len() > MAX_OWNER_HISTORY_BYTES
        || FileIdentity::from_path(path, false).is_err()
    {
        return Err("Kudu leftover-owners.json 不是受支持的普通文件或超过 8 MiB。".to_owned());
    }
    let mut file =
        fs::File::open(path).map_err(|error| format!("打开 Kudu owner 历史失败：{error}"))?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    Read::by_ref(&mut file)
        .take(MAX_OWNER_HISTORY_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("读取 Kudu owner 历史失败：{error}"))?;
    if bytes.len() as u64 > MAX_OWNER_HISTORY_BYTES {
        return Err("Kudu leftover-owners.json 超过 8 MiB，已停止扫描。".to_owned());
    }
    let owners: Vec<KuduLeftoverOwner> = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Kudu leftover-owners.json JSON 无效：{error}"))?;
    if owners.len() > MAX_OWNER_HISTORY_ENTRIES
        || owners.iter().any(|owner| {
            owner.display_name.chars().count() > MAX_OWNER_FIELD_CHARS
                || owner.publisher.chars().count() > MAX_OWNER_FIELD_CHARS
                || owner.install_location.chars().count() > MAX_OWNER_FIELD_CHARS
        })
    {
        return Err("Kudu leftover-owners.json 条目或字段超过安全限制，已停止扫描。".to_owned());
    }
    Ok(owners)
}

fn write_owner_history(path: &Path, owners: &[KuduLeftoverOwner]) -> Result<(), String> {
    let bytes = serialize_owner_history(owners)?;
    let directory = path
        .parent()
        .ok_or_else(|| "Kudu owner 历史路径缺少父目录。".to_owned())?;
    ensure_owner_history_directory(directory)?;
    atomic_replace_file(path, &bytes)
}

fn serialize_owner_history(owners: &[KuduLeftoverOwner]) -> Result<Vec<u8>, String> {
    if owners.len() > MAX_OWNER_HISTORY_ENTRIES
        || owners.iter().any(|owner| {
            owner.display_name.chars().count() > MAX_OWNER_FIELD_CHARS
                || owner.publisher.chars().count() > MAX_OWNER_FIELD_CHARS
                || owner.install_location.chars().count() > MAX_OWNER_FIELD_CHARS
        })
    {
        return Err("Kudu owner 历史条目或字段超过安全限制，未写入。".to_owned());
    }
    let bytes = serde_json::to_vec(owners)
        .map_err(|error| format!("序列化 Kudu owner 历史失败：{error}"))?;
    if bytes.len() as u64 > MAX_OWNER_HISTORY_BYTES {
        return Err("Kudu leftover-owners.json 超过 8 MiB，未写入。".to_owned());
    }
    Ok(bytes)
}

fn ensure_owner_history_directory(directory: &Path) -> Result<(), String> {
    let roaming = std::env::var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "未设置 APPDATA，无法创建 Kudu owner 历史目录。".to_owned())?;
    if !roaming.is_absolute() {
        return Err("APPDATA 必须是绝对路径，无法创建 Kudu owner 历史目录。".to_owned());
    }
    let relative = directory
        .strip_prefix(&roaming)
        .map_err(|_| "拒绝在 APPDATA 之外创建 Kudu owner 历史目录。".to_owned())?;
    if !normal_directory(&roaming)? {
        return Err("APPDATA 不是普通目录，拒绝创建 Kudu owner 历史。".to_owned());
    }
    let mut current = roaming;
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err("Kudu owner 历史目录包含不安全路径组件。".to_owned());
        };
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(_) if normal_directory(&current)? => {}
            Ok(_) => return Err("Kudu owner 历史目录包含重解析点。".to_owned()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&current)
                    .map_err(|error| format!("创建 Kudu owner 历史目录失败：{error}"))?;
                if !normal_directory(&current)? {
                    return Err("新建的 Kudu owner 历史目录不是普通目录。".to_owned());
                }
            }
            Err(error) => return Err(format!("检查 Kudu owner 历史目录失败：{error}")),
        }
    }
    Ok(())
}

fn validate_owner_history_directory(directory: &Path) -> Result<(), String> {
    let roaming = std::env::var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "未设置 APPDATA，无法读取 Kudu owner 历史目录。".to_owned())?;
    if !roaming.is_absolute() {
        return Err("APPDATA 必须是绝对路径，无法读取 Kudu owner 历史目录。".to_owned());
    }
    let relative = directory
        .strip_prefix(&roaming)
        .map_err(|_| "拒绝读取 APPDATA 之外的 Kudu owner 历史目录。".to_owned())?;
    if !normal_directory(&roaming)? {
        return Err("APPDATA 不是普通目录，拒绝读取 Kudu owner 历史。".to_owned());
    }
    let mut current = roaming;
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err("Kudu owner 历史目录包含不安全路径组件。".to_owned());
        };
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(_) if normal_directory(&current)? => {}
            Ok(_) => return Err("Kudu owner 历史目录包含重解析点。".to_owned()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(format!("检查 Kudu owner 历史目录失败：{error}")),
        }
    }
    Ok(())
}

fn normal_directory(path: &Path) -> Result<bool, String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("检查 Kudu owner 历史目录失败：{error}"))?;
    Ok(metadata.is_dir() && FileIdentity::from_path(path, false).is_ok())
}

fn atomic_replace_file(destination: &Path, bytes: &[u8]) -> Result<(), String> {
    match fs::symlink_metadata(destination) {
        Ok(metadata)
            if !metadata.is_file() || FileIdentity::from_path(destination, false).is_err() =>
        {
            return Err("Kudu leftover-owners.json 不是普通文件，拒绝覆盖。".to_owned());
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("检查 Kudu owner 历史目标失败：{error}")),
    }
    let temp = destination.with_file_name(format!(
        ".leftover-owners.{}.{}.tmp",
        std::process::id(),
        app_core::operation_id::OperationId::new()
    ));
    let mut temp_file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|error| format!("创建 Kudu owner 历史临时文件失败：{error}"))?;
    let write_result = (|| {
        temp_file
            .write_all(bytes)
            .map_err(|error| format!("写入 Kudu owner 历史临时文件失败：{error}"))?;
        temp_file
            .sync_all()
            .map_err(|error| format!("同步 Kudu owner 历史临时文件失败：{error}"))?;
        drop(temp_file);
        let parent = destination
            .parent()
            .ok_or_else(|| "Kudu owner 历史路径缺少父目录。".to_owned())?;
        if !normal_directory(parent)? {
            return Err("Kudu owner 历史父目录发生变化，拒绝原子替换。".to_owned());
        }
        match fs::symlink_metadata(destination) {
            Ok(metadata)
                if !metadata.is_file() || FileIdentity::from_path(destination, false).is_err() =>
            {
                return Err("Kudu leftover-owners.json 不是普通文件，拒绝覆盖。".to_owned());
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("检查 Kudu owner 历史目标失败：{error}")),
        }
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };
        let source = temp
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>();
        let target = destination
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>();
        let moved = unsafe {
            MoveFileExW(
                PCWSTR::from_raw(source.as_ptr()),
                PCWSTR::from_raw(target.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if !moved.as_bool() {
            return Err(format!(
                "原子替换 Kudu owner 历史失败：{}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(temp);
    }
    write_result
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use app_core::kudu_leftovers::{LEFTOVER_RECENCY_DAYS, MIN_LEFTOVER_BYTES};
    use std::fs::OpenOptions;
    use std::time::UNIX_EPOCH;

    fn test_directory(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "antidefender-kudu-leftovers-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ))
    }

    fn set_modified(path: &Path, modified: SystemTime) {
        OpenOptions::new()
            .write(true)
            .open(path)
            .expect("open file for timestamp update")
            .set_modified(modified)
            .expect("set test timestamp");
    }

    #[test]
    fn case_insensitive_scan_index_rejects_distinct_case_sensitive_paths() {
        let first = KuduLeftoverItem {
            id: "first".to_owned(),
            path: r"C:\Users\owner\AppData\Local\Foo\Cache".to_owned(),
            size: MIN_LEFTOVER_BYTES,
            category: "uninstallLeftovers".to_owned(),
            subcategory: "AppData Local".to_owned(),
            last_modified: 1,
            recency_cutoff: 0,
            selected: false,
        };
        let second = KuduLeftoverItem {
            id: "second".to_owned(),
            path: r"C:\Users\owner\AppData\Local\foo\Cache".to_owned(),
            ..first.clone()
        };
        let indexed = unique_leftover_index([&first, &second].into_iter());
        assert!(indexed.is_err());
    }

    #[test]
    fn reads_and_atomically_replaces_bounded_owner_history() {
        let directory = test_directory("history-write");
        fs::create_dir_all(&directory).expect("create test directory");
        let path = directory.join("leftover-owners.json");
        let first = KuduLeftoverOwner {
            display_name: "Old App".to_owned(),
            publisher: "Vendor".to_owned(),
            install_location: r"C:\Apps\Old App".to_owned(),
        };
        let first_bytes = serialize_owner_history(std::slice::from_ref(&first)).unwrap();
        atomic_replace_file(&path, &first_bytes).expect("write history atomically");
        assert_eq!(read_owner_history_file(&path).unwrap(), vec![first.clone()]);
        let second = KuduLeftoverOwner {
            display_name: "Current App".to_owned(),
            publisher: "Vendor".to_owned(),
            install_location: r"C:\Apps\Current App".to_owned(),
        };
        let second_bytes = serialize_owner_history(std::slice::from_ref(&second)).unwrap();
        atomic_replace_file(&path, &second_bytes).expect("replace history atomically");
        assert_eq!(read_owner_history_file(&path).unwrap(), vec![second]);
        fs::remove_dir_all(directory).expect("remove test directory");
    }

    #[test]
    fn owner_history_reader_rejects_oversized_state_without_overwriting_it() {
        let directory = test_directory("history-limit");
        fs::create_dir_all(&directory).expect("create test directory");
        let path = directory.join("leftover-owners.json");
        fs::write(&path, vec![b' '; MAX_OWNER_HISTORY_BYTES as usize + 1])
            .expect("write oversized fixture");
        assert!(read_owner_history_file(&path).is_err());
        assert_eq!(
            fs::metadata(&path).expect("history remains").len(),
            MAX_OWNER_HISTORY_BYTES + 1
        );
        let oversized_owner = KuduLeftoverOwner {
            display_name: "x".repeat(MAX_OWNER_FIELD_CHARS + 1),
            publisher: String::new(),
            install_location: String::new(),
        };
        assert!(serialize_owner_history(&[oversized_owner]).is_err());
        fs::remove_dir_all(directory).expect("remove test directory");
    }

    #[test]
    fn disposable_tree_rejects_recent_files_and_preserves_save_extensions() {
        let directory = test_directory("age");
        fs::create_dir_all(&directory).expect("create test directory");
        let old = directory.join("old.bin");
        let recent = directory.join("recent.bin");
        let save = directory.join("game.sav");
        fs::write(&old, vec![b'o'; MIN_LEFTOVER_BYTES as usize]).unwrap();
        fs::write(&recent, vec![b'r'; MIN_LEFTOVER_BYTES as usize]).unwrap();
        fs::write(&save, vec![b's'; MIN_LEFTOVER_BYTES as usize]).unwrap();
        let cutoff = SystemTime::now() - Duration::from_secs(LEFTOVER_RECENCY_DAYS * 86_400);
        set_modified(&old, cutoff - Duration::from_secs(1));
        set_modified(&save, cutoff - Duration::from_secs(1));
        let mut budget = TreeBudget {
            remaining: MAX_DISPOSABLE_TREE_ENTRIES,
        };
        let mut scan_budget = LeftoverScanBudget::new();
        assert_eq!(
            inspect_disposable_tree(&old, cutoff, 0, &mut budget, &mut scan_budget),
            Some(1_024)
        );
        let mut budget = TreeBudget {
            remaining: MAX_DISPOSABLE_TREE_ENTRIES,
        };
        let mut scan_budget = LeftoverScanBudget::new();
        assert_eq!(
            inspect_disposable_tree(&recent, cutoff, 0, &mut budget, &mut scan_budget),
            None
        );
        let mut budget = TreeBudget {
            remaining: MAX_DISPOSABLE_TREE_ENTRIES,
        };
        let mut scan_budget = LeftoverScanBudget::new();
        assert_eq!(
            inspect_disposable_tree(&save, cutoff, 0, &mut budget, &mut scan_budget),
            None
        );
        fs::remove_dir_all(directory).expect("remove test directory");
    }

    #[test]
    fn leftover_scan_budget_rejects_excess_entries_and_elapsed_deadlines() {
        let mut entries = LeftoverScanBudget::with_limits(1, Duration::from_secs(10));
        assert!(entries.consume());
        assert!(!entries.consume());
        assert!(entries.ensure_within_limits().is_err());

        let mut elapsed = LeftoverScanBudget::with_limits(10, Duration::ZERO);
        assert!(!elapsed.consume());
        assert!(elapsed.ensure_within_limits().is_err());

        let mut elapsed_after_last_entry =
            LeftoverScanBudget::with_limits(10, Duration::from_secs(10));
        assert!(elapsed_after_last_entry.consume());
        elapsed_after_last_entry.deadline = Instant::now() - Duration::from_secs(1);
        assert!(elapsed_after_last_entry.ensure_within_limits().is_err());
    }

    #[test]
    fn claimed_candidate_revalidation_rejects_recent_or_protected_files() {
        let directory = test_directory("clean-revalidate");
        fs::create_dir_all(&directory).expect("create test directory");
        let cutoff = SystemTime::now() - Duration::from_secs(LEFTOVER_RECENCY_DAYS * 86_400);
        let stale = directory.join("stale.bin");
        fs::write(&stale, vec![b'x'; MIN_LEFTOVER_BYTES as usize]).expect("write stale fixture");
        set_modified(&stale, cutoff - Duration::from_secs(1));
        assert!(validate_leftover_tree_candidate(&stale, MIN_LEFTOVER_BYTES, cutoff).is_ok());

        let save = directory.join("save.sav");
        fs::write(&save, b"protected save").expect("write save fixture");
        set_modified(&save, cutoff - Duration::from_secs(1));
        assert!(validate_leftover_tree_candidate(&save, 14, cutoff).is_err());

        set_modified(&stale, SystemTime::now());
        assert!(validate_leftover_tree_candidate(&stale, MIN_LEFTOVER_BYTES, cutoff).is_err());
        fs::remove_dir_all(directory).expect("remove test directory");
    }

    #[test]
    fn stale_path_check_requires_absolute_locations_and_missing_files() {
        let owner = KuduLeftoverOwner {
            display_name: "Old App".to_owned(),
            publisher: "Vendor".to_owned(),
            install_location: r"C:\NoSuch\Old App".to_owned(),
        };
        let tokens = std::collections::HashSet::new();
        assert!(owner_is_absent_candidate(&owner, &tokens, true));
        assert!(!owner_is_absent_candidate(&owner, &tokens, false));
        let relative = KuduLeftoverOwner {
            install_location: "relative\\Old App".to_owned(),
            ..owner
        };
        assert!(!owner_is_absent_candidate(&relative, &tokens, true));
    }
}
