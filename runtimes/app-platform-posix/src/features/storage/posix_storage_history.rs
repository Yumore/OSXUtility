use app_core::cancellation::CancellationToken;
use app_core::kudu_config::KuduSettingsProvider;
#[path = "posix_storage_scan_directory.rs"]
mod scan_directory;
#[path = "posix_storage_scan_outcome.rs"]
mod scan_outcome;
#[path = "posix_storage_index.rs"]
mod storage_index;
use app_core::kudu_storage_history::{
    compare_storage_snapshots, is_valid_storage_id, parse_storage_timestamp,
    project_storage_capacity, KuduStorageHistoryProvider, StorageCaptureProgress,
    StorageCaptureResult, StorageComparisonPage, StorageHistoryList, StorageRow, StorageScope,
    StorageSnapshot, StorageSnapshotStatus, StorageSnapshotSummary, STORAGE_HISTORY_MAX_ROWS,
    STORAGE_HISTORY_MAX_SCOPES, STORAGE_HISTORY_MAX_SNAPSHOTS, STORAGE_HISTORY_RETENTION_DAYS,
};
use scan_directory::ScanDirectory;
use scan_outcome::ScanOutcome;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::ffi::{CStr, CString, OsString};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use storage_index::StorageIndex;

const MAX_INDEX_BYTES: u64 = 2 * 1024 * 1024;
const MAX_SNAPSHOT_BYTES: u64 = 5 * 1024 * 1024;
const MAX_TOTAL_SNAPSHOT_BYTES: u64 = 250 * 1024 * 1024;
const MAX_ENTRIES: usize = 250_000;
const MAX_DIRECTORIES: usize = 30_000;
const MAX_SCAN_DEPTH: usize = 128;
const MAX_SCAN_DURATION: Duration = Duration::from_secs(300);
const REPORT_INTERVAL: Duration = Duration::from_millis(500);
const STORE_LOCK_TIMEOUT: Duration = Duration::from_secs(5);
const STORE_LOCK_RETRY: Duration = Duration::from_millis(10);
const MAX_NAME_BYTES: usize = 32_768;

#[derive(Default)]
pub struct PosixKuduStorageHistory {
    active_capture: Mutex<Option<CancellationToken>>,
}

type StoreLock = (MutexGuard<'static, ()>, File);

impl KuduStorageHistoryProvider for PosixKuduStorageHistory {
    fn daily_capture_supported(&self) -> bool {
        false
    }

    fn list(&self, scope_id: &str, offset: usize) -> Result<StorageHistoryList, String> {
        if offset > 900 {
            return Err("存储历史页码超出范围。".to_owned());
        }
        let _lock = lock_store()?;
        let mut index = read_index()?;
        apply_retention(&mut index)?;
        let snapshots = index
            .snapshots
            .iter()
            .filter(|snapshot| snapshot.scope_id == scope_id.trim())
            .cloned()
            .collect::<Vec<_>>();
        let total = snapshots.len();
        let page = snapshots.into_iter().skip(offset).take(50).collect();
        let projection = project_storage_capacity(
            &index
                .snapshots
                .iter()
                .filter(|snapshot| snapshot.scope_id == scope_id.trim())
                .cloned()
                .collect::<Vec<_>>(),
        );
        Ok(StorageHistoryList {
            scopes: index.scopes,
            snapshots: page,
            total,
            projection,
        })
    }

    fn add_scope(&self, path: &str) -> Result<Option<StorageScope>, String> {
        let requested = PathBuf::from(path);
        validate_storage_root(&requested)?;
        let canonical =
            fs::canonicalize(&requested).map_err(|error| format!("解析扫描目录失败：{error}"))?;
        let volume = crate::posix_volume::volume_info(&canonical)?;
        let root = open_absolute_directory(&canonical)?;
        if crate::posix_volume::mount_id_for_fd(root.as_raw_fd())? != volume.mount_id {
            return Err("所选目录的挂载身份在检查期间发生变化。".to_owned());
        }
        let relative_root = relative_path(&volume.root, &canonical)?;
        let _lock = lock_store()?;
        let mut index = read_index()?;
        if let Some(existing) = index.scopes.iter_mut().find(|scope| {
            scope.volume_id == volume.volume_id && scope.relative_root == relative_root
        }) {
            existing.path = canonical.to_string_lossy().into_owned();
            existing.name = existing.path.clone();
            let result = existing.clone();
            write_index(&index)?;
            return Ok(Some(result));
        }
        if index.scopes.len() >= STORAGE_HISTORY_MAX_SCOPES {
            return Err("最多可以跟踪 10 个文件夹。".to_owned());
        }
        let normalized = canonical.to_string_lossy().into_owned();
        let scope = StorageScope {
            id: new_storage_id(),
            name: normalized.clone(),
            path: normalized,
            volume_id: volume.volume_id,
            relative_root,
            daily: false,
            growth_alert_bytes: None,
            free_alert_percent: None,
            last_attempt_at: None,
            last_alert_at: None,
        };
        index.scopes.push(scope.clone());
        write_index(&index)?;
        Ok(Some(scope))
    }

    fn configure_scope(
        &self,
        id: &str,
        daily: bool,
        growth_alert_bytes: Option<u64>,
        free_alert_percent: Option<u8>,
    ) -> Result<(), String> {
        if daily {
            return Err("此 POSIX 平台尚不支持安全的空闲与电源状态检测，日采集不可用。".to_owned());
        }
        validate_alert_settings(growth_alert_bytes, free_alert_percent)?;
        let _lock = lock_store()?;
        let mut index = read_index()?;
        let scope = index
            .scopes
            .iter_mut()
            .find(|scope| scope.id == id)
            .ok_or_else(|| "找不到被跟踪的文件夹。".to_owned())?;
        scope.daily = false;
        scope.growth_alert_bytes = growth_alert_bytes;
        scope.free_alert_percent = free_alert_percent;
        write_index(&index)
    }

    fn capture(
        &self,
        id: &str,
        cancellation: &CancellationToken,
        progress: &dyn Fn(StorageCaptureProgress),
    ) -> Result<StorageCaptureResult, String> {
        {
            let mut active = self
                .active_capture
                .lock()
                .map_err(|_| "存储采集状态锁已损坏。".to_owned())?;
            if active.is_some() {
                return Err("已有存储快照正在采集。".to_owned());
            }
            *active = Some(cancellation.clone());
        }
        let started = Instant::now();
        let created_at = now_iso_utc();
        let outcome = self.capture_inner(id, cancellation, progress, &created_at, started);
        if let Ok(mut active) = self.active_capture.lock() {
            *active = None;
        }
        outcome.map(|snapshot| match self.alert_for_snapshot(&snapshot) {
            Ok(alert) => StorageCaptureResult {
                snapshot,
                alert,
                alert_error: None,
            },
            Err(error) => StorageCaptureResult {
                snapshot,
                alert: None,
                alert_error: Some(error),
            },
        })
    }

    fn cancel_capture(&self) {
        if let Ok(active) = self.active_capture.lock() {
            if let Some(cancellation) = active.as_ref() {
                cancellation.cancel();
            }
        }
    }

    fn run_daily_capture(&self) -> Result<Option<StorageCaptureResult>, String> {
        Ok(None)
    }

    fn delete(&self, id: &str, scope: bool) -> Result<(), String> {
        if !is_valid_storage_id(id) {
            return Err("存储历史 ID 无效。".to_owned());
        }
        if self
            .active_capture
            .lock()
            .map_err(|_| "存储采集状态锁已损坏。".to_owned())?
            .is_some()
        {
            return Err("请等待当前存储采集完成。".to_owned());
        }
        let _lock = lock_store()?;
        let mut index = read_index()?;
        let removed = index
            .snapshots
            .iter()
            .filter(|snapshot| {
                if scope {
                    snapshot.scope_id == id
                } else {
                    snapshot.id == id
                }
            })
            .map(|snapshot| snapshot.id.clone())
            .collect::<Vec<_>>();
        index
            .snapshots
            .retain(|snapshot| !removed.iter().any(|removed_id| removed_id == &snapshot.id));
        if scope {
            index.scopes.retain(|item| item.id != id);
        }
        write_index(&index)?;
        for snapshot_id in removed {
            remove_store_file(&detail_file_name(&snapshot_id)?)?;
        }
        Ok(())
    }

    fn compare(
        &self,
        before_id: &str,
        after_id: &str,
        offset: usize,
    ) -> Result<StorageComparisonPage, String> {
        if offset > 10_000 {
            return Err("存储比较页码超出范围。".to_owned());
        }
        let _lock = lock_store()?;
        let index = read_index()?;
        let before = read_snapshot_from_index(before_id, &index)?;
        let after = read_snapshot_from_index(after_id, &index)?;
        let mut comparison = compare_storage_snapshots(&before, &after);
        let total = comparison.rows.len();
        comparison.rows = comparison.rows.into_iter().skip(offset).take(50).collect();
        Ok(StorageComparisonPage { comparison, total })
    }

    fn export(&self, snapshot_id: &str, destination: &str) -> Result<bool, String> {
        let _lock = lock_store()?;
        let index = read_index()?;
        let snapshot = read_snapshot_from_index(snapshot_id, &index)?;
        let scope = index
            .scopes
            .iter()
            .find(|scope| scope.id == snapshot.scope_id)
            .ok_or_else(|| "跟踪文件夹已移除。".to_owned())?;
        let bytes =
            serde_json::to_vec_pretty(&serde_json::json!({"scope": scope, "snapshot": snapshot}))
                .map_err(|error| format!("序列化存储快照失败：{error}"))?;
        let path = PathBuf::from(destination);
        if !path.is_absolute() || path.as_os_str().is_empty() {
            return Err("请选择有效的导出文件路径。".to_owned());
        }
        let file_name = path
            .file_name()
            .ok_or_else(|| "请选择有效的导出文件路径。".to_owned())?;
        let parent = path
            .parent()
            .ok_or_else(|| "请选择有效的导出文件路径。".to_owned())?;
        let canonical_parent =
            fs::canonicalize(parent).map_err(|error| format!("解析导出目录失败：{error}"))?;
        let parent = open_absolute_directory(&canonical_parent)
            .map_err(|error| format!("打开导出目录失败：{error}"))?;
        let file_name = CString::new(file_name.as_bytes())
            .map_err(|_| "导出文件名包含无效字符。".to_owned())?;
        write_export_file_atomic(&parent, &file_name, &bytes)?;
        Ok(true)
    }

    fn open(&self, snapshot_id: &str, relative: &str) -> Result<(), String> {
        let (snapshot, scope) = {
            let _lock = lock_store()?;
            let index = read_index()?;
            let snapshot = read_snapshot_from_index(snapshot_id, &index)?;
            let scope = index
                .scopes
                .iter()
                .find(|scope| scope.id == snapshot.scope_id)
                .cloned()
                .ok_or_else(|| "跟踪文件夹已移除。".to_owned())?;
            (snapshot, scope)
        };
        if relative.is_empty()
            || Path::new(relative).is_absolute()
            || relative
                .split('/')
                .any(|component| component.is_empty() || component == "." || component == "..")
            || !snapshot.rows.iter().any(|row| row.path == relative)
        {
            return Err("存储快照中的目录路径无效。".to_owned());
        }
        let root = PathBuf::from(&scope.path);
        validate_storage_root(&root)?;
        let root_volume = crate::posix_volume::volume_info(&root)?;
        if root_volume.volume_id != scope.volume_id
            || relative_path(&root_volume.root, &root)? != scope.relative_root
        {
            return Err("所选卷或文件夹身份已变化。".to_owned());
        }
        let target = root.join(relative);
        let target_file = open_absolute_directory(&target)?;
        if crate::posix_volume::mount_id_for_fd(target_file.as_raw_fd())? != root_volume.mount_id {
            return Err("存储快照目录已移动到其它挂载点。".to_owned());
        }
        let launcher = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        Command::new(launcher)
            .arg(&target)
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("打开存储快照目录失败：{error}"))
    }
}

