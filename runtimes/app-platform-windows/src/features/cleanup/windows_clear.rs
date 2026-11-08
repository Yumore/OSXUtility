use super::portable_migration::{
    available_bytes, collect_manifest, copy_tree_with_progress_parallel,
    ensure_no_reparse_ancestors, path_on_fixed_non_system_drive, path_on_system_drive,
    paths_overlap,
};
use app_core::error::AppError;
use app_core::windows_clear::{
    WindowsClearCandidate, WindowsClearCopySettings, WindowsClearDirectoryMeasurement,
    WindowsClearMeasurementBatch, WindowsClearMigrationExecution, WindowsClearMigrationExecutor,
    WindowsClearMigrationRecord, WindowsClearScanSource, WindowsClearScanner,
    WindowsClearSettingsProvider,
};
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::time::{Duration, Instant};

#[cfg(windows)]
const MAX_WINDOWS_CLEAR_SCAN_ENTRIES: usize = 50_000;
#[cfg(windows)]
const MAX_WINDOWS_CLEAR_SCAN_DURATION: Duration = Duration::from_secs(90);

#[cfg(windows)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WindowsClearScanLimit {
    Entries,
    Duration,
}

#[cfg(windows)]
struct WindowsClearScanBudget {
    remaining_entries: usize,
    deadline: Instant,
    exceeded: Option<WindowsClearScanLimit>,
}

#[cfg(windows)]
impl WindowsClearScanBudget {
    fn new() -> Self {
        Self::with_limits(
            MAX_WINDOWS_CLEAR_SCAN_ENTRIES,
            MAX_WINDOWS_CLEAR_SCAN_DURATION,
        )
    }

    fn with_limits(max_entries: usize, max_duration: Duration) -> Self {
        Self {
            remaining_entries: max_entries,
            deadline: Instant::now() + max_duration,
            exceeded: None,
        }
    }

    fn consume(&mut self) -> bool {
        if self.exceeded.is_some() {
            return false;
        }
        if Instant::now() >= self.deadline {
            self.exceeded = Some(WindowsClearScanLimit::Duration);
            return false;
        }
        if self.remaining_entries == 0 {
            self.exceeded = Some(WindowsClearScanLimit::Entries);
            return false;
        }
        self.remaining_entries -= 1;
        true
    }

    fn ensure_within_limits(&self) -> Result<(), String> {
        match self.exceeded {
            Some(_) => Err(self.failure()),
            None if Instant::now() >= self.deadline => Err(format!(
                "WindowsClear 扫描超过 {} 秒时限；对应扫描来源将标记为不完整。",
                MAX_WINDOWS_CLEAR_SCAN_DURATION.as_secs()
            )),
            None => Ok(()),
        }
    }