impl PosixKuduStorageHistory {
    fn capture_inner(
        &self,
        id: &str,
        cancellation: &CancellationToken,
        progress: &dyn Fn(StorageCaptureProgress),
        created_at: &str,
        started: Instant,
    ) -> Result<StorageSnapshot, String> {
        if !is_valid_storage_id(id) {
            return Err("存储历史文件夹 ID 无效。".to_owned());
        }
        let scope = {
            let _lock = lock_store()?;
            read_index()?
                .scopes
                .into_iter()
                .find(|scope| scope.id == id)
                .ok_or_else(|| "找不到被跟踪的文件夹。".to_owned())?
        };
        let mut snapshot = StorageSnapshot {
            version: 1,
            id: new_storage_id(),
            scope_id: scope.id.clone(),
            scope_key: String::new(),
            created_at: created_at.to_owned(),
            duration_ms: 0,
            status: StorageSnapshotStatus::Unavailable,
            reason: Some("采集未完成，可能已被中断。".to_owned()),
            volume_id: scope.volume_id.clone(),
            total_bytes: 0,
            files: 0,
            skipped: 0,
            errors: 0,
            volume_size: None,
            volume_free: None,
            rows: Vec::new(),
        };
        update_attempt(&scope.id, created_at)?;
        save_snapshot(&snapshot)?;
        let scan_result = (|| -> Result<ScanOutcome, String> {
            let root = PathBuf::from(&scope.path);
            validate_storage_root(&root)?;
            let canonical =
                fs::canonicalize(&root).map_err(|error| format!("解析跟踪目录失败：{error}"))?;
            let volume = crate::posix_volume::volume_info(&canonical)?;
            let relative = relative_path(&volume.root, &canonical)?;
            if volume.volume_id != scope.volume_id || relative != scope.relative_root {
                return Err("所选卷或文件夹身份已变化。".to_owned());
            }
            let mut exclusions = load_kudu_exclusions()?;
            let private_root = crate::kudu_config::kudu_user_data_directory()?;
            exclusions.push(private_root.to_string_lossy().into_owned());
            if is_excluded_path(&canonical, &exclusions) {
                return Ok(ScanOutcome {
                    rows: Vec::new(),
                    total_bytes: 0,
                    files: 0,
                    skipped: 1,
                    errors: 0,
                    status: StorageSnapshotStatus::Unavailable,
                    reason: Some("excluded".to_owned()),
                });
            }
            snapshot.scope_key = scope_key(&scope.volume_id, &relative, &exclusions)?;
            snapshot.volume_size = Some(volume.size);
            snapshot.volume_free = Some(volume.free);
            let outcome = scan_storage_scope(
                &canonical,
                &volume.mount_id,
                &exclusions,
                cancellation,
                progress,
                started,
            )?;
            let final_volume = crate::posix_volume::volume_info(&canonical)?;
            if final_volume.volume_id != volume.volume_id
                || final_volume.mount_id != volume.mount_id
            {
                return Ok(ScanOutcome {
                    status: StorageSnapshotStatus::Partial,
                    reason: Some("changed".to_owned()),
                    ..outcome
                });
            }
            snapshot.volume_size = Some(final_volume.size);
            snapshot.volume_free = Some(final_volume.free);
            Ok(outcome)
        })();
        match scan_result {
            Ok(outcome) => {
                snapshot.status = outcome.status;
                snapshot.reason = outcome.reason;
                snapshot.rows = outcome.rows;
                snapshot.total_bytes = outcome.total_bytes;
                snapshot.files = outcome.files;
                snapshot.skipped = outcome.skipped;
                snapshot.errors = outcome.errors;
            }
            Err(error) => {
                snapshot.status = if cancellation.is_cancelled() {
                    StorageSnapshotStatus::Cancelled
                } else {
                    StorageSnapshotStatus::Unavailable
                };
                snapshot.reason = Some(if cancellation.is_cancelled() {
                    "cancelled".to_owned()
                } else {
                    error.chars().take(300).collect()
                });
            }
        }
        snapshot.duration_ms = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
        save_snapshot(&snapshot)?;
        Ok(snapshot)
    }

    fn alert_for_snapshot(&self, snapshot: &StorageSnapshot) -> Result<Option<String>, String> {
        if snapshot.status != StorageSnapshotStatus::Complete || !show_notification_on_complete()? {
            return Ok(None);
        }
        let _lock = lock_store()?;
        let mut index = read_index()?;
        let position = index
            .scopes
            .iter()
            .position(|scope| scope.id == snapshot.scope_id)
            .ok_or_else(|| "跟踪文件夹已移除。".to_owned())?;
        let now = parse_storage_timestamp(&now_iso_utc()).unwrap_or(i64::MAX);
        let message =
            storage_alert_message(&index.scopes[position], &index.snapshots, snapshot, now)
                .map(str::to_owned);
        if message.is_some() {
            index.scopes[position].last_alert_at = Some(now_iso_utc());
            write_index(&index)?;
        }
        Ok(message)
    }
}

fn lock_store() -> Result<StoreLock, String> {
    static PROCESS_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    let process = PROCESS_LOCK.get_or_init(|| Mutex::new(()));
    let process_guard = process
        .lock()
        .map_err(|_| "存储历史进程内锁已损坏。".to_owned())?;
    let directory = open_store_directory(true)?;
    let name = CString::new("history.lock").expect("fixed lock name contains no NUL");
    let fd = unsafe {
        libc::openat(
            directory.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDWR | libc::O_CREAT | libc::O_CLOEXEC | libc::O_NOFOLLOW,
            0o600,
        )
    };
    if fd < 0 {
        return Err(format!(
            "打开存储历史锁失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    let file = unsafe { File::from_raw_fd(fd) };
    make_private_file(&file, "存储历史锁")?;
    let started = Instant::now();
    loop {
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            return Ok((process_guard, file));
        }
        let error = std::io::Error::last_os_error();
        if error.kind() == std::io::ErrorKind::Interrupted {
            continue;
        }
        if error.kind() != std::io::ErrorKind::WouldBlock {
            return Err(format!("获取存储历史锁失败：{error}"));
        }
        if started.elapsed() >= STORE_LOCK_TIMEOUT {
            return Err("存储历史正由另一进程更新，请稍后重试。".to_owned());
        }
        std::thread::sleep(STORE_LOCK_RETRY);
    }
}

fn open_store_directory(create: bool) -> Result<File, String> {
    let data_directory = crate::kudu_config::kudu_user_data_directory()?;
    let data = open_absolute_directory_with_create(&data_directory, create)
        .map_err(|error| format!("打开 Kudu 用户数据目录失败：{error}"))?;
    validate_store_parent(&data)?;

    let name = CString::new("storage-history").expect("fixed directory name contains no NUL");
    let mut fd = unsafe {
        libc::openat(
            data.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW,
        )
    };
    if fd < 0 && create && std::io::Error::last_os_error().kind() == std::io::ErrorKind::NotFound {
        if unsafe { libc::mkdirat(data.as_raw_fd(), name.as_ptr(), 0o700) } != 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(format!("创建存储历史目录失败：{error}"));
            }
        }
        fd = unsafe {
            libc::openat(
                data.as_raw_fd(),
                name.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW,
            )
        };
    }
    if fd < 0 {
        let error = std::io::Error::last_os_error();
        if !create && error.kind() == std::io::ErrorKind::NotFound {
            return Err("存储历史目录尚未创建。".to_owned());
        }
        return Err(format!("打开存储历史目录失败：{error}"));
    }
    let directory = unsafe { File::from_raw_fd(fd) };
    let metadata = directory
        .metadata()
        .map_err(|error| format!("检查存储历史目录失败：{error}"))?;
    // SAFETY: geteuid has no pointer arguments or preconditions.
    let uid = unsafe { libc::geteuid() };
    if !metadata.is_dir() || metadata.uid() != uid {
        return Err("存储历史目录不是当前用户拥有的目录。".to_owned());
    }
    if metadata.mode() & 0o077 != 0 {
        directory
            .set_permissions(fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("限制存储历史目录权限失败：{error}"))?;
    }
    let verified = directory
        .metadata()
        .map_err(|error| format!("复核存储历史目录权限失败：{error}"))?;
    if verified.uid() != uid || verified.mode() & 0o077 != 0 {
        return Err("存储历史目录权限不安全。".to_owned());
    }
    Ok(directory)
}

fn open_absolute_directory(path: &Path) -> Result<File, String> {
    open_absolute_directory_internal(path, false, false)
}

fn open_absolute_directory_with_create(path: &Path, create: bool) -> Result<File, String> {
    open_absolute_directory_internal(path, create, true)
}

fn open_absolute_directory_internal(
    path: &Path,
    create: bool,
    require_user_owner: bool,
) -> Result<File, String> {
    if !path.is_absolute() {
        return Err("目录路径必须是绝对路径。".to_owned());
    }
    let root_name = CString::new("/").expect("root path contains no NUL");
    let root_fd = unsafe {
        libc::openat(
            libc::AT_FDCWD,
            root_name.as_ptr(),
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW,
        )
    };
    if root_fd < 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let mut current = unsafe { File::from_raw_fd(root_fd) };
    let mut normal_components = 0usize;
    for component in path.components() {
        let name = match component {
            Component::RootDir | Component::CurDir => continue,
            Component::Normal(name) => name,
            Component::ParentDir | Component::Prefix(_) => {
                return Err("目录路径包含不安全的路径组件。".to_owned());
            }
        };
        let c_name =
            CString::new(name.as_bytes()).map_err(|_| "目录路径包含 NUL 字符。".to_owned())?;
        let mut child_fd = unsafe {
            libc::openat(
                current.as_raw_fd(),
                c_name.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW,
            )
        };
        if child_fd < 0
            && create
            && std::io::Error::last_os_error().kind() == std::io::ErrorKind::NotFound
        {
            if unsafe { libc::mkdirat(current.as_raw_fd(), c_name.as_ptr(), 0o700) } != 0 {
                let error = std::io::Error::last_os_error();
                if error.kind() != std::io::ErrorKind::AlreadyExists {
                    return Err(error.to_string());
                }
            }
            child_fd = unsafe {
                libc::openat(
                    current.as_raw_fd(),
                    c_name.as_ptr(),
                    libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW,
                )
            };
        }
        if child_fd < 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let child = unsafe { File::from_raw_fd(child_fd) };
        let metadata = child.metadata().map_err(|error| error.to_string())?;
        if !metadata.is_dir() || (require_user_owner && metadata.mode() & 0o022 != 0) {
            return Err("目录路径包含可被其它用户修改的组件。".to_owned());
        }
        normal_components += 1;
        current = child;
    }
    if normal_components > 0 && require_user_owner {
        let metadata = current.metadata().map_err(|error| error.to_string())?;
        // SAFETY: geteuid has no pointer arguments or preconditions.
        if metadata.uid() != unsafe { libc::geteuid() } {
            return Err("Kudu 用户数据目录不是当前用户拥有的目录。".to_owned());
        }
    }
    Ok(current)
}

fn validate_store_parent(directory: &File) -> Result<(), String> {
    let metadata = directory
        .metadata()
        .map_err(|error| format!("检查 Kudu 用户数据目录失败：{error}"))?;
    // SAFETY: geteuid has no pointer arguments or preconditions.
    let uid = unsafe { libc::geteuid() };
    if !metadata.is_dir() || metadata.uid() != uid || metadata.mode() & 0o022 != 0 {
        return Err("Kudu 用户数据目录所有者或权限不安全。".to_owned());
    }
    Ok(())
}