    fn failure(&self) -> String {
        match self.exceeded {
            Some(WindowsClearScanLimit::Entries) => format!(
                "WindowsClear 扫描超过 {} 项目录/文件安全上限；对应扫描来源将标记为不完整。",
                MAX_WINDOWS_CLEAR_SCAN_ENTRIES
            ),
            Some(WindowsClearScanLimit::Duration) => format!(
                "WindowsClear 扫描超过 {} 秒时限；对应扫描来源将标记为不完整。",
                MAX_WINDOWS_CLEAR_SCAN_DURATION.as_secs()
            ),
            None => "WindowsClear 扫描已达到安全预算；对应扫描来源将标记为不完整。".to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsClearFolderScanner;

impl WindowsClearScanner for WindowsClearFolderScanner {
    fn measure(
        &self,
        sources: &[WindowsClearScanSource],
    ) -> Result<WindowsClearMeasurementBatch, AppError> {
        #[cfg(windows)]
        {
            measure_windows_clear_directories(sources)
        }
        #[cfg(not(windows))]
        {
            let _ = sources;
            Err(AppError::new("WindowsClear 扫描目前仅支持 Windows。"))
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsClearMigration;

impl WindowsClearMigrationExecutor for WindowsClearMigration {
    fn history(&self) -> Result<Vec<WindowsClearMigrationRecord>, AppError> {
        #[cfg(windows)]
        {
            load_history()
        }
        #[cfg(not(windows))]
        {
            Err(AppError::new("WindowsClear 迁移目前仅支持 Windows。"))
        }
    }

    fn remove_history_record(&self, record_id: &str) -> Result<(), AppError> {
        #[cfg(windows)]
        {
            let mut records = load_history()?;
            let original_count = records.len();
            records.retain(|record| record.id != record_id);
            if records.len() == original_count {
                return Err(AppError::new("WindowsClear 历史记录不存在或已被移除。"));
            }
            save_history(&records)
        }
        #[cfg(not(windows))]
        {
            let _ = record_id;
            Err(AppError::new("WindowsClear 历史目前仅支持 Windows。"))
        }
    }

    fn migrate(
        &self,
        candidate: &WindowsClearCandidate,
        target_root: &str,
        execution: WindowsClearMigrationExecution<'_>,
    ) -> Result<WindowsClearMigrationRecord, AppError> {
        #[cfg(windows)]
        {
            migrate_windows_clear(candidate, target_root, execution)
        }
        #[cfg(not(windows))]
        {
            let _ = (candidate, target_root, execution);
            Err(AppError::new("WindowsClear 迁移目前仅支持 Windows。"))
        }
    }

    fn restore(
        &self,
        record_id: &str,
        copy_settings: WindowsClearCopySettings,
    ) -> Result<WindowsClearMigrationRecord, AppError> {
        #[cfg(windows)]
        {
            restore_windows_clear(record_id, copy_settings)
        }
        #[cfg(not(windows))]
        {
            let _ = (record_id, copy_settings);
            Err(AppError::new("WindowsClear 还原目前仅支持 Windows。"))
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsClearSettings;

impl WindowsClearSettingsProvider for WindowsClearSettings {
    fn save(
        &self,
        target_root: &str,
        scan_sources: &[WindowsClearScanSource],
        copy_settings: WindowsClearCopySettings,
    ) -> Result<(), AppError> {
        #[cfg(windows)]
        {
            save_windows_clear_settings(target_root, scan_sources, copy_settings)
        }
        #[cfg(not(windows))]
        {
            let _ = (target_root, scan_sources, copy_settings);
            Err(AppError::new("WindowsClear 设置目前仅支持 Windows。"))
        }
    }
}

pub fn windows_clear_default_copy_settings() -> WindowsClearCopySettings {
    #[cfg(windows)]
    if let Some(config) = windows_clear_initial_config() {
        return WindowsClearCopySettings {
            parallel_copy: config
                .get("parallel_copy")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true),
            parallelism: config
                .get("parallelism")
                .and_then(serde_json::Value::as_u64)
                .map(|workers| workers.clamp(2, 16) as usize)
                .unwrap_or(6),
        };
    }
    WindowsClearCopySettings::default()
}

pub fn windows_clear_default_scan_sources() -> Vec<WindowsClearScanSource> {
    #[cfg(windows)]
    if let Some(sources) = windows_clear_initial_config()
        .and_then(|config| config.get("scan_sources").cloned())
        .and_then(|sources| sources.as_array().cloned())
    {
        let migrated = sources
            .iter()
            .filter_map(|source| {
                let path = source.get("path")?.as_str()?;
                let target_subdir = source.get("target_subdir")?.as_str()?;
                if !Path::new(path).is_absolute()
                    || target_subdir.is_empty()
                    || Path::new(target_subdir).components().count() != 1
                    || Path::new(target_subdir)
                        .components()
                        .any(|component| !matches!(component, std::path::Component::Normal(_)))
                {
                    return None;
                }
                Some(WindowsClearScanSource {
                    enabled: source
                        .get("enabled")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(true),
                    label: source
                        .get("label")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or(target_subdir)
                        .to_owned(),
                    path: path.to_owned(),
                    target_subdir: target_subdir.to_owned(),
                })
            })
            .collect::<Vec<_>>();
        return migrated;
    }
    [
        ("LOCALAPPDATA", "LocalAppData", "Local"),
        ("APPDATA", "RoamingAppData", "Roaming"),
        ("ProgramFiles", "Program Files", "Program Files"),
        (
            "ProgramFiles(x86)",
            "Program Files (x86)",
            "Program Files (x86)",
        ),
        ("ProgramData", "ProgramData", "ProgramData"),
    ]
    .into_iter()
    .filter_map(|(variable, label, target_subdir)| {
        std::env::var(variable)
            .ok()
            .map(|path| WindowsClearScanSource {
                enabled: true,
                label: label.to_owned(),
                path,
                target_subdir: target_subdir.to_owned(),
            })
    })
    .collect()
}

pub fn windows_clear_default_target_root() -> String {
    #[cfg(windows)]
    {
        use super::portable_migration::path_on_fixed_non_system_drive;
        if let Some(target_root) = windows_clear_initial_config().and_then(|config| {
            config
                .get("target_root")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        }) {
            let path = PathBuf::from(&target_root);
            if path.is_absolute() && path_on_fixed_non_system_drive(&path) {
                return target_root;
            }
        }
        let mut best: Option<(u64, String)> = None;
        for letter in b'C'..=b'Z' {
            let drive = format!("{}:\\", letter as char);
            let path = PathBuf::from(&drive);
            if !path_on_fixed_non_system_drive(&path) {
                continue;
            }
            if let Ok(free) = available_bytes(&path) {
                let is_better = match best.as_ref() {
                    None => true,
                    Some((best_free, _)) => free > *best_free,
                };
                if is_better {
                    best = Some((free, drive));
                }
            }
        }
        best.map(|(_, drive)| PathBuf::from(drive).join("WindowsClear").join("AppData"))
            .unwrap_or_else(|| PathBuf::from(r"D:\WindowsClear\AppData"))
            .to_string_lossy()
            .into_owned()
    }
    #[cfg(not(windows))]
    {
        r"D:\WindowsClear\AppData".to_owned()
    }
}

#[cfg(windows)]
fn windows_clear_initial_config() -> Option<serde_json::Value> {
    if let Ok(path) = user_windows_clear_settings_path() {
        if path.is_file() {
            return std::fs::read_to_string(path)
                .ok()
                .and_then(|contents| serde_json::from_str(&contents).ok());
        }
    }
    let executable = std::env::current_exe().ok()?;
    for directory in executable.ancestors() {
        let path = directory
            .join("runtimes")
            .join("windowsClear")
            .join("config.json");
        let Ok(contents) = std::fs::read_to_string(path) else {
            continue;
        };
        if let Ok(config) = serde_json::from_str(&contents) {
            return Some(config);
        }
    }
    None
}

#[cfg(windows)]
fn user_windows_clear_settings_path() -> Result<PathBuf, AppError> {
    let local = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| AppError::new("未设置 LOCALAPPDATA，无法保存 WindowsClear 设置。"))?;
    let path = PathBuf::from(local)
        .join("AntiDefender")
        .join("windows-clear-settings.json");
    if !path.is_absolute() {
        return Err(AppError::new(
            "LOCALAPPDATA 不是绝对路径，拒绝保存 WindowsClear 设置。",
        ));
    }
    Ok(path)
}

#[cfg(windows)]
fn save_windows_clear_settings(
    target_root: &str,
    scan_sources: &[WindowsClearScanSource],
    copy_settings: WindowsClearCopySettings,
) -> Result<(), AppError> {
    if !Path::new(target_root.trim()).is_absolute() {
        return Err(AppError::new("WindowsClear 目标根目录必须是绝对路径。"));
    }
    let mut subdirs = std::collections::BTreeSet::new();
    for source in scan_sources {
        let target_subdir = Path::new(&source.target_subdir);
        if !Path::new(&source.path).is_absolute()
            || source.label.trim().is_empty()
            || source.target_subdir.trim().is_empty()
            || target_subdir.components().count() != 1
            || target_subdir
                .components()
                .any(|component| !matches!(component, std::path::Component::Normal(_)))
            || !subdirs.insert(source.target_subdir.to_lowercase())
        {
            return Err(AppError::new(
                "WindowsClear 扫描来源路径、分类或重复项无效。",
            ));
        }
    }
    let path = user_windows_clear_settings_path()?;
    if path.exists() {
        let existing = std::fs::read_to_string(&path).map_err(|error| {
            AppError::new(format!(
                "读取现有 WindowsClear 设置失败，原文件未更改：{error}"
            ))
        })?;
        let existing: serde_json::Value = serde_json::from_str(&existing).map_err(|error| {
            AppError::new(format!(
                "现有 WindowsClear 设置格式无效，原文件未更改：{error}"
            ))
        })?;
        if existing.get("version").and_then(serde_json::Value::as_u64) != Some(1)
            || !existing
                .get("target_root")
                .is_some_and(serde_json::Value::is_string)
            || !existing
                .get("scan_sources")
                .is_some_and(serde_json::Value::is_array)
        {
            return Err(AppError::new(
                "现有 WindowsClear 设置版本或结构不受支持，原文件未更改。",
            ));
        }
    }
    let parent = path
        .parent()
        .ok_or_else(|| AppError::new("无法定位 WindowsClear 设置目录。"))?;
    ensure_no_reparse_ancestors(parent).map_err(AppError::new)?;
    std::fs::create_dir_all(parent)
        .map_err(|error| AppError::new(format!("创建 WindowsClear 设置目录失败：{error}")))?;
    ensure_no_reparse_ancestors(parent).map_err(AppError::new)?;
    let value = serde_json::json!({
        "version": 1,
        "target_root": target_root.trim(),
        "parallel_copy": copy_settings.parallel_copy,
        "parallelism": copy_settings.parallelism.clamp(2, 16),
        "scan_sources": scan_sources.iter().map(|source| serde_json::json!({
            "enabled": source.enabled,
            "label": source.label,
            "path": source.path,
            "target_subdir": source.target_subdir,
        })).collect::<Vec<_>>(),
    });
    let bytes = serde_json::to_vec_pretty(&value)
        .map_err(|error| AppError::new(format!("编码 WindowsClear 设置失败：{error}")))?;
    let temporary = path.with_extension(format!(
        "{}.tmp",
        app_core::operation_id::OperationId::new()
    ));
    std::fs::write(&temporary, bytes)
        .map_err(|error| AppError::new(format!("写入 WindowsClear 临时设置失败：{error}")))?;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    let source = temporary
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let destination = path
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let moved = unsafe {
        MoveFileExW(
            PCWSTR::from_raw(source.as_ptr()),
            PCWSTR::from_raw(destination.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if !moved.as_bool() {
        let error = std::io::Error::last_os_error();
        let _ = std::fs::remove_file(temporary);
        return Err(AppError::new(format!(
            "发布 WindowsClear 设置失败：{error}"
        )));
    }
    Ok(())
}

#[cfg(windows)]
fn measure_windows_clear_directories(
    sources: &[WindowsClearScanSource],
) -> Result<WindowsClearMeasurementBatch, AppError> {
    let mut batch = WindowsClearMeasurementBatch::default();
    let active_roots = sources
        .iter()
        .filter(|source| source.enabled)
        .map(|source| PathBuf::from(&source.path))
        .collect::<Vec<_>>();
    let now = windows_clear_now_secs();
    let cache = load_windows_clear_scan_cache();
    let cache_is_fresh = cache
        .as_ref()
        .is_some_and(|cache| windows_clear_cache_is_fresh(cache, &active_roots, now));
    let cached_sizes = cache
        .map(|cache| {
            cache
                .entries
                .into_iter()
                .map(|entry| (entry.path.to_string_lossy().to_lowercase(), entry))
                .collect::<std::collections::HashMap<_, _>>()
        })
        .unwrap_or_default();
    let mut scanned_cache_entries = Vec::new();
    let mut scan_budget = WindowsClearScanBudget::new();
    for source in sources.iter().filter(|source| source.enabled) {
        if let Err(error) = scan_budget.ensure_within_limits() {
            batch.incomplete_parent_paths.push(source.path.clone());
            batch.scan_errors.push(error);
            continue;
        }
        let root = PathBuf::from(&source.path);
        match std::fs::symlink_metadata(&root) {
            Ok(metadata) if metadata.is_dir() && !is_reparse_point(&metadata) => {}
            Ok(metadata) if !metadata.is_dir() => {
                batch.incomplete_parent_paths.push(source.path.clone());
                batch
                    .scan_errors
                    .push(format!("扫描根目录不是普通文件夹：{}", root.display()));
                continue;
            }
            Ok(_) => {
                batch.incomplete_parent_paths.push(source.path.clone());
                batch
                    .scan_errors
                    .push(format!("扫描根目录是重解析点，已跳过：{}", root.display()));
                continue;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                batch.incomplete_parent_paths.push(source.path.clone());
                batch.scan_errors.push(format!(
                    "读取扫描根目录失败：{}；{}",
                    root.display(),
                    error
                ));
                continue;
            }
        }

        let children = match std::fs::read_dir(&root) {
            Ok(children) => children,
            Err(error) => {
                batch.incomplete_parent_paths.push(source.path.clone());
                batch.scan_errors.push(format!(
                    "枚举扫描根目录失败：{}；{}",
                    root.display(),
                    error
                ));
                continue;
            }
        };
        let mut root_incomplete = false;
        for child in children {
            if !scan_budget.consume() {
                root_incomplete = true;
                batch.scan_errors.push(scan_budget.failure());
                break;
            }
            let child = match child {
                Ok(child) => child,
                Err(error) => {
                    root_incomplete = true;
                    batch.scan_errors.push(format!(
                        "读取扫描目录项失败：{}；{}",
                        root.display(),
                        error
                    ));
                    continue;
                }
            };
            let path = child.path();
            let metadata = match std::fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) => {
                    root_incomplete = true;
                    batch.scan_errors.push(format!(
                        "读取目录属性失败：{}；{}",
                        path.display(),
                        error
                    ));
                    continue;
                }
            };
            if !metadata.is_dir() || is_reparse_point(&metadata) {
                continue;
            }
            let modified_time = directory_modified_time(&path);
            let reusable = cached_sizes
                .get(&path.to_string_lossy().to_lowercase())
                .and_then(|entry| {
                    reusable_windows_clear_cached_size(entry, cache_is_fresh, modified_time)
                });
            match reusable
                .map(|(size, _)| size)
                .map(Ok)
                .unwrap_or_else(|| directory_size_without_reparse_points(&path, &mut scan_budget))
            {
                Ok(byte_count) => {
                    let name = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    scanned_cache_entries.push(WindowsClearScanCacheEntry {
                        path: path.clone(),
                        size: byte_count,
                        modified_time: reusable
                            .map(|(_, cached_modified_time)| cached_modified_time)
                            .unwrap_or(modified_time),
                    });
                    batch.measurements.push(WindowsClearDirectoryMeasurement {
                        name,
                        path: path.to_string_lossy().into_owned(),
                        parent_path: source.path.clone(),
                        label: source.label.clone(),
                        target_subdir: source.target_subdir.clone(),
                        byte_count,
                    });
                }
                Err(error) => {
                    root_incomplete = true;
                    batch.scan_errors.push(error);
                }
            }
        }
        if let Err(error) = scan_budget.ensure_within_limits() {
            root_incomplete = true;
            batch.scan_errors.push(error);
        }
        if root_incomplete {
            batch.incomplete_parent_paths.push(source.path.to_owned());
        }
    }
    batch
        .incomplete_parent_paths
        .sort_by_key(|path| path.to_lowercase());
    batch
        .incomplete_parent_paths
        .dedup_by(|left, right| left.eq_ignore_ascii_case(right));
    save_windows_clear_scan_cache(&active_roots, &batch, &scanned_cache_entries);
    Ok(batch)
}

#[derive(Clone, Debug)]
struct WindowsClearScanCacheEntry {
    path: PathBuf,
    size: u64,
    modified_time: u64,
}

#[derive(Clone, Debug)]
struct WindowsClearScanCache {
    created_at: u64,
    roots: Vec<PathBuf>,
    entries: Vec<WindowsClearScanCacheEntry>,
}

fn windows_clear_cache_is_fresh(
    cache: &WindowsClearScanCache,
    active_roots: &[PathBuf],
    now: u64,
) -> bool {
    cache.roots == active_roots && cache.created_at.saturating_add(10 * 60) >= now
}

fn reusable_windows_clear_cached_size(
    entry: &WindowsClearScanCacheEntry,
    cache_is_fresh: bool,
    modified_time: u64,
) -> Option<(u64, u64)> {
    (cache_is_fresh || entry.modified_time == modified_time)
        // The legacy scanner refreshes each entry's mtime even when it reuses
        // a still-fresh cached size. Preserve that baseline so the next scan
        // after TTL expiry only rescans directories changed since this scan.
        .then_some((entry.size, modified_time))
}

fn windows_clear_now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn directory_modified_time(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |duration| duration.as_secs())
}

#[cfg(windows)]
fn windows_clear_scan_cache_path() -> Option<PathBuf> {
    let path = std::env::var_os("LOCALAPPDATA").map(|local| {
        PathBuf::from(local)
            .join("tanaer")
            .join("WindowsClear")
            .join("cache")
            .join("scan_cache.json")
    })?;
    path.is_absolute().then_some(path)
}

#[cfg(windows)]
fn load_windows_clear_scan_cache() -> Option<WindowsClearScanCache> {
    let path = windows_clear_scan_cache_path()?;
    ensure_no_reparse_ancestors(&path).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    if value.get("version")?.as_u64()? != 3 {
        return None;
    }
    let roots = value
        .get("roots")?
        .as_array()?
        .iter()
        .map(|root| root.as_str().map(PathBuf::from))
        .collect::<Option<Vec<_>>>()?;
    let entries = value
        .get("entries")?
        .as_array()?
        .iter()
        .map(|entry| {
            Some(WindowsClearScanCacheEntry {
                path: PathBuf::from(entry.get("path")?.as_str()?),
                size: entry.get("size")?.as_u64()?,
                modified_time: entry.get("modified_time")?.as_u64()?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(WindowsClearScanCache {
        created_at: value.get("created_at")?.as_u64()?,
        roots,
        entries,
    })
}

#[cfg(not(windows))]
fn load_windows_clear_scan_cache() -> Option<WindowsClearScanCache> {
    None
}

#[cfg(windows)]
fn save_windows_clear_scan_cache(
    roots: &[PathBuf],
    batch: &WindowsClearMeasurementBatch,
    cache_entries: &[WindowsClearScanCacheEntry],
) {
    if !batch.incomplete_parent_paths.is_empty() {
        return;
    }
    let Some(path) = windows_clear_scan_cache_path() else {
        return;
    };
    let entries = cache_entries
        .iter()
        .map(|entry| {
            serde_json::json!({
                "path": entry.path,
                "size": entry.size,
                "modified_time": entry.modified_time,
                "scanned_time": windows_clear_now_secs(),
            })
        })
        .collect::<Vec<_>>();
    let value = serde_json::json!({
        "version": 3,
        "created_at": windows_clear_now_secs(),
        "roots": roots,
        "entries": entries,
    });
    let Some(parent) = path.parent() else {
        return;
    };
    if ensure_no_reparse_ancestors(parent).is_ok()
        && std::fs::create_dir_all(parent).is_ok()
        && ensure_no_reparse_ancestors(&path).is_ok()
    {
        if let Ok(contents) = serde_json::to_vec(&value) {
            let _ = std::fs::write(path, contents);
        }
    }
}

#[cfg(not(windows))]
fn save_windows_clear_scan_cache(
    _roots: &[PathBuf],
    _batch: &WindowsClearMeasurementBatch,
    _cache_entries: &[WindowsClearScanCacheEntry],
) {
}

#[cfg(windows)]
fn directory_size_without_reparse_points(
    root: &Path,
    scan_budget: &mut WindowsClearScanBudget,
) -> Result<u64, String> {
    let mut pending = vec![root.to_path_buf()];
    let mut total = 0u64;
    while let Some(directory) = pending.pop() {
        let entries = std::fs::read_dir(&directory)
            .map_err(|error| format!("枚举目录失败：{}；{}", directory.display(), error))?;
        for entry in entries {
            if !scan_budget.consume() {
                return Err(scan_budget.failure());
            }
            let entry = entry
                .map_err(|error| format!("读取目录项失败：{}；{}", directory.display(), error))?;
            let path = entry.path();
            let metadata = std::fs::symlink_metadata(&path)
                .map_err(|error| format!("读取路径属性失败：{}；{}", path.display(), error))?;
            if is_reparse_point(&metadata) {
                continue;
            }
            if metadata.is_dir() {
                pending.push(path);
            } else if metadata.is_file() {
                total = total.saturating_add(metadata.len());
            }
        }
    }
    Ok(total)
}

#[cfg(windows)]
fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_type().is_symlink()
        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(windows)]
fn migrate_windows_clear(
    candidate: &WindowsClearCandidate,
    target_root: &str,
    execution: WindowsClearMigrationExecution<'_>,
) -> Result<WindowsClearMigrationRecord, AppError> {
    use std::time::{SystemTime, UNIX_EPOCH};

    let WindowsClearMigrationExecution {
        batch_id,
        batch_timestamp,
        pause,
        copy_settings,
        allow_existing_target_merge,
        on_bytes_copied,
    } = execution;

    let source = PathBuf::from(&candidate.path);
    let source_parent = PathBuf::from(&candidate.parent_path);
    let requested_root = PathBuf::from(target_root.trim());
    if candidate.name.is_empty()
        || candidate.name.contains(['\\', '/', ':'])
        || candidate.target_subdir.is_empty()
        || Path::new(&candidate.target_subdir).components().count() != 1
        || Path::new(&candidate.target_subdir)
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        return Err(AppError::new("WindowsClear 候选名称或目标分类无效。"));
    }
    if !source.is_absolute()
        || !source_parent.is_absolute()
        || source.parent() != Some(source_parent.as_path())
        || source.file_name().and_then(|name| name.to_str()) != Some(candidate.name.as_str())
        || !source_is_allowed_app_directory(&source)
    {
        return Err(AppError::new("源目录不再是扫描时的一级目录，已阻止迁移。"));
    }
    ensure_no_reparse_ancestors(&source_parent).map_err(AppError::new)?;
    let source_metadata = std::fs::symlink_metadata(&source)
        .map_err(|error| AppError::new(format!("读取源目录失败：{error}")))?;
    if !source_metadata.is_dir() || is_reparse_point(&source_metadata) {
        return Err(AppError::new("源目录已变化或是重解析点，已阻止迁移。"));
    }
    if !requested_root.is_absolute()
        || !path_on_system_drive(&source)
        || !path_on_fixed_non_system_drive(&requested_root)
    {
        return Err(AppError::new(
            "源目录必须在系统盘，目标必须在非系统固定磁盘。",
        ));
    }
    let source_manifest = collect_manifest(&source).map_err(AppError::new)?;
    let source_size = source_manifest
        .values()
        .fold(0u64, |total, (size, _)| total.saturating_add(*size));
    if source_size == 0 || source_size != candidate.byte_count {
        return Err(AppError::new(format!(
            "源目录大小已变化（预览 {} 字节，当前 {} 字节），请重新扫描后再试。",
            candidate.byte_count, source_size
        )));
    }
    let target_parent = requested_root.join(&candidate.target_subdir);
    let target = target_parent.join(&candidate.name);
    if paths_overlap(&source, &target) {
        return Err(AppError::new("目标目录与源目录重叠，已阻止迁移。"));
    }
    ensure_no_reparse_ancestors(&requested_root).map_err(AppError::new)?;
    ensure_no_reparse_ancestors(&target_parent).map_err(AppError::new)?;

    let existing_target_manifest = match std::fs::symlink_metadata(&target) {
        Ok(metadata) if metadata.is_dir() && !is_reparse_point(&metadata) => {
            authorize_windows_clear_existing_target_merge(true, allow_existing_target_merge)
                .map_err(AppError::new)?;
            Some(collect_manifest(&target).map_err(AppError::new)?)
        }
        Ok(_) => {
            return Err(AppError::new(
                "现有目标不是普通目录或包含重解析项，已阻止增量迁移。",
            ));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(AppError::new(format!("检查现有目标目录失败：{error}")));
        }
    };
    let target_preexisted = existing_target_manifest.is_some();
    let required_bytes = existing_target_manifest.as_ref().map_or_else(
        || {
            source_size
                .saturating_mul(2)
                .saturating_add(64 * 1024 * 1024)
        },
        |target_manifest| {
            let merge_headroom = windows_clear_merge_headroom(
                &source_manifest,
                target_manifest,
                copy_settings.worker_count(),
            );
            if merge_headroom == 0 {
                0
            } else {
                merge_headroom.saturating_add(64 * 1024 * 1024)
            }
        },
    );
    let available = available_bytes(&target_parent).map_err(AppError::new)?;
    if available <= required_bytes {
        return Err(AppError::new(format!(
            "目标磁盘空间不足：至少需要 {required_bytes} 字节，目前可用 {available} 字节。"
        )));
    }
    std::fs::create_dir_all(&target_parent)
        .map_err(|error| AppError::new(format!("创建目标目录失败：{error}")))?;
    ensure_no_reparse_ancestors(&target_parent).map_err(AppError::new)?;

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let stage = target_parent.join(format!(".{}.antidefender-{nonce}.partial", candidate.name));
    let backup = source_parent.join(format!(".{}.antidefender-{nonce}.backup", candidate.name));
    let safely_skipped = if existing_target_manifest.is_some() {
        merge_windows_clear_tree(
            &source,
            &target,
            pause,
            copy_settings.worker_count(),
            on_bytes_copied,
        )
        .map_err(|error| {
            AppError::new(format!(
                "增量同步失败，源目录保留；现有目标可能已部分更新，请复核目标目录：{error}"
            ))
        })?
    } else {
        if let Err(error) = copy_tree_with_progress_parallel(
            &source,
            &stage,
            pause,
            copy_settings.worker_count(),
            on_bytes_copied,
        ) {
            let _ = std::fs::remove_dir_all(&stage);
            return Err(AppError::new(format!(
                "复制到暂存目录失败，源目录保留：{error}"
            )));
        }
        match collect_manifest(&stage) {
            Ok(actual) if actual == source_manifest => {}
            Ok(_) => {
                let _ = std::fs::remove_dir_all(&stage);
                return Err(AppError::new("目标副本 SHA-256 清单不匹配，源目录保留。"));
            }
            Err(error) => {
                let _ = std::fs::remove_dir_all(&stage);
                return Err(AppError::new(format!(
                    "复核目标副本失败，源目录保留：{error}"
                )));
            }
        }
        if let Err(error) = std::fs::rename(&stage, &target) {
            let _ = std::fs::remove_dir_all(&stage);
            return Err(AppError::new(format!(
                "发布已校验副本失败，源目录保留：{error}"
            )));
        }
        std::collections::BTreeSet::new()
    };
    let target_manifest = collect_manifest(&target).map_err(|error| {
        if target_preexisted {
            AppError::new(format!(
                "复核增量同步目标失败，源目录保留；现有目标可能已部分更新，请复核目标目录：{error}"
            ))
        } else {
            AppError::new(error)
        }
    })?;
    if !windows_clear_manifest_contains_source(&target_manifest, &source_manifest, &safely_skipped)
    {
        return Err(AppError::new(if target_preexisted {
            "增量同步后的现有目标未包含全部可复制源文件，源目录保留；目标可能已部分更新，请复核目标目录。"
        } else {
            "目标副本未包含全部可复制源文件，源目录保留。"
        }));
    }
    let target_size = target_manifest
        .values()
        .fold(0u64, |total, (size, _)| total.saturating_add(*size));
    if let Err(error) = std::fs::rename(&source, &backup) {
        return Err(AppError::new(format!(
            "目标副本已验证并保留于 {}，但源目录正在使用或无法暂存：{error}",
            target.display()
        )));
    }
    match collect_manifest(&backup) {
        Ok(current) if current == source_manifest => {}
        validation => {
            let detail = match validation {
                Ok(_) => "源目录在校验期间发生变化".to_owned(),
                Err(error) => format!("暂存后的源目录无法复核：{error}"),
            };
            return match std::fs::rename(&backup, &source) {
                Ok(()) => Err(AppError::new(format!(
                    "{detail}，已恢复源目录；已验证目标副本保留于 {}。",
                    target.display()
                ))),
                Err(restore_error) => Err(AppError::new(format!(
                    "{detail}且无法恢复源目录；原数据位于 {}，已验证副本位于 {}：{restore_error}",
                    backup.display(),
                    target.display()
                ))),
            };
        }
    }
    if let Err(error) = create_junction(&source, &target) {
        return match std::fs::rename(&backup, &source) {
            Ok(()) => Err(AppError::new(format!(
                "创建 Junction 失败，源目录已恢复，目标副本保留于 {}：{error}",
                target.display()
            ))),
            Err(restore_error) => Err(AppError::new(format!(
                "创建 Junction 和恢复源目录均失败；原数据位于 {}，目标副本位于 {}。链接错误：{error}；恢复错误：{restore_error}",
                backup.display(),
                target.display()
            ))),
        };
    }
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let record = WindowsClearMigrationRecord {
        id: app_core::operation_id::OperationId::new().to_string(),
        name: candidate.name.clone(),
        source_path: source.to_string_lossy().into_owned(),
        target_path: target.to_string_lossy().into_owned(),
        size_bytes: target_size,
        timestamp,
        batch_id: Some(batch_id.to_owned()),
        batch_timestamp: Some(batch_timestamp),
    };
    let mut records = match load_history() {
        Ok(records) => records,
        Err(error) => {
            let _ = remove_junction(&source);
            return match std::fs::rename(&backup, &source) {
                Ok(()) => Err(error),
                Err(restore_error) => Err(AppError::new(format!(
                    "读取历史失败且源目录恢复失败；原数据位于 {}，目标副本位于 {}：{error}；{restore_error}",
                    backup.display(),
                    target.display()
                ))),
            };
        }
    };
    records.push(record.clone());
    if let Err(error) = save_history(&records) {
        let _ = remove_junction(&source);
        return match std::fs::rename(&backup, &source) {
            Ok(()) => Err(AppError::new(format!(
                "保存历史记录失败，源目录已恢复，目标副本保留于 {}：{error}",
                target.display()
            ))),
            Err(restore_error) => Err(AppError::new(format!(
                "保存历史记录及恢复源目录失败；原数据位于 {}，目标副本位于 {}：{error}；{restore_error}",
                backup.display(),
                target.display()
            ))),
        };
    }
    match collect_manifest(&backup) {
        Ok(current) if current == source_manifest => {}
        Ok(_) => {
            return Err(AppError::new(format!(
                "迁移和历史记录已完成，但旧源目录在操作期间发生变化，为保护新数据而保留于 {}。",
                backup.display()
            )));
        }
        Err(error) => {
            return Err(AppError::new(format!(
                "迁移和历史记录已完成，但无法复核旧源目录，已保留于 {}：{error}",
                backup.display()
            )));
        }
    }
    if let Err(error) = std::fs::remove_dir_all(&backup) {
        return Err(AppError::new(format!(
            "迁移和历史记录已完成，原目录备份未能清理并保留于 {}：{error}",
            backup.display()
        )));
    }
    Ok(record)
}

#[cfg(windows)]
fn authorize_windows_clear_existing_target_merge(
    target_exists: bool,
    explicitly_confirmed: bool,
) -> Result<(), &'static str> {
    if target_exists && !explicitly_confirmed {
        Err("目标目录已存在同名目录；覆盖同路径文件需要单独确认。")
    } else {
        Ok(())
    }
}

#[cfg(windows)]
fn windows_clear_merge_headroom(
    source: &std::collections::BTreeMap<String, (u64, String)>,
    target: &std::collections::BTreeMap<String, (u64, String)>,
    worker_count: usize,
) -> u64 {
    let target_by_path = target
        .iter()
        .map(|(path, content)| (normalize_windows_clear_manifest_path(path), content))
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut replacement_sizes = source
        .iter()
        .filter(|(path, content)| {
            target_by_path
                .get(&normalize_windows_clear_manifest_path(path))
                .map_or(true, |existing| *existing != *content)
        })
        .map(|(_, (size, _))| *size)
        .collect::<Vec<_>>();
    replacement_sizes.sort_unstable_by(|left, right| right.cmp(left));
    replacement_sizes
        .into_iter()
        .take(worker_count.clamp(1, 16))
        .fold(0u64, u64::saturating_add)
}

#[cfg(windows)]
fn windows_clear_manifest_contains_source(
    target: &std::collections::BTreeMap<String, (u64, String)>,
    source: &std::collections::BTreeMap<String, (u64, String)>,
    safely_skipped: &std::collections::BTreeSet<String>,
) -> bool {
    let target_by_path = target
        .iter()
        .map(|(path, content)| (normalize_windows_clear_manifest_path(path), content))
        .collect::<std::collections::BTreeMap<_, _>>();
    source.iter().all(|(path, content)| {
        safely_skipped.contains(&normalize_windows_clear_manifest_path(path))
            || target_by_path
                .get(&normalize_windows_clear_manifest_path(path))
                .is_some_and(|actual| *actual == content)
    })
}

#[cfg(windows)]
fn normalize_windows_clear_manifest_path(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}

#[cfg(windows)]
fn merge_windows_clear_tree(
    source: &Path,
    target: &Path,
    pause: &app_core::pause_token::PauseToken,
    worker_count: usize,
    on_bytes_copied: &(dyn Fn(u64) + Send + Sync),
) -> Result<std::collections::BTreeSet<String>, String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Mutex};

    type MergeTask = (PathBuf, PathBuf, std::fs::Permissions, String, u64);
    let worker_count = worker_count.clamp(1, 16);
    let (sender, receiver) = mpsc::sync_channel::<MergeTask>(worker_count.saturating_mul(4).max(4));
    let receiver = Mutex::new(receiver);
    let failed = AtomicBool::new(false);
    let worker_error = Mutex::new(None::<String>);
    let skipped_paths = Mutex::new(std::collections::BTreeSet::new());

    let walk_result = std::thread::scope(|scope| {
        for _ in 0..worker_count {
            let receiver = &receiver;
            let failed = &failed;
            let worker_error = &worker_error;
            let skipped_paths = &skipped_paths;
            scope.spawn(move || loop {
                let task = match receiver.lock() {
                    Ok(receiver) => receiver.recv(),
                    Err(_) => break,
                };
                let Ok((source_file, target_file, permissions, relative, size)) = task else {
                    break;
                };
                if failed.load(Ordering::Acquire) {
                    continue;
                }
                match copy_windows_clear_merge_file(
                    &source_file,
                    &target_file,
                    permissions,
                    size,
                    pause,
                    on_bytes_copied,
                ) {
                    Ok(WindowsClearMergeFileResult::Copied) => {}
                    Ok(WindowsClearMergeFileResult::SkippedLocked) => {
                        if let Ok(mut paths) = skipped_paths.lock() {
                            paths.insert(normalize_windows_clear_manifest_path(&relative));
                        }
                    }
                    Err(error) => {
                        failed.store(true, Ordering::Release);
                        if let Ok(mut slot) = worker_error.lock() {
                            if slot.is_none() {
                                *slot = Some(error);
                            }
                        }
                    }
                }
            });
        }
        let result = enqueue_windows_clear_merge_tasks(source, target, &sender, &failed);
        if result.is_err() {
            failed.store(true, Ordering::Release);
        }
        drop(sender);
        result
    });
    if let Some(error) = worker_error
        .into_inner()
        .map_err(|_| "增量复制错误状态损坏。".to_owned())?
    {
        return Err(error);
    }
    walk_result?;
    skipped_paths
        .into_inner()
        .map_err(|_| "增量复制跳过项状态损坏。".to_owned())
}

#[cfg(windows)]
fn enqueue_windows_clear_merge_tasks(
    source: &Path,
    target: &Path,
    sender: &std::sync::mpsc::SyncSender<(PathBuf, PathBuf, std::fs::Permissions, String, u64)>,
    failed: &std::sync::atomic::AtomicBool,
) -> Result<(), String> {
    let mut pending = vec![(source.to_path_buf(), target.to_path_buf(), PathBuf::new())];
    while let Some((source_directory, target_directory, relative_directory)) = pending.pop() {
        for item in std::fs::read_dir(&source_directory)
            .map_err(|error| format!("枚举源目录失败：{}；{error}", source_directory.display()))?
        {
            if failed.load(std::sync::atomic::Ordering::Acquire) {
                return Err("增量复制因文件错误而停止继续扫描。".to_owned());
            }
            let item = item.map_err(|error| {
                format!("读取源目录项失败：{}；{error}", source_directory.display())
            })?;
            let source_path = item.path();
            let metadata = std::fs::symlink_metadata(&source_path).map_err(|error| {
                format!("读取源路径属性失败：{}；{error}", source_path.display())
            })?;
            if is_reparse_point(&metadata) {
                return Err(format!(
                    "增量复制期间发现重解析项：{}",
                    source_path.display()
                ));
            }
            let relative = relative_directory.join(item.file_name());
            let target_path = target_directory.join(item.file_name());
            if metadata.is_dir() {
                match std::fs::symlink_metadata(&target_path) {
                    Ok(target_metadata)
                        if target_metadata.is_dir() && !is_reparse_point(&target_metadata) => {}
                    Ok(_) => {
                        return Err(format!(
                            "源目录与现有目标类型冲突：{}",
                            target_path.display()
                        ));
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        std::fs::create_dir(&target_path).map_err(|error| {
                            format!("创建目标目录失败：{}；{error}", target_path.display())
                        })?;
                    }
                    Err(error) => {
                        return Err(format!(
                            "检查现有目标目录失败：{}；{error}",
                            target_path.display()
                        ));
                    }
                }
                pending.push((source_path, target_path, relative));
            } else if metadata.is_file() {
                sender
                    .send((
                        source_path,
                        target_path,
                        metadata.permissions(),
                        relative.to_string_lossy().replace('/', "\\"),
                        metadata.len(),
                    ))
                    .map_err(|_| "增量复制工作线程已退出。".to_owned())?;
            }
        }
    }
    Ok(())
}

#[cfg(windows)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WindowsClearMergeFileResult {
    Copied,
    SkippedLocked,
}

#[cfg(windows)]
fn copy_windows_clear_merge_file(
    source: &Path,
    target: &Path,
    permissions: std::fs::Permissions,
    size: u64,
    pause: &app_core::pause_token::PauseToken,
    on_bytes_copied: &(dyn Fn(u64) + Send + Sync),
) -> Result<WindowsClearMergeFileResult, String> {
    use std::io::{Read, Write};
    use std::time::Duration;

    match std::fs::symlink_metadata(target) {
        Ok(metadata) => {
            if is_reparse_point(&metadata) {
                return Err(format!("现有目标是重解析项：{}", target.display()));
            }
            if metadata.is_dir() {
                return Err(format!("源文件与现有目标类型冲突：{}", target.display()));
            }
            if metadata.is_file()
                && metadata.len() == size
                && windows_clear_file_modified_time(source).ok()
                    == windows_clear_file_modified_time(target).ok()
                && crate::sha256::sha256_file(source).is_ok_and(|source_hash| {
                    crate::sha256::sha256_file(target)
                        .is_ok_and(|target_hash| target_hash == source_hash)
                })
            {
                on_bytes_copied(size);
                return Ok(WindowsClearMergeFileResult::Copied);
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "检查现有目标文件失败：{}；{error}",
                target.display()
            ));
        }
    }

    for attempt in 0..3 {
        let parent = target
            .parent()
            .ok_or_else(|| format!("无法定位目标文件目录：{}", target.display()))?;
        let temporary = parent.join(format!(
            ".antidefender-windows-clear-{}.partial",
            app_core::operation_id::OperationId::new()
        ));
        let copy_result = (|| -> std::io::Result<()> {
            let mut input = std::fs::File::open(source)?;
            let mut output = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)?;
            let mut buffer = [0u8; 64 * 1024];
            loop {
                pause.wait_if_paused();
                let bytes_read = input.read(&mut buffer)?;
                if bytes_read == 0 {
                    break;
                }
                output.write_all(&buffer[..bytes_read])?;
                on_bytes_copied(bytes_read as u64);
            }
            output.flush()?;
            drop(output);
            std::fs::set_permissions(&temporary, permissions.clone())?;
            replace_windows_clear_file(&temporary, target)
        })();
        match copy_result {
            Ok(()) => return Ok(WindowsClearMergeFileResult::Copied),
            Err(error) => {
                let _ = std::fs::remove_file(&temporary);
                let raw = error.raw_os_error();
                let lockish = matches!(raw, Some(5 | 32 | 33));
                if lockish && windows_clear_safe_locked_file_to_skip(source) {
                    on_bytes_copied(size);
                    return Ok(WindowsClearMergeFileResult::SkippedLocked);
                }
                if lockish && attempt < 2 {
                    std::thread::sleep(Duration::from_millis(300));
                    continue;
                }
                return Err(format!("复制文件失败：{}；{error}", source.display()));
            }
        }
    }
    Err(format!("复制文件失败：{}。", source.display()))
}

#[cfg(windows)]
fn windows_clear_file_modified_time(path: &Path) -> std::io::Result<u64> {
    std::fs::metadata(path)?
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .map_err(std::io::Error::other)
}

#[cfg(windows)]
fn windows_clear_safe_locked_file_to_skip(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("LOCK"))
        && path
            .to_string_lossy()
            .to_lowercase()
            .contains("\\leveldb\\")
}

#[cfg(windows)]
fn replace_windows_clear_file(source: &Path, target: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };

    let source = source
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let target = target
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let moved = unsafe {
        MoveFileExW(
            PCWSTR::from_raw(source.as_ptr()),
            PCWSTR::from_raw(target.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if moved.as_bool() {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(windows)]
fn restore_windows_clear(
    record_id: &str,
    copy_settings: WindowsClearCopySettings,
) -> Result<WindowsClearMigrationRecord, AppError> {
    let mut records = load_history()?;
    let index = records
        .iter()
        .position(|record| record.id == record_id)
        .ok_or_else(|| AppError::new("WindowsClear 历史记录不存在。"))?;
    let record = records[index].clone();
    if record.id.is_empty()
        || !record
            .id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-')
    {
        return Err(AppError::new("WindowsClear 历史编号格式无效。"));
    }
    let source = PathBuf::from(&record.source_path);
    let target = PathBuf::from(&record.target_path);
    if !source.is_absolute()
        || !target.is_absolute()
        || source.file_name().and_then(|name| name.to_str()) != Some(record.name.as_str())
        || target.file_name().and_then(|name| name.to_str()) != Some(record.name.as_str())
        || !path_on_system_drive(&source)
        || !path_on_fixed_non_system_drive(&target)
        || !source_is_allowed_app_directory(&source)
    {
        return Err(AppError::new(
            "WindowsClear 历史路径不符合迁移策略，已停止还原。",
        ));
    }
    let expected_target_parent = match source_parent_category(source.parent().unwrap()) {
        Some(category) => category,
        None => {
            return Err(AppError::new(
                "WindowsClear 源目录分类无法识别，已阻止迁移。",
            ));
        }
    };
    if target
        .parent()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        != Some(expected_target_parent.as_str())
    {
        return Err(AppError::new("WindowsClear 历史目标分类与源目录不匹配。"));
    }
    let metadata = std::fs::symlink_metadata(&source)
        .map_err(|error| AppError::new(format!("读取源链接失败：{error}")))?;
    if !is_reparse_point(&metadata) || !source.is_dir() {
        return Err(AppError::new(
            "还原位置不是目录链接，为保护现有数据已停止。",
        ));
    }
    let actual_target = std::fs::canonicalize(&source)
        .map_err(|error| AppError::new(format!("解析 Junction 目标失败：{error}")))?;
    let expected_target = std::fs::canonicalize(&target)
        .map_err(|error| AppError::new(format!("迁移目标不存在：{error}")))?;
    if !same_path(&actual_target, &expected_target) {
        return Err(AppError::new(
            "源 Junction 指向与历史记录不一致的目标，已停止还原。",
        ));
    }
    ensure_no_reparse_ancestors(source.parent().unwrap_or(Path::new(".")))
        .map_err(AppError::new)?;
    ensure_no_reparse_ancestors(target.parent().unwrap_or(Path::new(".")))
        .map_err(AppError::new)?;
    let target_manifest = collect_manifest(&target).map_err(AppError::new)?;
    let stage = source.with_file_name(format!(".{}.antidefender-restore", record.id));
    if stage.exists() {
        return Err(AppError::new("还原暂存目录已存在，为保护数据已停止。"));
    }
    if let Err(error) = copy_tree_with_progress_parallel(
        &target,
        &stage,
        &app_core::pause_token::PauseToken::default(),
        copy_settings.worker_count(),
        &|_| {},
    ) {
        let _ = std::fs::remove_dir_all(&stage);
        return Err(AppError::new(format!(
            "复制还原文件失败；Junction 和目标保留：{error}"
        )));
    }
    let restored_manifest = match collect_manifest(&stage) {
        Ok(manifest) => manifest,
        Err(error) => {
            let _ = std::fs::remove_dir_all(&stage);
            return Err(AppError::new(format!(
                "复核还原副本失败；Junction 和目标保留：{error}"
            )));
        }
    };
    if restored_manifest != target_manifest {
        let _ = std::fs::remove_dir_all(&stage);
        return Err(AppError::new(
            "还原副本 SHA-256 校验失败；Junction 和目标保留。",
        ));
    }
    remove_junction(&source)?;
    if let Err(error) = std::fs::rename(&stage, &source) {
        let link_result = create_junction(&source, &target);
        if link_result.is_ok() {
            let _ = std::fs::remove_dir_all(&stage);
        }
        return Err(AppError::new(format!(
            "放置还原目录失败：{error}；恢复 Junction：{}；还原暂存目录：{}。",
            link_result.map_or_else(
                |link_error| format!("失败：{link_error}"),
                |_| "成功".to_owned()
            ),
            stage.display()
        )));
    }
    records.remove(index);
    if let Err(error) = save_history(&records) {
        let backup = source.with_file_name(format!(".{}.antidefender-restored", record.id));
        let rollback = std::fs::rename(&source, &backup).and_then(|()| {
            create_junction(&source, &target)
                .map_err(|junction_error| std::io::Error::other(junction_error.to_string()))
        });
        return Err(AppError::new(format!(
            "原目录已还原，但历史记录更新失败：{error}；回滚状态：{}；还原副本：{}。",
            rollback.map_or_else(
                |rollback_error| format!("失败：{rollback_error}"),
                |_| "成功".to_owned()
            ),
            backup.display()
        )));
    }
    match collect_manifest(&target) {
        Ok(current) if current == target_manifest => {}
        Ok(_) => {
            return Err(AppError::new(format!(
                "原目录已还原，但目标目录在操作期间发生变化，保留目标副本：{}。",
                target.display()
            )));
        }
        Err(error) => {
            return Err(AppError::new(format!(
                "原目录已还原，但无法复核待清理的目标目录，保留于 {}：{error}",
                target.display()
            )));
        }
    }
    let cleanup_backup = target.with_file_name(format!(".{}.antidefender-cleanup", record.id));
    if let Err(error) = std::fs::rename(&target, &cleanup_backup) {
        return Err(AppError::new(format!(
            "原目录已还原且历史已移除，目标副本因占用无法暂存，仍保留于 {}：{error}",
            target.display()
        )));
    }
    match collect_manifest(&cleanup_backup) {
        Ok(current) if current == target_manifest => {}
        validation => {
            let detail = match validation {
                Ok(_) => "目标副本在清理前发生变化".to_owned(),
                Err(error) => format!("无法复核待清理目标副本：{error}"),
            };
            return match std::fs::rename(&cleanup_backup, &target) {
                Ok(()) => Err(AppError::new(format!(
                    "原目录已还原；{detail}，目标副本已放回 {}。",
                    target.display()
                ))),
                Err(restore_error) => Err(AppError::new(format!(
                    "原目录已还原；{detail}且目标副本放回失败，副本保留于 {}：{restore_error}",
                    cleanup_backup.display()
                ))),
            };
        }
    }
    if let Err(error) = std::fs::remove_dir_all(&cleanup_backup) {
        return Err(AppError::new(format!(
            "原目录已还原且历史已移除，目标副本未能清理并保留于 {}：{error}",
            cleanup_backup.display()
        )));
    }
    Ok(record)
}

#[cfg(windows)]
fn history_file_path() -> Result<PathBuf, AppError> {
    let local = std::env::var_os("LOCALAPPDATA")
        .ok_or_else(|| AppError::new("未设置 LOCALAPPDATA，无法读取 WindowsClear 历史。"))?;
    let path = PathBuf::from(local)
        .join("tanaer")
        .join("WindowsClear")
        .join("data")
        .join("history.json");
    if !path.is_absolute() {
        return Err(AppError::new(
            "LOCALAPPDATA 不是绝对路径，拒绝访问 WindowsClear 历史。",
        ));
    }
    if let Some(parent) = path.parent() {
        ensure_no_reparse_ancestors(parent).map_err(AppError::new)?;
    }
    Ok(path)
}

#[cfg(windows)]
fn load_history() -> Result<Vec<WindowsClearMigrationRecord>, AppError> {
    let path = history_file_path()?;
    if !path.exists() {
        return Ok(Vec::new());
    }
    let contents = std::fs::read_to_string(&path)
        .map_err(|error| AppError::new(format!("读取 WindowsClear 历史失败：{error}")))?;
    let values: serde_json::Value = serde_json::from_str(&contents).map_err(|error| {
        AppError::new(format!("WindowsClear 历史格式无效，未覆盖原文件：{error}"))
    })?;
    let records = values
        .as_array()
        .ok_or_else(|| AppError::new("WindowsClear 历史不是数组，未覆盖原文件。"))?
        .iter()
        .map(|value| {
            let field = |name: &str| {
                value
                    .get(name)
                    .ok_or_else(|| AppError::new(format!("WindowsClear 历史缺少字段 {name}。")))
            };
            let string = |name: &str| -> Result<String, AppError> {
                field(name)?.as_str().map(str::to_owned).ok_or_else(|| {
                    AppError::new(format!("WindowsClear 历史字段 {name} 格式无效。"))
                })
            };
            Ok(WindowsClearMigrationRecord {
                id: string("id")?,
                name: string("name")?,
                source_path: string("source_path")?,
                target_path: string("target_path")?,
                size_bytes: field("size_bytes")?
                    .as_u64()
                    .ok_or_else(|| AppError::new("WindowsClear 历史大小格式无效。"))?,
                timestamp: field("timestamp")?
                    .as_u64()
                    .ok_or_else(|| AppError::new("WindowsClear 历史时间格式无效。"))?,
                batch_id: value
                    .get("batch_id")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned),
                batch_timestamp: value
                    .get("batch_timestamp")
                    .and_then(serde_json::Value::as_u64),
            })
        })
        .collect::<Result<Vec<_>, AppError>>()?;
    Ok(records)
}

#[cfg(windows)]
fn save_history(records: &[WindowsClearMigrationRecord]) -> Result<(), AppError> {
    let path = history_file_path()?;
    let parent = path
        .parent()
        .ok_or_else(|| AppError::new("无法定位 WindowsClear 历史目录。"))?;
    ensure_no_reparse_ancestors(parent).map_err(AppError::new)?;
    std::fs::create_dir_all(parent)
        .map_err(|error| AppError::new(format!("创建 WindowsClear 历史目录失败：{error}")))?;
    ensure_no_reparse_ancestors(parent).map_err(AppError::new)?;
    let temporary = path.with_extension(format!(
        "{}.tmp",
        app_core::operation_id::OperationId::new()
    ));
    let serializable = records
        .iter()
        .map(|record| {
            serde_json::json!({
                "id": record.id,
                "name": record.name,
                "source_path": record.source_path,
                "target_path": record.target_path,
                "size_bytes": record.size_bytes,
                "timestamp": record.timestamp,
                "batch_id": record.batch_id,
                "batch_timestamp": record.batch_timestamp,
            })
        })
        .collect::<Vec<_>>();
    let bytes = serde_json::to_vec_pretty(&serializable)
        .map_err(|error| AppError::new(format!("编码 WindowsClear 历史失败：{error}")))?;
    std::fs::write(&temporary, bytes)
        .map_err(|error| AppError::new(format!("写入 WindowsClear 临时历史失败：{error}")))?;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    let source = temporary
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let destination = path
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let moved = unsafe {
        MoveFileExW(
            PCWSTR::from_raw(source.as_ptr()),
            PCWSTR::from_raw(destination.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if !moved.as_bool() {
        let error = std::io::Error::last_os_error();
        let _ = std::fs::remove_file(temporary);
        return Err(AppError::new(format!(
            "发布 WindowsClear 历史失败：{error}"
        )));
    }
    Ok(())
}

#[cfg(windows)]
fn create_junction(link: &Path, target: &Path) -> Result<(), AppError> {
    // cmd.exe is only used for mklink; reject command-shell metacharacters in both paths.
    let unsafe_chars = ['"', '%', '!', '&', '|', '<', '>', '^', '(', ')', '\n', '\r'];
    for path in [link, target] {
        if path
            .to_string_lossy()
            .chars()
            .any(|character| unsafe_chars.contains(&character))
        {
            return Err(AppError::new(
                "路径含有 cmd 元字符，无法安全创建 Junction。",
            ));
        }
    }
    let executable = Path::new("cmd.exe");
    let output = crate::run_hidden_output(
        std::process::Command::new(executable)
            .args(["/d", "/c", "mklink", "/J"])
            .arg(link)
            .arg(target),
        executable,
    )
    .map_err(|error| AppError::new(format!("启动 mklink 失败：{error}")))?;
    if output.status.success() {
        Ok(())
    } else {
        let detail = if output.stderr.is_empty() {
            String::from_utf8_lossy(&output.stdout).trim().to_owned()
        } else {
            String::from_utf8_lossy(&output.stderr).trim().to_owned()
        };
        Err(AppError::new(format!("创建 Junction 失败：{}", detail)))
    }
}

#[cfg(windows)]
fn remove_junction(path: &Path) -> Result<(), AppError> {
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| AppError::new(format!("读取待移除 Junction 失败：{error}")))?;
    if !is_reparse_point(&metadata) {
        return Err(AppError::new("目标路径已不是重解析链接，拒绝删除。"));
    }
    std::fs::remove_dir(path).map_err(|error| AppError::new(format!("移除 Junction 失败：{error}")))
}

#[cfg(windows)]
fn same_path(left: &Path, right: &Path) -> bool {
    left.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .eq_ignore_ascii_case(right.to_string_lossy().trim_end_matches(['\\', '/']))
}

#[cfg(windows)]
fn source_is_allowed_app_directory(source: &Path) -> bool {
    path_on_system_drive(source)
        && source
            .parent()
            .is_some_and(|parent| parent.is_absolute() && parent.is_dir())
}

#[cfg(windows)]
fn source_parent_category(source_parent: &Path) -> Option<String> {
    source_parent
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_owned)
}

#[cfg(all(test, windows))]
mod tests {
    use super::{
        authorize_windows_clear_existing_target_merge, create_junction, merge_windows_clear_tree,
        remove_junction, reusable_windows_clear_cached_size, windows_clear_cache_is_fresh,
        WindowsClearFolderScanner, WindowsClearScanBudget, WindowsClearScanCache,
        WindowsClearScanCacheEntry, WindowsClearScanner,
    };
    use app_core::windows_clear::{scan_windows_clear_folders, WindowsClearScanSource};
    use std::time::Duration;

    #[test]
    fn scan_budget_fails_closed_after_entry_limit_or_deadline() {
        let mut entries = WindowsClearScanBudget::with_limits(1, Duration::from_secs(10));
        assert!(entries.consume());
        assert!(!entries.consume());
        assert!(entries.ensure_within_limits().is_err());

        let mut elapsed = WindowsClearScanBudget::with_limits(10, Duration::ZERO);
        assert!(!elapsed.consume());
        assert!(elapsed.ensure_within_limits().is_err());
    }

    #[test]
    fn scan_cache_requires_matching_roots_and_obeys_ttl_and_directory_mtime() {
        let root = std::path::PathBuf::from(r"C:\Users\example\AppData\Local");
        let cache = WindowsClearScanCache {
            created_at: 1_000,
            roots: vec![root.clone()],
            entries: Vec::new(),
        };
        let entry = WindowsClearScanCacheEntry {
            path: root.join("SomeApp"),
            size: 4_096,
            modified_time: 900,
        };

        assert!(windows_clear_cache_is_fresh(
            &cache,
            std::slice::from_ref(&root),
            1_600
        ));
        assert!(!windows_clear_cache_is_fresh(
            &cache,
            &[root.join("other")],
            1_100
        ));
        assert!(!windows_clear_cache_is_fresh(&cache, &[root], 1_601));
        assert_eq!(
            reusable_windows_clear_cached_size(&entry, true, 901),
            Some((4_096, 901))
        );
        assert_eq!(
            reusable_windows_clear_cached_size(&entry, false, 900),
            Some((4_096, 900))
        );
        assert_eq!(reusable_windows_clear_cached_size(&entry, false, 901), None);
    }

    #[test]
    fn scans_nested_files_and_keeps_a_complete_root_candidate() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "antidefender-windows-clear-{}-{nonce}",
            std::process::id()
        ));
        let nested = root.join("large-app").join("nested");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join("payload.bin"), vec![7u8; 4096]).unwrap();
        let sources = [WindowsClearScanSource {
            enabled: true,
            label: "fixture".to_owned(),
            path: root.to_string_lossy().into_owned(),
            target_subdir: "fixture".to_owned(),
        }];

        let scan = scan_windows_clear_folders(&WindowsClearFolderScanner, &sources).unwrap();
        assert_eq!(scan.scanned_directory_count, 1);
        assert_eq!(scan.candidates.len(), 1);
        assert_eq!(scan.candidates[0].byte_count, 4096);
        assert!(scan.scan_errors.is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn direct_measurement_respects_disabled_sources() {
        let batch = WindowsClearFolderScanner
            .measure(&[WindowsClearScanSource {
                enabled: false,
                label: "disabled".to_owned(),
                path: std::env::temp_dir().to_string_lossy().into_owned(),
                target_subdir: "disabled".to_owned(),
            }])
            .unwrap();
        assert!(batch.measurements.is_empty());
        assert!(batch.scan_errors.is_empty());
    }

    #[test]
    fn incremental_merge_overwrites_source_files_and_preserves_target_extras() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "antidefender-windows-clear-merge-{}-{nonce}",
            std::process::id()
        ));
        let source = root.join("source");
        let target = root.join("target");
        std::fs::create_dir_all(source.join("nested")).unwrap();
        std::fs::create_dir_all(target.join("nested")).unwrap();
        std::fs::write(source.join("nested/shared.bin"), b"source-content").unwrap();
        std::fs::write(target.join("nested/shared.bin"), b"old-content").unwrap();
        std::fs::write(target.join("preserved.bin"), b"destination-extra").unwrap();

        let pause = app_core::pause_token::PauseToken::default();
        let result = merge_windows_clear_tree(&source, &target, &pause, 2, &|_| {}).unwrap();

        assert!(result.is_empty());
        assert_eq!(
            std::fs::read(target.join("nested/shared.bin")).unwrap(),
            b"source-content".to_vec()
        );
        assert_eq!(
            std::fs::read(target.join("preserved.bin")).unwrap(),
            b"destination-extra".to_vec()
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn existing_target_merge_requires_a_separate_explicit_confirmation() {
        assert!(authorize_windows_clear_existing_target_merge(true, false).is_err());
        assert!(authorize_windows_clear_existing_target_merge(true, true).is_ok());
        assert!(authorize_windows_clear_existing_target_merge(false, false).is_ok());
    }

    #[test]
    fn incremental_merge_rejects_file_directory_conflicts_without_removing_target_data() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "antidefender-windows-clear-merge-conflict-{}-{nonce}",
            std::process::id()
        ));
        let source = root.join("source");
        let target = root.join("target");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::create_dir_all(target.join("conflict")).unwrap();
        std::fs::write(source.join("conflict"), b"source-file").unwrap();
        std::fs::write(target.join("conflict/keep.bin"), b"target-data").unwrap();

        let pause = app_core::pause_token::PauseToken::default();
        assert!(merge_windows_clear_tree(&source, &target, &pause, 2, &|_| {}).is_err());
        assert_eq!(
            std::fs::read(target.join("conflict/keep.bin")).unwrap(),
            b"target-data".to_vec()
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn junction_can_be_created_removed_and_does_not_remove_its_target() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "antidefender-windows-clear-junction-{}-{nonce}",
            std::process::id()
        ));
        let target = root.join("target");
        let link = root.join("source");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("fixture.bin"), b"junction-target").unwrap();

        create_junction(&link, &target).unwrap();
        assert!(std::fs::symlink_metadata(&link)
            .map(|metadata| super::is_reparse_point(&metadata))
            .unwrap());
        assert_eq!(
            std::fs::read(link.join("fixture.bin")).unwrap(),
            b"junction-target"
        );
        assert_eq!(
            std::fs::canonicalize(&link).unwrap(),
            std::fs::canonicalize(&target).unwrap()
        );

        remove_junction(&link).unwrap();
        assert!(target.join("fixture.bin").is_file());
        std::fs::remove_dir_all(root).unwrap();
    }
}