fn make_private_file(file: &File, label: &str) -> Result<(), String> {
    let metadata = file
        .metadata()
        .map_err(|error| format!("检查{label}失败：{error}"))?;
    // SAFETY: geteuid has no pointer arguments or preconditions.
    let uid = unsafe { libc::geteuid() };
    if !metadata.is_file() || metadata.uid() != uid || metadata.nlink() != 1 {
        return Err(format!("{label}不是当前用户拥有的普通文件。"));
    }
    if metadata.mode() & 0o077 != 0 {
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|error| format!("限制{label}权限失败：{error}"))?;
    }
    let verified = file
        .metadata()
        .map_err(|error| format!("复核{label}权限失败：{error}"))?;
    if verified.uid() != uid || verified.nlink() != 1 || verified.mode() & 0o077 != 0 {
        return Err(format!("{label}所有者或权限不安全。"));
    }
    Ok(())
}

fn read_store_file(name: &CStr, max_bytes: u64) -> Result<Option<Vec<u8>>, String> {
    let directory = open_store_directory(true)?;
    let fd = unsafe {
        libc::openat(
            directory.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
        )
    };
    if fd < 0 {
        let error = std::io::Error::last_os_error();
        if error.kind() == std::io::ErrorKind::NotFound {
            return Ok(None);
        }
        return Err(format!("打开存储历史文件失败：{error}"));
    }
    let mut file = unsafe { File::from_raw_fd(fd) };
    let metadata = file
        .metadata()
        .map_err(|error| format!("检查存储历史文件失败：{error}"))?;
    if metadata.len() > max_bytes {
        return Err("存储历史文件超过大小上限。".to_owned());
    }
    make_private_file(&file, "存储历史文件")?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    Read::by_ref(&mut file)
        .take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("读取存储历史文件失败：{error}"))?;
    if bytes.len() as u64 > max_bytes {
        return Err("存储历史文件超过大小上限。".to_owned());
    }
    Ok(Some(bytes))
}

fn write_store_file_atomic(name: &CStr, bytes: &[u8], max_bytes: u64) -> Result<(), String> {
    if bytes.len() as u64 > max_bytes {
        return Err("存储历史数据超过大小上限，未写入。".to_owned());
    }
    let directory = open_store_directory(true)?;
    let original = metadata_at(directory.as_raw_fd(), name)?;
    if let Some(metadata) = &original {
        validate_store_metadata(metadata, "存储历史目标")?;
    }
    let temp_name = CString::new(format!(
        ".storage.{}.{}.{}.tmp",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        TEMP_FILE_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ))
    .map_err(|error| error.to_string())?;
    let fd = unsafe {
        libc::openat(
            directory.as_raw_fd(),
            temp_name.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_CLOEXEC | libc::O_NOFOLLOW,
            0o600,
        )
    };
    if fd < 0 {
        return Err(format!(
            "创建存储历史临时文件失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    let mut temp = unsafe { File::from_raw_fd(fd) };
    let write_result = (|| {
        temp.write_all(bytes)
            .and_then(|_| temp.sync_all())
            .map_err(|error| format!("写入存储历史临时文件失败：{error}"))?;
        drop(temp);
        ensure_same_destination(directory.as_raw_fd(), name, original.as_ref())?;
        if unsafe {
            libc::renameat(
                directory.as_raw_fd(),
                temp_name.as_ptr(),
                directory.as_raw_fd(),
                name.as_ptr(),
            )
        } != 0
        {
            return Err(format!(
                "替换存储历史文件失败：{}",
                std::io::Error::last_os_error()
            ));
        }
        directory
            .sync_all()
            .map_err(|error| format!("同步存储历史目录失败：{error}"))
    })();
    if write_result.is_err() {
        unsafe { libc::unlinkat(directory.as_raw_fd(), temp_name.as_ptr(), 0) };
    }
    write_result
}

fn write_export_file_atomic(directory: &File, name: &CStr, bytes: &[u8]) -> Result<(), String> {
    let original = metadata_at(directory.as_raw_fd(), name)?;
    if let Some(metadata) = &original {
        // SAFETY: geteuid has no pointer arguments or preconditions.
        if !metadata.is_file()
            || metadata.uid() != unsafe { libc::geteuid() }
            || metadata.nlink() != 1
        {
            return Err("导出目标必须是当前用户拥有的普通文件。".to_owned());
        }
    }
    let temp_name = CString::new(format!(
        ".storage-export.{}.{}.{}.tmp",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        TEMP_FILE_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ))
    .map_err(|error| error.to_string())?;
    let fd = unsafe {
        libc::openat(
            directory.as_raw_fd(),
            temp_name.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_CLOEXEC | libc::O_NOFOLLOW,
            0o600,
        )
    };
    if fd < 0 {
        return Err(format!(
            "创建导出临时文件失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    let mut temp = unsafe { File::from_raw_fd(fd) };
    let result = (|| {
        temp.write_all(bytes)
            .and_then(|_| temp.sync_all())
            .map_err(|error| format!("写入导出临时文件失败：{error}"))?;
        drop(temp);
        ensure_same_destination(directory.as_raw_fd(), name, original.as_ref())?;
        if unsafe {
            libc::renameat(
                directory.as_raw_fd(),
                temp_name.as_ptr(),
                directory.as_raw_fd(),
                name.as_ptr(),
            )
        } != 0
        {
            return Err(format!(
                "替换导出文件失败：{}",
                std::io::Error::last_os_error()
            ));
        }
        directory
            .sync_all()
            .map_err(|error| format!("同步导出目录失败：{error}"))
    })();
    if result.is_err() {
        unsafe { libc::unlinkat(directory.as_raw_fd(), temp_name.as_ptr(), 0) };
    }
    result
}

fn metadata_at(directory_fd: RawFd, name: &CStr) -> Result<Option<fs::Metadata>, String> {
    let mut metadata = std::mem::MaybeUninit::<libc::stat>::uninit();
    if unsafe {
        libc::fstatat(
            directory_fd,
            name.as_ptr(),
            metadata.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    } == 0
    {
        let metadata = unsafe { metadata.assume_init() };
        let file_type = metadata.st_mode & libc::S_IFMT;
        if file_type == libc::S_IFLNK {
            return Err("存储历史路径不能是符号链接。".to_owned());
        }
        let fd = unsafe {
            libc::openat(
                directory_fd,
                name.as_ptr(),
                libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW | libc::O_NONBLOCK,
            )
        };
        if fd < 0 {
            return Err(format!(
                "复核存储历史路径失败：{}",
                std::io::Error::last_os_error()
            ));
        }
        let file = unsafe { File::from_raw_fd(fd) };
        let opened = file
            .metadata()
            .map_err(|error| format!("复核存储历史路径失败：{error}"))?;
        if opened.dev() != metadata.st_dev as u64 || opened.ino() != metadata.st_ino as u64 {
            return Err("存储历史路径在检查期间发生变化。".to_owned());
        }
        return Ok(Some(opened));
    }
    let error = std::io::Error::last_os_error();
    if error.kind() == std::io::ErrorKind::NotFound {
        Ok(None)
    } else {
        Err(format!("检查存储历史路径失败：{error}"))
    }
}

fn validate_store_metadata(metadata: &fs::Metadata, label: &str) -> Result<(), String> {
    // SAFETY: geteuid has no pointer arguments or preconditions.
    let uid = unsafe { libc::geteuid() };
    if !metadata.is_file() || metadata.uid() != uid || metadata.nlink() != 1 {
        return Err(format!("{label}不是当前用户拥有的普通文件。"));
    }
    Ok(())
}

fn ensure_same_destination(
    directory_fd: RawFd,
    name: &CStr,
    original: Option<&fs::Metadata>,
) -> Result<(), String> {
    let current = metadata_at(directory_fd, name)?;
    match (original, current.as_ref()) {
        (None, None) => Ok(()),
        (Some(original), Some(current))
            if current.dev() == original.dev()
                && current.ino() == original.ino()
                && current.uid() == original.uid()
                && current.nlink() == 1 =>
        {
            Ok(())
        }
        _ => Err("存储历史目标在写入期间发生变化。".to_owned()),
    }
}

fn remove_store_file(name: &CStr) -> Result<(), String> {
    let directory = open_store_directory(true)?;
    if let Some(metadata) = metadata_at(directory.as_raw_fd(), name)? {
        validate_store_metadata(&metadata, "存储历史文件")?;
        if unsafe { libc::unlinkat(directory.as_raw_fd(), name.as_ptr(), 0) } != 0 {
            return Err(format!(
                "删除存储历史文件失败：{}",
                std::io::Error::last_os_error()
            ));
        }
        directory
            .sync_all()
            .map_err(|error| format!("同步存储历史目录失败：{error}"))?;
    }
    Ok(())
}

fn scan_storage_scope(
    root: &Path,
    root_mount_id: &str,
    exclusions: &[String],
    cancellation: &CancellationToken,
    progress: &dyn Fn(StorageCaptureProgress),
    started: Instant,
) -> Result<ScanOutcome, String> {
    let root_file = open_absolute_directory(root)?;
    let root_metadata = root_file
        .metadata()
        .map_err(|error| format!("检查跟踪目录失败：{error}"))?;
    if crate::posix_volume::mount_id_for_fd(root_file.as_raw_fd())? != root_mount_id {
        return Err("跟踪目录的挂载身份已变化。".to_owned());
    }
    let root_identity = (root_metadata.dev(), root_metadata.ino());
    let mut rows = BTreeMap::from([(
        String::new(),
        StorageRow {
            path: String::new(),
            bytes: 0,
            files: 0,
        },
    )]);
    let mut queue = vec![ScanDirectory {
        file: root_file.try_clone().map_err(|error| error.to_string())?,
        parent: None,
        name_in_parent: None,
        relative: PathBuf::new(),
        depth: 0,
        device: root_metadata.dev(),
        inode: root_metadata.ino(),
    }];
    let mut visited = 0usize;
    let mut directories = 0usize;
    let mut skipped = 0u64;
    let mut errors = 0u64;
    let mut partial = false;
    let mut reason = None;
    let mut last_report = Instant::now();

    while let Some(directory) = queue.pop() {
        if cancellation.is_cancelled() {
            reason = Some("cancelled".to_owned());
            break;
        }
        if visited >= MAX_ENTRIES
            || directories >= MAX_DIRECTORIES
            || started.elapsed() >= MAX_SCAN_DURATION
        {
            partial = true;
            reason = Some("limit".to_owned());
            break;
        }
        directories += 1;
        let before = match directory.file.metadata() {
            Ok(metadata)
                if metadata.is_dir()
                    && metadata.dev() == directory.device
                    && metadata.ino() == directory.inode =>
            {
                metadata
            }
            Ok(_) => {
                skipped += 1;
                partial = true;
                reason = Some("changed".to_owned());
                continue;
            }
            Err(_) => {
                errors += 1;
                partial = true;
                continue;
            }
        };
        if crate::posix_volume::mount_id_for_fd(directory.file.as_raw_fd())? != root_mount_id {
            skipped += 1;
            partial = true;
            reason = Some("changed".to_owned());
            continue;
        }
        if let (Some(parent), Some(name)) = (&directory.parent, &directory.name_in_parent) {
            match metadata_at(parent.as_raw_fd(), name)? {
                Some(metadata)
                    if metadata.is_dir()
                        && metadata.dev() == directory.device
                        && metadata.ino() == directory.inode => {}
                _ => {
                    skipped += 1;
                    partial = true;
                    reason = Some("changed".to_owned());
                    continue;
                }
            }
        }

        let (names, truncated) = match list_directory_names(&directory.file, MAX_ENTRIES) {
            Ok(result) => result,
            Err(_) => {
                errors += 1;
                partial = true;
                continue;
            }
        };
        if truncated {
            partial = true;
            reason = Some("limit".to_owned());
        }
        let mut local_bytes = 0u64;
        let mut local_files = 0u64;
        let mut child_directories = Vec::new();
        for name in names {
            if cancellation.is_cancelled() {
                reason = Some("cancelled".to_owned());
                break;
            }
            visited += 1;
            if visited > MAX_ENTRIES || started.elapsed() >= MAX_SCAN_DURATION {
                partial = true;
                reason = Some("limit".to_owned());
                break;
            }
            let Some(name_text) = name.to_str() else {
                skipped += 1;
                partial = true;
                reason = Some("invalid_name".to_owned());
                continue;
            };
            if name_text.is_empty() || name_text == "." || name_text == ".." {
                skipped += 1;
                continue;
            }
            let name_c = match CString::new(name.as_bytes()) {
                Ok(name) => name,
                Err(_) => {
                    skipped += 1;
                    continue;
                }
            };
            let relative = directory.relative.join(name_text);
            if relative.as_os_str().as_bytes().len() > MAX_NAME_BYTES {
                skipped += 1;
                partial = true;
                reason = Some("limit".to_owned());
                continue;
            }
            let absolute = root.join(&relative);
            if is_excluded_path(&absolute, exclusions) {
                skipped += 1;
                continue;
            }
            let stat = match stat_at(directory.file.as_raw_fd(), &name_c) {
                Ok(stat) => stat,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    skipped += 1;
                    partial = true;
                    reason = Some("changed".to_owned());
                    continue;
                }
                Err(_) => {
                    errors += 1;
                    partial = true;
                    continue;
                }
            };
            let file_type = stat.st_mode & libc::S_IFMT;
            if file_type == libc::S_IFLNK {
                skipped += 1;
                continue;
            }
            if file_type == libc::S_IFDIR {
                if directory.depth >= MAX_SCAN_DEPTH
                    || queue.len() + child_directories.len() + directories >= MAX_DIRECTORIES
                {
                    partial = true;
                    reason = Some("limit".to_owned());
                    continue;
                }
                let child_fd = unsafe {
                    libc::openat(
                        directory.file.as_raw_fd(),
                        name_c.as_ptr(),
                        libc::O_RDONLY
                            | libc::O_DIRECTORY
                            | libc::O_CLOEXEC
                            | libc::O_NOFOLLOW
                            | libc::O_NONBLOCK,
                    )
                };
                if child_fd < 0 {
                    let error = std::io::Error::last_os_error();
                    if error.kind() == std::io::ErrorKind::NotFound
                        || error.kind() == std::io::ErrorKind::PermissionDenied
                    {
                        skipped += 1;
                    } else {
                        errors += 1;
                        partial = true;
                    }
                    continue;
                }
                let child = unsafe { File::from_raw_fd(child_fd) };
                let child_metadata = child.metadata().map_err(|error| error.to_string())?;
                if !child_metadata.is_dir()
                    || child_metadata.dev() != stat.st_dev as u64
                    || child_metadata.ino() != stat.st_ino as u64
                {
                    skipped += 1;
                    partial = true;
                    reason = Some("changed".to_owned());
                    continue;
                }
                match crate::posix_volume::mount_id_for_fd(child.as_raw_fd()) {
                    Ok(mount_id) if mount_id == root_mount_id => {}
                    Ok(_) => {
                        skipped += 1;
                        continue;
                    }
                    Err(_) => {
                        errors += 1;
                        partial = true;
                        continue;
                    }
                }
                child_directories.push(ScanDirectory {
                    file: child,
                    parent: Some(
                        directory
                            .file
                            .try_clone()
                            .map_err(|error| error.to_string())?,
                    ),
                    name_in_parent: Some(name_c),
                    relative,
                    depth: directory.depth + 1,
                    device: child_metadata.dev(),
                    inode: child_metadata.ino(),
                });
            } else if file_type == libc::S_IFREG {
                match crate::posix_volume::mount_id_at(directory.file.as_raw_fd(), &name_c) {
                    Ok(mount_id) if mount_id == root_mount_id => {}
                    Ok(_) => {
                        skipped += 1;
                        continue;
                    }
                    Err(_) => {
                        errors += 1;
                        partial = true;
                        continue;
                    }
                }
                let current = match stat_at(directory.file.as_raw_fd(), &name_c) {
                    Ok(current)
                        if current.st_dev == stat.st_dev && current.st_ino == stat.st_ino =>
                    {
                        current
                    }
                    _ => {
                        skipped += 1;
                        partial = true;
                        reason = Some("changed".to_owned());
                        continue;
                    }
                };
                let bytes = u64::try_from(current.st_size).unwrap_or_default();
                local_bytes = local_bytes.saturating_add(bytes);
                local_files = local_files.saturating_add(1);
            } else {
                skipped += 1;
            }
            if visited % 100 == 0 {
                std::thread::yield_now();
            }
        }
        if cancellation.is_cancelled() {
            break;
        }

        let after = directory.file.metadata();
        let path_still_matches = match (&directory.parent, &directory.name_in_parent) {
            (Some(parent), Some(name)) => matches!(
                metadata_at(parent.as_raw_fd(), name),
                Ok(Some(metadata))
                    if metadata.is_dir()
                        && metadata.dev() == before.dev()
                        && metadata.ino() == before.ino()
            ),
            _ => true,
        };
        if !matches!(after, Ok(metadata) if metadata.dev() == before.dev() && metadata.ino() == before.ino())
            || !path_still_matches
        {
            skipped += 1;
            partial = true;
            reason = Some("changed".to_owned());
            continue;
        }

        let mut ancestors = directory.relative.clone();
        let mut keys = vec![String::new()];
        let mut parts = directory
            .relative
            .components()
            .filter_map(|component| match component {
                Component::Normal(value) => value.to_str().map(str::to_owned),
                _ => None,
            })
            .collect::<Vec<_>>();
        if parts.len() > 3 {
            parts.truncate(3);
        }
        for depth in 1..=parts.len() {
            keys.push(parts[..depth].join("/"));
        }
        let _ = &mut ancestors;
        for key in keys {
            if let Some(row) = rows.get_mut(&key) {
                row.bytes = row.bytes.saturating_add(local_bytes);
                row.files = row.files.saturating_add(local_files);
            }
        }
        for child in child_directories {
            if child.depth <= 3 {
                let path = child.relative.to_string_lossy().replace('\\', "/");
                if rows.len() >= STORAGE_HISTORY_MAX_ROWS && !rows.contains_key(&path) {
                    partial = true;
                    reason = Some("limit".to_owned());
                    continue;
                }
                rows.entry(path.clone()).or_insert(StorageRow {
                    path,
                    bytes: 0,
                    files: 0,
                });
            }
            queue.push(child);
        }
        if last_report.elapsed() >= REPORT_INTERVAL {
            last_report = Instant::now();
            let root_row = rows.get("").cloned().unwrap_or(StorageRow {
                path: String::new(),
                bytes: 0,
                files: 0,
            });
            progress(StorageCaptureProgress {
                current_path: root
                    .join(&directory.relative)
                    .to_string_lossy()
                    .into_owned(),
                entries_scanned: visited,
                directories_scanned: directories,
                files_counted: root_row.files,
                bytes_counted: root_row.bytes,
                skipped,
                errors,
            });
        }
    }

    if let Ok(current_root) = open_absolute_directory(root) {
        let current_metadata = current_root.metadata();
        if !matches!(current_metadata, Ok(metadata) if (metadata.dev(), metadata.ino()) == root_identity)
            || crate::posix_volume::mount_id_for_fd(current_root.as_raw_fd()).as_deref()
                != Ok(root_mount_id)
        {
            partial = true;
            reason = Some("changed".to_owned());
        }
    } else {
        partial = true;
        reason = Some("changed".to_owned());
    }
    let status = if cancellation.is_cancelled() {
        reason = Some("cancelled".to_owned());
        StorageSnapshotStatus::Cancelled
    } else if partial {
        StorageSnapshotStatus::Partial
    } else {
        StorageSnapshotStatus::Complete
    };
    if reason.is_none() && errors > 0 {
        reason = Some("inaccessible".to_owned());
    }
    let root_row = rows.get("").cloned().unwrap_or(StorageRow {
        path: String::new(),
        bytes: 0,
        files: 0,
    });
    Ok(ScanOutcome {
        rows: rows.into_values().collect(),
        total_bytes: root_row.bytes,
        files: root_row.files,
        skipped,
        errors,
        status,
        reason,
    })
}

fn list_directory_names(directory: &File, cap: usize) -> std::io::Result<(Vec<OsString>, bool)> {
    let duplicate = unsafe { libc::dup(directory.as_raw_fd()) };
    if duplicate < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let stream = unsafe { libc::fdopendir(duplicate) };
    if stream.is_null() {
        unsafe { libc::close(duplicate) };
        return Err(std::io::Error::last_os_error());
    }
    let mut names = Vec::new();
    let mut truncated = false;
    loop {
        let entry = unsafe { libc::readdir(stream) };
        if entry.is_null() {
            break;
        }
        let bytes = unsafe { CStr::from_ptr((*entry).d_name.as_ptr()) }.to_bytes();
        if bytes == b"." || bytes == b".." {
            continue;
        }
        if bytes.len() > MAX_NAME_BYTES {
            continue;
        }
        if names.len() >= cap {
            truncated = true;
            break;
        }
        names.push(OsString::from_vec(bytes.to_vec()));
    }
    unsafe { libc::closedir(stream) };
    Ok((names, truncated))
}

fn stat_at(directory_fd: RawFd, name: &CStr) -> std::io::Result<libc::stat> {
    let mut metadata = std::mem::MaybeUninit::<libc::stat>::uninit();
    if unsafe {
        libc::fstatat(
            directory_fd,
            name.as_ptr(),
            metadata.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    } != 0
    {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(unsafe { metadata.assume_init() })
    }
}

fn validate_storage_root(path: &Path) -> Result<(), String> {
    if !path.is_absolute() || path.as_os_str().as_bytes().contains(&0) {
        return Err("请选择本地文件夹。".to_owned());
    }
    let canonical = fs::canonicalize(path).map_err(|error| format!("解析跟踪目录失败：{error}"))?;
    if canonical != path {
        return Err("跟踪目录必须是规范路径，且不能经过符号链接。".to_owned());
    }
    let directory =
        open_absolute_directory(path).map_err(|error| format!("打开跟踪目录失败：{error}"))?;
    if !directory
        .metadata()
        .map_err(|error| format!("检查跟踪目录失败：{error}"))?
        .is_dir()
    {
        return Err("请选择文件夹。".to_owned());
    }
    Ok(())
}

fn relative_path(root: &Path, path: &Path) -> Result<String, String> {
    let relative = path
        .strip_prefix(root)
        .map_err(|_| "跟踪目录不属于所识别的卷。".to_owned())?;
    if relative
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err("跟踪目录包含不安全的相对路径。".to_owned());
    }
    relative
        .to_str()
        .map(|relative| relative.replace(std::path::MAIN_SEPARATOR, "/"))
        .ok_or_else(|| "跟踪目录名称包含不支持的字符。".to_owned())
}

fn load_kudu_exclusions() -> Result<Vec<String>, String> {
    let config = crate::kudu_config::PosixKuduSettingsStore.read_config()?;
    let Some(config) = config else {
        return Ok(Vec::new());
    };
    let Some(settings) = config.get("settings") else {
        return Ok(Vec::new());
    };
    let settings = settings
        .as_object()
        .ok_or_else(|| "Kudu 设置 JSON 的 settings 字段必须是对象。".to_owned())?;
    let Some(exclusions) = settings.get("exclusions") else {
        return Ok(Vec::new());
    };
    let entries = exclusions
        .as_array()
        .ok_or_else(|| "Kudu 设置 exclusions 必须是字符串数组。".to_owned())?;
    if entries.len() > 1024 {
        return Err("Kudu 设置 exclusions 超过 1024 条上限。".to_owned());
    }
    let mut result = Vec::with_capacity(entries.len().saturating_mul(2));
    for item in entries {
        let value = item
            .as_str()
            .ok_or_else(|| "Kudu 设置 exclusions 包含非字符串项目。".to_owned())?;
        if value.trim().is_empty() || value.len() > 32_768 {
            return Err("Kudu 设置 exclusions 包含空路径或过长路径。".to_owned());
        }
        result.push(value.to_owned());
        if value.starts_with("*.") {
            continue;
        }
        let path = PathBuf::from(value);
        if path.is_absolute() {
            if let Ok(canonical) = fs::canonicalize(&path) {
                result.push(canonical.to_string_lossy().into_owned());
            }
        }
    }
    Ok(result)
}

fn show_notification_on_complete() -> Result<bool, String> {
    let config = crate::kudu_config::PosixKuduSettingsStore.read_config()?;
    let Some(config) = config else {
        return Ok(true);
    };
    let Some(settings) = config.get("settings") else {
        return Ok(true);
    };
    let settings = settings
        .as_object()
        .ok_or_else(|| "Kudu 设置 JSON 的 settings 字段必须是对象。".to_owned())?;
    settings
        .get("showNotificationOnComplete")
        .map_or(Ok(true), |value| {
            value
                .as_bool()
                .ok_or_else(|| "Kudu 设置 showNotificationOnComplete 必须是布尔值。".to_owned())
        })
}

fn is_excluded_path(path: &Path, exclusions: &[String]) -> bool {
    exclusions.iter().any(|exclusion| {
        if let Some(suffix) = exclusion.strip_prefix("*.") {
            path.to_string_lossy().ends_with(&format!(".{suffix}"))
        } else {
            let excluded = Path::new(exclusion);
            excluded.is_absolute() && (path == excluded || path.starts_with(excluded))
        }
    })
}

fn scope_key(volume_id: &str, relative: &str, exclusions: &[String]) -> Result<String, String> {
    let mut sorted = exclusions.to_vec();
    sorted.sort();
    let bytes = serde_json::to_vec(&serde_json::json!([
        1,
        volume_id,
        relative,
        sorted,
        3,
        "logical-file-bytes-no-links-no-mounts"
    ]))
    .map_err(|error| format!("构建存储快照范围指纹失败：{error}"))?;
    Ok(sha256_hex(&bytes))
}

fn validate_alert_settings(
    growth_alert_bytes: Option<u64>,
    free_alert_percent: Option<u8>,
) -> Result<(), String> {
    if growth_alert_bytes.is_some_and(|value| value == 0 || value > 1_000_000_000_000_000)
        || free_alert_percent.is_some_and(|value| !(1..=100).contains(&value))
    {
        return Err("存储历史提醒阈值无效。".to_owned());
    }
    Ok(())
}

fn storage_alert_message(
    scope: &StorageScope,
    snapshots: &[StorageSnapshotSummary],
    snapshot: &StorageSnapshot,
    now: i64,
) -> Option<&'static str> {
    if snapshot.status != StorageSnapshotStatus::Complete
        || scope
            .last_alert_at
            .as_deref()
            .and_then(parse_storage_timestamp)
            .is_some_and(|last| now.saturating_sub(last) < 86_400_000)
    {
        return None;
    }
    let previous = snapshots
        .iter()
        .filter(|candidate| {
            candidate.id != snapshot.id
                && candidate.scope_id == snapshot.scope_id
                && candidate.status == StorageSnapshotStatus::Complete
                && candidate.scope_key == snapshot.scope_key
                && parse_storage_timestamp(&candidate.created_at)
                    .zip(parse_storage_timestamp(&snapshot.created_at))
                    .is_some_and(|(previous, current)| previous < current)
        })
        .max_by_key(|candidate| parse_storage_timestamp(&candidate.created_at).unwrap_or(i64::MIN));
    let growth = previous.map_or(0, |previous| {
        snapshot.total_bytes.saturating_sub(previous.total_bytes)
    });
    let low_space = scope.free_alert_percent.is_some_and(|threshold| {
        snapshot
            .volume_free
            .zip(snapshot.volume_size)
            .is_some_and(|(free, size)| {
                size > 0 && (free as f64 / size as f64) * 100.0 < threshold as f64
            })
    });
    let growth_alert = scope
        .growth_alert_bytes
        .is_some_and(|threshold| growth >= threshold);
    if low_space {
        Some("受跟踪卷的可用空间低于设定阈值。")
    } else if growth_alert {
        Some("受跟踪文件夹的增长量超过设定阈值。")
    } else {
        None
    }
}

fn new_storage_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
        .min(u64::MAX as u128) as u64;
    let counter = STORAGE_ID_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed) as u32;
    let raw_value =
        ((nanos as u128) << 64) | ((std::process::id() as u128) << 32) | counter as u128;
    let raw = format!("{raw_value:032x}");
    format!(
        "{}-{}-{}-{}-{}",
        &raw[0..8],
        &raw[8..12],
        &raw[12..16],
        &raw[16..20],
        &raw[20..32]
    )
}

fn now_iso_utc() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(i64::MAX as u128) as i64;
    let days = millis.div_euclid(86_400_000);
    let day_millis = millis.rem_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    let hours = day_millis / 3_600_000;
    let minutes = day_millis / 60_000 % 60;
    let seconds = day_millis / 1000 % 60;
    let milliseconds = day_millis % 1000;
    format!("{year:04}-{month:02}-{day:02}T{hours:02}:{minutes:02}:{seconds:02}.{milliseconds:03}Z")
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn read_index() -> Result<StorageIndex, String> {
    let name = CString::new("index.json").expect("fixed index name contains no NUL");
    let Some(bytes) = read_store_file(&name, MAX_INDEX_BYTES)? else {
        return Ok(StorageIndex::empty());
    };
    let parsed = serde_json::from_slice::<StorageIndex>(&bytes)
        .map_err(|error| format!("解析存储历史索引失败：{error}"))
        .and_then(|index| {
            validate_index(&index)?;
            Ok(index)
        });
    match parsed {
        Ok(index) => Ok(index),
        Err(_) => {
            quarantine_index()?;
            Ok(StorageIndex::empty())
        }
    }
}

fn quarantine_index() -> Result<(), String> {
    let directory = open_store_directory(true)?;
    let current = CString::new("index.json").expect("fixed index name contains no NUL");
    if metadata_at(directory.as_raw_fd(), &current)?.is_none() {
        return Ok(());
    }
    let quarantine = CString::new(format!(
        "index.json.corrupt-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ))
    .map_err(|error| error.to_string())?;
    if unsafe {
        libc::renameat(
            directory.as_raw_fd(),
            current.as_ptr(),
            directory.as_raw_fd(),
            quarantine.as_ptr(),
        )
    } != 0
    {
        return Err(format!(
            "隔离损坏的存储历史索引失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    directory
        .sync_all()
        .map_err(|error| format!("同步存储历史目录失败：{error}"))
}

fn write_index(index: &StorageIndex) -> Result<(), String> {
    validate_index(index)?;
    let bytes =
        serde_json::to_vec(index).map_err(|error| format!("序列化存储历史索引失败：{error}"))?;
    let name = CString::new("index.json").expect("fixed index name contains no NUL");
    write_store_file_atomic(&name, &bytes, MAX_INDEX_BYTES)
}

fn read_snapshot_from_index(id: &str, index: &StorageIndex) -> Result<StorageSnapshot, String> {
    if !is_valid_storage_id(id) {
        return Err("存储快照 ID 无效。".to_owned());
    }
    let summary = index
        .snapshots
        .iter()
        .find(|snapshot| snapshot.id == id)
        .ok_or_else(|| "找不到存储快照。".to_owned())?;
    let name = detail_file_name(id)?;
    let bytes = read_store_file(&name, MAX_SNAPSHOT_BYTES)?
        .ok_or_else(|| "找不到存储快照详情。".to_owned())?;
    if sha256_hex(&bytes) != summary.checksum {
        return Err("存储快照完整性校验失败。".to_owned());
    }
    let snapshot: StorageSnapshot =
        serde_json::from_slice(&bytes).map_err(|error| format!("解析存储快照失败：{error}"))?;
    app_core::kudu_storage_history::validate_storage_snapshot(&snapshot)?;
    if snapshot.id != id
        || snapshot.version != summary.version
        || snapshot.scope_id != summary.scope_id
        || snapshot.scope_key != summary.scope_key
        || snapshot.created_at != summary.created_at
        || snapshot.duration_ms != summary.duration_ms
        || snapshot.status != summary.status
        || snapshot.reason != summary.reason
        || snapshot.volume_id != summary.volume_id
        || snapshot.total_bytes != summary.total_bytes
        || snapshot.files != summary.files
        || snapshot.skipped != summary.skipped
        || snapshot.errors != summary.errors
        || snapshot.volume_size != summary.volume_size
        || snapshot.volume_free != summary.volume_free
    {
        return Err("存储快照与索引不匹配。".to_owned());
    }
    Ok(snapshot)
}

fn save_snapshot(snapshot: &StorageSnapshot) -> Result<(), String> {
    let _lock = lock_store()?;
    let mut index = read_index()?;
    if !index
        .scopes
        .iter()
        .any(|scope| scope.id == snapshot.scope_id)
    {
        return Err("跟踪文件夹已移除。".to_owned());
    }
    app_core::kudu_storage_history::validate_storage_snapshot(snapshot)?;
    let bytes =
        serde_json::to_vec(snapshot).map_err(|error| format!("序列化存储快照失败：{error}"))?;
    if bytes.len() as u64 > MAX_SNAPSHOT_BYTES {
        return Err("快照超过 5 MiB 元数据上限。".to_owned());
    }
    let name = detail_file_name(&snapshot.id)?;
    write_store_file_atomic(&name, &bytes, MAX_SNAPSHOT_BYTES)?;
    let summary = summary_from_snapshot(snapshot, bytes.len() as u64, sha256_hex(&bytes));
    let prior = index
        .snapshots
        .iter()
        .map(|item| item.id.clone())
        .collect::<HashSet<_>>();
    index.snapshots.retain(|item| item.id != snapshot.id);
    index.snapshots.insert(0, summary);
    retain_snapshots(&mut index);
    let retained = index
        .snapshots
        .iter()
        .map(|item| item.id.clone())
        .collect::<HashSet<_>>();
    let removed = prior
        .difference(&retained)
        .filter(|id| *id != &snapshot.id)
        .cloned()
        .collect::<Vec<_>>();
    write_index(&index)?;
    for id in removed {
        remove_store_file(&detail_file_name(&id)?)?;
    }
    Ok(())
}

fn update_attempt(scope_id: &str, at: &str) -> Result<(), String> {
    let _lock = lock_store()?;
    let mut index = read_index()?;
    let scope = index
        .scopes
        .iter_mut()
        .find(|scope| scope.id == scope_id)
        .ok_or_else(|| "跟踪文件夹已移除。".to_owned())?;
    scope.last_attempt_at = Some(at.to_owned());
    write_index(&index)
}

fn apply_retention(index: &mut StorageIndex) -> Result<(), String> {
    let now = parse_storage_timestamp(&now_iso_utc()).unwrap_or(i64::MAX);
    let expired = index
        .snapshots
        .iter()
        .filter(|snapshot| {
            parse_storage_timestamp(&snapshot.created_at).is_some_and(|created| {
                now.saturating_sub(created) > STORAGE_HISTORY_RETENTION_DAYS * 86_400_000
            })
        })
        .map(|snapshot| snapshot.id.clone())
        .collect::<HashSet<_>>();
    let total_bytes = index.snapshots.iter().fold(0u64, |sum, snapshot| {
        sum.saturating_add(snapshot.metadata_bytes)
    });
    if expired.is_empty()
        && index.snapshots.len() <= STORAGE_HISTORY_MAX_SNAPSHOTS
        && total_bytes <= MAX_TOTAL_SNAPSHOT_BYTES
    {
        return Ok(());
    }
    let prior = index
        .snapshots
        .iter()
        .map(|snapshot| snapshot.id.clone())
        .collect::<HashSet<_>>();
    index
        .snapshots
        .retain(|snapshot| !expired.contains(&snapshot.id));
    retain_snapshots(index);
    let retained = index
        .snapshots
        .iter()
        .map(|snapshot| snapshot.id.clone())
        .collect::<HashSet<_>>();
    let removed = prior.difference(&retained).cloned().collect::<Vec<_>>();
    write_index(index)?;
    for id in removed {
        remove_store_file(&detail_file_name(&id)?)?;
    }
    Ok(())
}

fn retain_snapshots(index: &mut StorageIndex) {
    let now = parse_storage_timestamp(&now_iso_utc()).unwrap_or(i64::MAX);
    let mut budget = 0u64;
    let mut keep = Vec::new();
    for (position, snapshot) in index.snapshots.drain(..).enumerate() {
        let fresh = parse_storage_timestamp(&snapshot.created_at).is_some_and(|created| {
            now.saturating_sub(created) <= STORAGE_HISTORY_RETENTION_DAYS * 86_400_000
        });
        if position < STORAGE_HISTORY_MAX_SNAPSHOTS
            && fresh
            && budget.saturating_add(snapshot.metadata_bytes) <= MAX_TOTAL_SNAPSHOT_BYTES
        {
            budget = budget.saturating_add(snapshot.metadata_bytes);
            keep.push(snapshot);
        }
    }
    index.snapshots = keep;
}

fn validate_index(index: &StorageIndex) -> Result<(), String> {
    if index.version != 1
        || index.scopes.len() > STORAGE_HISTORY_MAX_SCOPES
        || index.snapshots.len() > STORAGE_HISTORY_MAX_SNAPSHOTS
    {
        return Err("存储历史索引无效。".to_owned());
    }
    if index.scopes.iter().any(|scope| {
        !is_valid_storage_id(&scope.id)
            || scope.path.is_empty()
            || scope.path.len() > 32_768
            || scope.name.len() > 32_768
            || scope.volume_id.len() > 256
            || scope.relative_root.len() > 32_768
            || scope
                .growth_alert_bytes
                .is_some_and(|value| value == 0 || value > 1_000_000_000_000_000)
            || scope
                .free_alert_percent
                .is_some_and(|value| !(1..=100).contains(&value))
    }) || index.snapshots.iter().any(|summary| {
        !is_valid_storage_id(&summary.id)
            || !is_valid_storage_id(&summary.scope_id)
            || summary.checksum.len() != 64
            || !summary
                .checksum
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
            || summary.metadata_bytes > MAX_SNAPSHOT_BYTES
            || parse_storage_timestamp(&summary.created_at).is_none()
    }) {
        return Err("存储历史索引中包含无效记录。".to_owned());
    }
    Ok(())
}

fn summary_from_snapshot(
    snapshot: &StorageSnapshot,
    metadata_bytes: u64,
    checksum: String,
) -> StorageSnapshotSummary {
    StorageSnapshotSummary {
        version: snapshot.version,
        id: snapshot.id.clone(),
        scope_id: snapshot.scope_id.clone(),
        scope_key: snapshot.scope_key.clone(),
        created_at: snapshot.created_at.clone(),
        duration_ms: snapshot.duration_ms,
        status: snapshot.status,
        reason: snapshot.reason.clone(),
        volume_id: snapshot.volume_id.clone(),
        total_bytes: snapshot.total_bytes,
        files: snapshot.files,
        skipped: snapshot.skipped,
        errors: snapshot.errors,
        volume_size: snapshot.volume_size,
        volume_free: snapshot.volume_free,
        metadata_bytes,
        checksum,
    }
}

fn detail_file_name(id: &str) -> Result<CString, String> {
    if !is_valid_storage_id(id) {
        return Err("存储快照 ID 无效。".to_owned());
    }
    CString::new(format!("{id}.json")).map_err(|error| error.to_string())
}

static TEMP_FILE_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
static STORAGE_ID_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
