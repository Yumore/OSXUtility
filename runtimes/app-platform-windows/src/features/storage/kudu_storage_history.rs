use app_core::cancellation::CancellationToken;
use app_core::kudu_storage_history::{
    compare_storage_snapshots, is_valid_storage_id, parse_storage_timestamp,
    project_storage_capacity, KuduStorageHistoryProvider, StorageCaptureProgress,
    StorageCaptureResult, StorageComparisonPage, StorageHistoryList, StorageRow, StorageScope,
    StorageSnapshot, StorageSnapshotStatus, StorageSnapshotSummary, STORAGE_HISTORY_MAX_ROWS,
    STORAGE_HISTORY_MAX_SCOPES, STORAGE_HISTORY_MAX_SNAPSHOTS, STORAGE_HISTORY_RETENTION_DAYS,
};
use app_core::operation_id::OperationId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_INDEX_BYTES: u64 = 2 * 1024 * 1024;
const MAX_SNAPSHOT_BYTES: u64 = 5 * 1024 * 1024;
const MAX_TOTAL_SNAPSHOT_BYTES: u64 = 250 * 1024 * 1024;
const MAX_ENTRIES: usize = 250_000;
const MAX_DIRECTORIES: usize = 30_000;
const MAX_SCAN_DURATION: Duration = Duration::from_secs(300);
const REPORT_INTERVAL: Duration = Duration::from_millis(500);
static STORAGE_ID_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StorageIndex {
    version: u32,
    scopes: Vec<StorageScope>,
    snapshots: Vec<StorageSnapshotSummary>,
}

impl StorageIndex {
    fn empty() -> Self {
        Self {
            version: 1,
            scopes: Vec::new(),
            snapshots: Vec::new(),
        }
    }
}

#[derive(Default)]
pub struct WindowsKuduStorageHistory {
    store_lock: Mutex<()>,
    active_capture: Mutex<Option<CancellationToken>>,
}

struct VolumeInfo {
    id: String,
    compatible_ids: Vec<String>,
    root: PathBuf,
    size: u64,
    free: u64,
}

impl VolumeInfo {
    fn accepts_id(&self, candidate: &str) -> bool {
        self.id == candidate || self.compatible_ids.iter().any(|id| id == candidate)
    }
}

struct ScanOutcome {
    rows: Vec<StorageRow>,
    total_bytes: u64,
    files: u64,
    skipped: u64,
    errors: u64,
    status: StorageSnapshotStatus,
    reason: Option<String>,
}

struct ScanDirectory {
    path: PathBuf,
    depth: usize,
}

impl KuduStorageHistoryProvider for WindowsKuduStorageHistory {
    fn list(&self, scope_id: &str, offset: usize) -> Result<StorageHistoryList, String> {
        if offset > 900 {
            return Err("存储历史页码超出范围。".to_owned());
        }
        let _guard = self.lock_store()?;
        let mut index = self.read_index()?;
        self.apply_retention(&mut index)?;
        let scope_id = scope_id.trim();
        let snapshots = index
            .snapshots
            .iter()
            .filter(|snapshot| snapshot.scope_id == scope_id)
            .cloned()
            .collect::<Vec<_>>();
        let total = snapshots.len();
        let page = snapshots
            .into_iter()
            .skip(offset)
            .take(50)
            .collect::<Vec<_>>();
        let projection = project_storage_capacity(
            &index
                .snapshots
                .iter()
                .filter(|snapshot| snapshot.scope_id == scope_id)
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
        let root =
            fs::canonicalize(&requested).map_err(|error| format!("解析扫描目录失败：{error}"))?;
        let volume = volume_info(&root)?;
        let relative_root = relative_path(&volume.root, &root)?;
        let _guard = self.lock_store()?;
        let mut index = self.read_index()?;
        if let Some(existing) = index.scopes.iter_mut().find(|scope| {
            volume.accepts_id(&scope.volume_id) && scope.relative_root == relative_root
        }) {
            existing.path = root.to_string_lossy().into_owned();
            existing.name = existing.path.clone();
            let result = existing.clone();
            self.write_index(&index)?;
            return Ok(Some(result));
        }
        if index.scopes.len() >= STORAGE_HISTORY_MAX_SCOPES {
            return Err("最多可以跟踪 10 个文件夹。".to_owned());
        }
        let normalized = root.to_string_lossy().into_owned();
        let scope = StorageScope {
            id: new_storage_id(),
            name: normalized.clone(),
            path: normalized,
            volume_id: volume.id,
            relative_root,
            daily: false,
            growth_alert_bytes: None,
            free_alert_percent: None,
            last_attempt_at: None,
            last_alert_at: None,
        };
        index.scopes.push(scope.clone());
        self.write_index(&index)?;
        Ok(Some(scope))
    }

    fn configure_scope(
        &self,
        id: &str,
        daily: bool,
        growth_alert_bytes: Option<u64>,
        free_alert_percent: Option<u8>,
    ) -> Result<(), String> {
        if growth_alert_bytes.is_some_and(|value| value == 0 || value > 1_000_000_000_000_000)
            || free_alert_percent.is_some_and(|value| !(1..=100).contains(&value))
        {
            return Err("存储历史提醒阈值无效。".to_owned());
        }
        let _guard = self.lock_store()?;
        let mut index = self.read_index()?;
        let scope = index
            .scopes
            .iter_mut()
            .find(|scope| scope.id == id)
            .ok_or_else(|| "找不到被跟踪的文件夹。".to_owned())?;
        scope.daily = daily;
        scope.growth_alert_bytes = growth_alert_bytes;
        scope.free_alert_percent = free_alert_percent;
        self.write_index(&index)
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
        if !system_is_idle_and_on_ac_power() {
            return Ok(None);
        }
        let due_scope = {
            let _guard = self.lock_store()?;
            let mut index = self.read_index()?;
            self.apply_retention(&mut index)?;
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
                .min(i64::MAX as u128) as i64;
            index
                .scopes
                .iter()
                .filter(|scope| {
                    scope.daily
                        && scope
                            .last_attempt_at
                            .as_deref()
                            .and_then(parse_storage_timestamp)
                            .map_or(true, |last| now.saturating_sub(last) >= 86_400_000)
                })
                .min_by_key(|scope| {
                    scope
                        .last_attempt_at
                        .as_deref()
                        .and_then(parse_storage_timestamp)
                        .unwrap_or(i64::MIN)
                })
                .map(|scope| scope.id.clone())
        };
        let Some(scope_id) = due_scope else {
            return Ok(None);
        };
        self.capture(&scope_id, &CancellationToken::default(), &|_| {})
            .map(Some)
    }

    fn delete(&self, id: &str, scope: bool) -> Result<(), String> {
        if !is_valid_storage_id(id) {
            return Err("存储历史 ID 无效。".to_owned());
        }
        let active = self
            .active_capture
            .lock()
            .map_err(|_| "存储采集状态锁已损坏。".to_owned())?;
        if active.is_some() {
            return Err("请等待当前存储采集完成。".to_owned());
        }
        let _guard = self.lock_store()?;
        let mut index = self.read_index()?;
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
        self.write_index(&index)?;
        for snapshot_id in removed {
            let path = detail_path(&snapshot_id)?;
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("删除存储快照详情失败：{error}")),
            }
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
        let before = self.read_snapshot(before_id)?;
        let after = self.read_snapshot(after_id)?;
        let mut comparison = compare_storage_snapshots(&before, &after);
        let total = comparison.rows.len();
        comparison.rows = comparison.rows.into_iter().skip(offset).take(50).collect();
        Ok(StorageComparisonPage { comparison, total })
    }

    fn export(&self, snapshot_id: &str, destination: &str) -> Result<bool, String> {
        let snapshot = self.read_snapshot(snapshot_id)?;
        let index = self.read_index()?;
        let scope = index
            .scopes
            .iter()
            .find(|scope| scope.id == snapshot.scope_id);
        let Some(scope) = scope else {
            return Err("跟踪文件夹已移除。".to_owned());
        };
        let content =
            serde_json::to_vec_pretty(&serde_json::json!({"scope": scope, "snapshot": snapshot}))
                .map_err(|error| format!("序列化存储快照失败：{error}"))?;
        let path = PathBuf::from(destination);
        if !path.is_absolute() || path.as_os_str().is_empty() {
            return Err("请选择有效的导出文件路径。".to_owned());
        }
        fs::write(&path, content).map_err(|error| format!("导出存储快照失败：{error}"))?;
        Ok(true)
    }

    fn open(&self, snapshot_id: &str, relative: &str) -> Result<(), String> {
        let snapshot = self.read_snapshot(snapshot_id)?;
        if relative.is_empty()
            || Path::new(relative).is_absolute()
            || relative
                .split(['\\', '/'])
                .any(|component| component == "..")
            || !snapshot.rows.iter().any(|row| row.path == relative)
        {
            return Err("存储快照中的目录路径无效。".to_owned());
        }
        let index = self.read_index()?;
        let scope = index
            .scopes
            .iter()
            .find(|scope| scope.id == snapshot.scope_id)
            .ok_or_else(|| "跟踪文件夹已移除。".to_owned())?;
        let root = PathBuf::from(&scope.path);
        let target = root.join(relative.replace('/', "\\"));
        let relative_check = target
            .strip_prefix(&root)
            .map_err(|_| "存储快照目录逃逸出跟踪范围。".to_owned())?;
        if relative_check
            .components()
            .any(|part| matches!(part, std::path::Component::ParentDir))
        {
            return Err("存储快照目录逃逸出跟踪范围。".to_owned());
        }
        validate_storage_root(&root)?;
        super::portable_migration::ensure_no_reparse_ancestors(&target)?;
        super::downloads_review::open_download_location(&target)
    }
}

fn system_is_idle_and_on_ac_power() -> bool {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

    unsafe {
        let mut power = SYSTEM_POWER_STATUS::default();
        if !GetSystemPowerStatus(&mut power).as_bool() || power.ACLineStatus != 1 {
            return false;
        }
        let mut last_input = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            ..Default::default()
        };
        if !GetLastInputInfo(&mut last_input).as_bool() {
            return false;
        }
        GetTickCount().wrapping_sub(last_input.dwTime) >= 120_000
    }
}

impl WindowsKuduStorageHistory {
    fn lock_store(&self) -> Result<std::sync::MutexGuard<'_, ()>, String> {
        self.store_lock
            .lock()
            .map_err(|_| "存储历史文件锁已损坏。".to_owned())
    }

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
            let _guard = self.lock_store()?;
            let index = self.read_index()?;
            index
                .scopes
                .iter()
                .find(|scope| scope.id == id)
                .cloned()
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
            reason: Some(
                "Capture did not complete. If no capture is running, it was interrupted."
                    .to_owned(),
            ),
            volume_id: scope.volume_id.clone(),
            total_bytes: 0,
            files: 0,
            skipped: 0,
            errors: 0,
            volume_size: None,
            volume_free: None,
            rows: Vec::new(),
        };
        self.update_attempt(&scope.id, created_at)?;
        self.save_snapshot(&snapshot)?;
        let capture = (|| -> Result<ScanOutcome, String> {
            let root = PathBuf::from(&scope.path);
            validate_storage_root(&root)?;
            let canonical_root =
                fs::canonicalize(&root).map_err(|error| format!("解析跟踪目录失败：{error}"))?;
            let identity =
                super::downloads_review::FileIdentity::from_path(&canonical_root, false)?;
            let volume = volume_info(&canonical_root)?;
            let relative = relative_path(&volume.root, &canonical_root)?;
            if !volume.accepts_id(&scope.volume_id) || relative != scope.relative_root {
                return Err("所选卷或文件夹身份已变化。".to_owned());
            }
            let exclusions = super::downloads_review::load_kudu_exclusions()?;
            let private_root = history_directory()?
                .parent()
                .map(Path::to_path_buf)
                .ok_or_else(|| "Kudu 数据目录无效。".to_owned())?;
            let mut all_exclusions = exclusions.clone();
            all_exclusions.push(private_root.to_string_lossy().into_owned());
            if super::downloads_review::is_excluded_path(&canonical_root, &all_exclusions) {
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
            snapshot.scope_key = scope_key(&scope.volume_id, &relative, &all_exclusions)?;
            snapshot.volume_size = Some(volume.size);
            snapshot.volume_free = Some(volume.free);
            let scan = scan_storage_scope(
                &canonical_root,
                identity,
                volume.id.clone(),
                &all_exclusions,
                cancellation,
                progress,
                started,
            )?;
            let final_volume = volume_info(&canonical_root)?;
            if final_volume.id != volume.id {
                return Ok(ScanOutcome {
                    status: StorageSnapshotStatus::Partial,
                    reason: Some("changed".to_owned()),
                    ..scan
                });
            }
            snapshot.volume_free = Some(final_volume.free);
            snapshot.volume_size = Some(final_volume.size);
            Ok(scan)
        })();
        match capture {
            Ok(scan) => {
                snapshot.status = scan.status;
                snapshot.reason = scan.reason;
                snapshot.rows = scan.rows;
                snapshot.total_bytes = scan.total_bytes;
                snapshot.files = scan.files;
                snapshot.skipped = scan.skipped;
                snapshot.errors = scan.errors;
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
        self.save_snapshot(&snapshot)?;
        Ok(snapshot)
    }

    fn update_attempt(&self, scope_id: &str, at: &str) -> Result<(), String> {
        let _guard = self.lock_store()?;
        let mut index = self.read_index()?;
        let scope = index
            .scopes
            .iter_mut()
            .find(|scope| scope.id == scope_id)
            .ok_or_else(|| "跟踪文件夹已移除。".to_owned())?;
        scope.last_attempt_at = Some(at.to_owned());
        self.write_index(&index)
    }

    fn alert_for_snapshot(&self, snapshot: &StorageSnapshot) -> Result<Option<String>, String> {
        if snapshot.status != StorageSnapshotStatus::Complete
            || !super::downloads_review::load_kudu_show_notification_on_complete()?
        {
            return Ok(None);
        }
        let _guard = self.lock_store()?;
        let mut index = self.read_index()?;
        let scope_position = index
            .scopes
            .iter()
            .position(|scope| scope.id == snapshot.scope_id)
            .ok_or_else(|| "跟踪文件夹已移除。".to_owned())?;
        let scope = &index.scopes[scope_position];
        let now = parse_storage_timestamp(&now_iso_utc()).unwrap_or(i64::MAX);
        let message =
            storage_alert_message(scope, &index.snapshots, snapshot, now).map(str::to_owned);
        if message.is_some() {
            index.scopes[scope_position].last_alert_at = Some(now_iso_utc());
            self.write_index(&index)?;
        }
        Ok(message)
    }

    fn save_snapshot(&self, snapshot: &StorageSnapshot) -> Result<(), String> {
        let _guard = self.lock_store()?;
        let mut index = self.read_index()?;
        if !index
            .scopes
            .iter()
            .any(|scope| scope.id == snapshot.scope_id)
        {
            return Err("跟踪文件夹已移除。".to_owned());
        }
        validate_snapshot(snapshot)?;
        let body =
            serde_json::to_vec(snapshot).map_err(|error| format!("序列化存储快照失败：{error}"))?;
        if body.len() as u64 > MAX_SNAPSHOT_BYTES {
            return Err("快照超过 5 MiB 元数据上限。".to_owned());
        }
        let path = detail_path(&snapshot.id)?;
        write_atomic(&path, &body)?;
        let summary = summary_from_snapshot(
            snapshot,
            body.len() as u64,
            super::sha256::sha256_bytes(&body).map_err(|error| error.to_string())?,
        );
        let prior_ids = index
            .snapshots
            .iter()
            .map(|item| item.id.clone())
            .collect::<HashSet<_>>();
        index.snapshots.retain(|item| item.id != snapshot.id);
        index.snapshots.insert(0, summary);
        retain_snapshots(&mut index);
        let retained_ids = index
            .snapshots
            .iter()
            .map(|item| item.id.clone())
            .collect::<HashSet<_>>();
        let removed_ids = prior_ids
            .difference(&retained_ids)
            .filter(|id| *id != &snapshot.id)
            .cloned()
            .collect::<Vec<_>>();
        self.write_index(&index)?;
        for id in removed_ids {
            match fs::remove_file(detail_path(&id)?) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("清理过期存储快照详情失败：{error}")),
            }
        }
        Ok(())
    }

    fn read_index(&self) -> Result<StorageIndex, String> {
        let path = index_path()?;
        ensure_store_directory()?;
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(StorageIndex::empty());
            }
            Err(error) => return Err(format!("读取存储历史目录索引失败：{error}")),
        };
        if !metadata.is_file()
            || super::downloads_review::is_reparse_point(&metadata)
            || metadata.len() > MAX_INDEX_BYTES
        {
            return self.quarantine_corrupt_index(&path);
        }
        let bytes = fs::read(&path).map_err(|error| format!("读取存储历史索引失败：{error}"))?;
        let parsed = serde_json::from_slice::<StorageIndex>(&bytes);
        match parsed {
            Ok(index) if validate_index(&index).is_ok() => Ok(index),
            _ => self.quarantine_corrupt_index(&path),
        }
    }

    fn quarantine_corrupt_index(&self, path: &Path) -> Result<StorageIndex, String> {
        if fs::symlink_metadata(path).is_ok() {
            let quarantine =
                path.with_file_name(format!("index.json.corrupt-{}", now_file_suffix()));
            fs::rename(path, &quarantine)
                .map_err(|error| format!("隔离损坏的存储历史索引失败：{error}"))?;
        }
        Ok(StorageIndex::empty())
    }

    fn write_index(&self, index: &StorageIndex) -> Result<(), String> {
        validate_index(index)?;
        let bytes = serde_json::to_vec(index)
            .map_err(|error| format!("序列化存储历史索引失败：{error}"))?;
        if bytes.len() as u64 > MAX_INDEX_BYTES {
            return Err("存储历史索引超过 2 MiB。".to_owned());
        }
        write_atomic(&index_path()?, &bytes)
    }

    fn read_snapshot(&self, id: &str) -> Result<StorageSnapshot, String> {
        if !is_valid_storage_id(id) {
            return Err("存储快照 ID 无效。".to_owned());
        }
        let index = self.read_index()?;
        let summary = index
            .snapshots
            .iter()
            .find(|snapshot| snapshot.id == id)
            .ok_or_else(|| "找不到存储快照。".to_owned())?;
        let path = detail_path(id)?;
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("读取存储快照文件失败：{error}"))?;
        if !metadata.is_file()
            || super::downloads_review::is_reparse_point(&metadata)
            || metadata.len() > MAX_SNAPSHOT_BYTES
        {
            return Err("存储快照详情文件无效。".to_owned());
        }
        let bytes = fs::read(&path).map_err(|error| format!("读取存储快照详情失败：{error}"))?;
        if super::sha256::sha256_bytes(&bytes).map_err(|error| error.to_string())?
            != summary.checksum
        {
            return Err("存储快照完整性校验失败。".to_owned());
        }
        let snapshot: StorageSnapshot =
            serde_json::from_slice(&bytes).map_err(|error| format!("解析存储快照失败：{error}"))?;
        validate_snapshot(&snapshot)?;
        if snapshot.id != id || snapshot.scope_id != summary.scope_id {
            return Err("存储快照与索引不匹配。".to_owned());
        }
        Ok(snapshot)
    }

    fn apply_retention(&self, index: &mut StorageIndex) -> Result<(), String> {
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
        let prior_ids = index
            .snapshots
            .iter()
            .map(|snapshot| snapshot.id.clone())
            .collect::<HashSet<_>>();
        index
            .snapshots
            .retain(|snapshot| !expired.contains(&snapshot.id));
        retain_snapshots(index);
        let retained_ids = index
            .snapshots
            .iter()
            .map(|snapshot| snapshot.id.clone())
            .collect::<HashSet<_>>();
        let removed = prior_ids
            .difference(&retained_ids)
            .cloned()
            .collect::<HashSet<_>>();
        self.write_index(index)?;
        for id in removed {
            let path = detail_path(&id)?;
            match fs::remove_file(path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("清理过期存储快照失败：{error}")),
            }
        }
        Ok(())
    }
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

fn validate_storage_root(path: &Path) -> Result<(), String> {
    if !path.is_absolute()
        || path.to_string_lossy().starts_with("\\\\")
        || path.to_string_lossy().contains('\0')
    {
        return Err("请选择本地文件夹。".to_owned());
    }
    let mut current = Some(path);
    while let Some(component) = current {
        let metadata = fs::symlink_metadata(component)
            .map_err(|error| format!("读取跟踪目录失败：{error}"))?;
        if !metadata.is_dir() || super::downloads_review::is_reparse_point(&metadata) {
            return Err("不支持链接或重解析点目录。".to_owned());
        }
        let parent = component.parent();
        if parent.is_some_and(|parent| parent == component) {
            break;
        }
        current = parent;
    }
    let canonical = fs::canonicalize(path).map_err(|error| format!("读取跟踪目录失败：{error}"))?;
    super::portable_migration::ensure_no_reparse_ancestors(&canonical)
}

fn volume_info(path: &Path) -> Result<VolumeInfo, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetVolumeInformationW, GetVolumePathNameW,
    };
    use windows::Win32::System::WindowsProgramming::DRIVE_FIXED;
    let wide_path = path
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let mut volume_root = [0u16; 32768];
    if !unsafe { GetVolumePathNameW(PCWSTR::from_raw(wide_path.as_ptr()), &mut volume_root) }
        .as_bool()
    {
        return Err(format!(
            "读取卷挂载点失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    let root_end = volume_root
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(volume_root.len());
    let root = PathBuf::from(String::from_utf16_lossy(&volume_root[..root_end]));
    let root_wide = root
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    if unsafe { GetDriveTypeW(PCWSTR::from_raw(root_wide.as_ptr())) } != DRIVE_FIXED {
        return Err("请选择本地固定磁盘上的文件夹。".to_owned());
    }
    let mut serial = 0u32;
    let mut filesystem_name = [0u16; 260];
    if !unsafe {
        GetVolumeInformationW(
            PCWSTR::from_raw(root_wide.as_ptr()),
            None,
            Some(&mut serial),
            None,
            None,
            Some(&mut filesystem_name),
        )
        .as_bool()
    } {
        return Err(format!(
            "读取卷标识失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    let fs_end = filesystem_name
        .iter()
        .position(|value| *value == 0)
        .unwrap_or(filesystem_name.len());
    let file_system = String::from_utf16_lossy(&filesystem_name[..fs_end]);
    let mut available = 0u64;
    let mut total = 0u64;
    let mut free = 0u64;
    if !unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR::from_raw(wide_path.as_ptr()),
            Some(&mut available),
            Some(&mut total),
            Some(&mut free),
        )
    }
    .as_bool()
    {
        return Err(format!(
            "读取卷容量失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    if total == 0 || free > total {
        return Err("卷容量测量不可用。".to_owned());
    }
    let (id, compatible_id) = storage_volume_ids(serial, &file_system)?;
    Ok(VolumeInfo {
        id,
        compatible_ids: vec![compatible_id],
        root,
        size: total,
        free,
    })
}

fn relative_path(root: &Path, path: &Path) -> Result<String, String> {
    let relative = path
        .strip_prefix(root)
        .map_err(|_| "跟踪目录不属于所识别的卷。".to_owned())?;
    Ok(relative.to_string_lossy().replace('\\', "/"))
}

fn storage_volume_ids(serial: u32, filesystem: &str) -> Result<(String, String), String> {
    let legacy_input = format!("{serial}|{}", filesystem.to_lowercase());
    let current_input = format!("{serial:08x}|{filesystem}");
    let canonical =
        super::sha256::sha256_bytes(legacy_input.as_bytes()).map_err(|error| error.to_string())?;
    let compatible =
        super::sha256::sha256_bytes(current_input.as_bytes()).map_err(|error| error.to_string())?;
    Ok((canonical, compatible))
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
    super::sha256::sha256_bytes(&bytes).map_err(|error| error.to_string())
}

fn scan_storage_scope(
    root: &Path,
    root_identity: super::downloads_review::FileIdentity,
    volume_id: String,
    exclusions: &[String],
    cancellation: &CancellationToken,
    progress: &dyn Fn(StorageCaptureProgress),
    started: Instant,
) -> Result<ScanOutcome, String> {
    let root_volume = root_identity.volume;
    let mut rows = BTreeMap::<String, StorageRow>::new();
    rows.insert(
        String::new(),
        StorageRow {
            path: String::new(),
            bytes: 0,
            files: 0,
        },
    );
    let mut queue = vec![ScanDirectory {
        path: root.to_path_buf(),
        depth: 0,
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
        let before = match super::downloads_review::FileIdentity::from_path(&directory.path, false)
        {
            Ok(identity) if identity.volume == root_volume => identity,
            Ok(_) => {
                skipped += 1;
                partial = true;
                continue;
            }
            Err(_) => {
                errors += 1;
                partial = true;
                continue;
            }
        };
        if super::downloads_review::is_excluded_path(&directory.path, exclusions)
            || super::portable_migration::ensure_no_reparse_ancestors(&directory.path).is_err()
            || fs::canonicalize(&directory.path)
                .map(|canonical| canonical != directory.path)
                .unwrap_or(true)
        {
            skipped += 1;
            continue;
        }
        let entries = match fs::read_dir(&directory.path) {
            Ok(entries) => entries,
            Err(_) => {
                errors += 1;
                partial = true;
                continue;
            }
        };
        let mut local_bytes = 0u64;
        let mut local_files = 0u64;
        let mut child_directories = Vec::new();
        let mut row_paths = Vec::new();
        let mut changed = false;
        for entry in entries {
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
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => {
                    errors += 1;
                    partial = true;
                    continue;
                }
            };
            let path = entry.path();
            if super::downloads_review::is_excluded_path(&path, exclusions) {
                skipped += 1;
                continue;
            }
            let metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(_) => {
                    errors += 1;
                    partial = true;
                    continue;
                }
            };
            if super::downloads_review::is_reparse_point(&metadata) {
                skipped += 1;
                continue;
            }
            let identity = match super::downloads_review::FileIdentity::from_path(&path, false) {
                Ok(identity) => identity,
                Err(_) => {
                    errors += 1;
                    partial = true;
                    continue;
                }
            };
            if identity.volume != root_volume {
                skipped += 1;
                continue;
            }
            if metadata.is_dir() {
                if directory.depth >= 128
                    || queue.len() + child_directories.len() + directories >= MAX_DIRECTORIES
                {
                    partial = true;
                    reason = Some("limit".to_owned());
                    continue;
                }
                if directory.depth < 3 && rows.len() + row_paths.len() < STORAGE_HISTORY_MAX_ROWS {
                    if let Ok(relative) = path.strip_prefix(root) {
                        row_paths.push(relative.to_string_lossy().replace('\\', "/"));
                    }
                }
                child_directories.push(ScanDirectory {
                    path,
                    depth: directory.depth + 1,
                });
            } else if metadata.is_file() {
                local_bytes = local_bytes.saturating_add(identity.size);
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
        let after = super::downloads_review::FileIdentity::from_path(&directory.path, false);
        let after_path_matches = fs::canonicalize(&directory.path)
            .map(|canonical| canonical == directory.path)
            .unwrap_or(false);
        if !matches!(after, Ok(after) if after.volume == before.volume && after.index == before.index && after.created == before.created)
            || !after_path_matches
        {
            skipped += 1;
            partial = true;
            reason = Some("changed".to_owned());
            changed = true;
        }
        if changed {
            continue;
        }
        for path in row_paths {
            rows.entry(path.clone()).or_insert(StorageRow {
                path,
                bytes: 0,
                files: 0,
            });
        }
        queue.extend(child_directories);
        let relative = directory
            .path
            .strip_prefix(root)
            .map(|path| path.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        let parts = relative
            .split('/')
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>();
        for depth in 0..=parts.len().min(3) {
            let key = parts[..depth].join("/");
            if let Some(row) = rows.get_mut(&key) {
                row.bytes = row.bytes.saturating_add(local_bytes);
                row.files = row.files.saturating_add(local_files);
            }
        }
        if last_report.elapsed() >= REPORT_INTERVAL {
            last_report = Instant::now();
            progress(StorageCaptureProgress {
                current_path: directory.path.to_string_lossy().into_owned(),
                entries_scanned: visited,
                directories_scanned: directories,
                files_counted: rows.get("").map(|row| row.files).unwrap_or_default(),
                bytes_counted: rows.get("").map(|row| row.bytes).unwrap_or_default(),
                skipped,
                errors,
            });
        }
    }
    let final_root = super::downloads_review::FileIdentity::from_path(root, false);
    if !matches!(final_root, Ok(final_root) if final_root.volume == root_identity.volume && final_root.index == root_identity.index && final_root.created == root_identity.created)
    {
        partial = true;
        reason = Some("changed".to_owned());
    }
    let status = if cancellation.is_cancelled() {
        StorageSnapshotStatus::Cancelled
    } else if partial {
        StorageSnapshotStatus::Partial
    } else {
        StorageSnapshotStatus::Complete
    };
    if cancellation.is_cancelled() {
        reason = Some("cancelled".to_owned());
    } else if reason.is_none() && errors > 0 {
        reason = Some("inaccessible".to_owned());
    }
    let root_row = rows.get("").cloned().unwrap_or(StorageRow {
        path: String::new(),
        bytes: 0,
        files: 0,
    });
    let _ = volume_id;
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

fn validate_snapshot(snapshot: &StorageSnapshot) -> Result<(), String> {
    app_core::kudu_storage_history::validate_storage_snapshot(snapshot)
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

fn ensure_store_directory() -> Result<PathBuf, String> {
    let path = history_directory()?;
    fs::create_dir_all(&path).map_err(|error| format!("创建存储历史目录失败：{error}"))?;
    super::portable_migration::ensure_no_reparse_ancestors(&path)?;
    Ok(path)
}

fn history_directory() -> Result<PathBuf, String> {
    let app_data = std::env::var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .map(|profile| PathBuf::from(profile).join("AppData").join("Roaming"))
        })
        .ok_or_else(|| "当前用户缺少 APPDATA 路径。".to_owned())?;
    let packaged = app_data.join("kudu").join("storage-history");
    let development = app_data
        .join("kudu")
        .join("Kudu-Dev")
        .join("storage-history");
    let development_root = app_data.join("Kudu-Dev").join("storage-history");
    for candidate in [&packaged, &development, &development_root] {
        if fs::symlink_metadata(candidate.join("index.json")).is_ok() {
            return Ok(candidate.clone());
        }
    }
    Ok(packaged)
}

fn index_path() -> Result<PathBuf, String> {
    Ok(history_directory()?.join("index.json"))
}
fn detail_path(id: &str) -> Result<PathBuf, String> {
    if !is_valid_storage_id(id) {
        return Err("存储快照 ID 无效。".to_owned());
    }
    Ok(history_directory()?.join(format!("{id}.json")))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "存储文件缺少父目录。".to_owned())?;
    fs::create_dir_all(parent).map_err(|error| format!("创建存储目录失败：{error}"))?;
    super::portable_migration::ensure_no_reparse_ancestors(parent)?;
    let temporary = path.with_extension(format!("{}.tmp", OperationId::new()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| format!("创建临时存储文件失败：{error}"))?;
    use std::io::Write;
    file.write_all(bytes)
        .map_err(|error| format!("写入临时存储文件失败：{error}"))?;
    file.flush()
        .map_err(|error| format!("刷新临时存储文件失败：{error}"))?;
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(format!("原子替换存储文件失败：{error}"));
    }
    Ok(())
}

fn new_storage_id() -> String {
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64;
    let counter = STORAGE_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let raw = format!("{time:016x}{counter:016x}");
    format!(
        "{}-{}-{}-{}-{}",
        &raw[0..8],
        &raw[8..12],
        &raw[12..16],
        &raw[16..20],
        &raw[20..32]
    )
}

fn now_file_suffix() -> String {
    format!(
        "{:x}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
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

#[cfg(test)]
mod tests {
    use super::{
        scan_storage_scope, storage_alert_message, storage_volume_ids, validate_storage_root,
    };
    use app_core::cancellation::CancellationToken;
    use app_core::kudu_storage_history::{
        StorageCaptureProgress, StorageScope, StorageSnapshot, StorageSnapshotStatus,
        StorageSnapshotSummary,
    };
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TestDirectory(std::path::PathBuf);

    #[test]
    fn volume_identity_matches_legacy_systeminformation_serial_and_filesystem_contract() {
        let (legacy, previous_rust) =
            storage_volume_ids(50_805_805, "NTFS").expect("hash volume identity");
        assert_eq!(
            legacy,
            crate::sha256::sha256_bytes(b"50805805|ntfs").expect("legacy digest")
        );
        assert_eq!(
            previous_rust,
            crate::sha256::sha256_bytes(b"03073c2d|NTFS").expect("previous Rust digest")
        );
    }

    fn alert_scope() -> StorageScope {
        StorageScope {
            id: "12345678-1234-1234-1234-123456789abc".to_owned(),
            name: "tracked".to_owned(),
            path: r"D:\tracked".to_owned(),
            volume_id: "volume".to_owned(),
            relative_root: "tracked".to_owned(),
            daily: false,
            growth_alert_bytes: Some(100),
            free_alert_percent: Some(10),
            last_attempt_at: None,
            last_alert_at: None,
        }
    }

    fn alert_snapshot() -> StorageSnapshot {
        StorageSnapshot {
            version: 1,
            id: "22345678-1234-1234-1234-123456789abc".to_owned(),
            scope_id: "12345678-1234-1234-1234-123456789abc".to_owned(),
            scope_key: "same-scope".to_owned(),
            created_at: "2026-01-02T00:00:00Z".to_owned(),
            duration_ms: 1,
            status: StorageSnapshotStatus::Complete,
            reason: None,
            volume_id: "volume".to_owned(),
            total_bytes: 1_200,
            files: 1,
            skipped: 0,
            errors: 0,
            volume_size: Some(1_000),
            volume_free: Some(90),
            rows: Vec::new(),
        }
    }

    fn prior_summary() -> StorageSnapshotSummary {
        StorageSnapshotSummary {
            version: 1,
            id: "32345678-1234-1234-1234-123456789abc".to_owned(),
            scope_id: "12345678-1234-1234-1234-123456789abc".to_owned(),
            scope_key: "same-scope".to_owned(),
            created_at: "2026-01-01T00:00:00Z".to_owned(),
            duration_ms: 1,
            status: StorageSnapshotStatus::Complete,
            reason: None,
            volume_id: "volume".to_owned(),
            total_bytes: 1_000,
            files: 1,
            skipped: 0,
            errors: 0,
            volume_size: Some(1_000),
            volume_free: Some(200),
            metadata_bytes: 100,
            checksum: "a".repeat(64),
        }
    }

    #[test]
    fn storage_alerts_obey_growth_free_space_and_daily_cooldown_thresholds() {
        let scope = alert_scope();
        let snapshot = alert_snapshot();
        let previous = prior_summary();
        let now = app_core::kudu_storage_history::parse_storage_timestamp("2026-01-02T00:00:00Z")
            .expect("parse current time");
        assert_eq!(
            storage_alert_message(&scope, std::slice::from_ref(&previous), &snapshot, now),
            Some("受跟踪卷的可用空间低于设定阈值。")
        );
        let mut enough_space = snapshot.clone();
        enough_space.volume_free = Some(200);
        assert_eq!(
            storage_alert_message(&scope, &[previous], &enough_space, now),
            Some("受跟踪文件夹的增长量超过设定阈值。")
        );
        let mut recently_alerted = scope.clone();
        recently_alerted.last_alert_at = Some("2026-01-01T12:00:00Z".to_owned());
        assert_eq!(
            storage_alert_message(&recently_alerted, &[], &snapshot, now),
            None
        );
        let mut incomplete = snapshot;
        incomplete.status = StorageSnapshotStatus::Partial;
        assert_eq!(storage_alert_message(&scope, &[], &incomplete, now), None);
    }

    impl TestDirectory {
        fn new() -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock before epoch")
                .as_nanos();
            let path = std::env::temp_dir().join(format!("antidefender-storage-history-{nonce}"));
            fs::create_dir_all(&path).expect("create isolated test directory");
            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn storage_scan_counts_deep_files_and_keeps_three_levels_of_details() {
        let directory = TestDirectory::new();
        let deep = directory.0.join("a").join("b").join("c").join("deep");
        fs::create_dir_all(&deep).expect("create nested tree");
        fs::write(deep.join("nested.bin"), [0u8; 123]).expect("write deep file");
        fs::write(directory.0.join("root.bin"), [0u8; 7]).expect("write root file");
        let root = fs::canonicalize(&directory.0).expect("canonical root");
        let identity = super::super::downloads_review::FileIdentity::from_path(&root, false)
            .expect("read root identity");
        let cancellation = CancellationToken::default();
        let progress = |_value: StorageCaptureProgress| {};
        let result = scan_storage_scope(
            &root,
            identity,
            "volume".to_owned(),
            &[],
            &cancellation,
            &progress,
            std::time::Instant::now(),
        )
        .expect("scan storage tree");
        assert_eq!(result.status, StorageSnapshotStatus::Complete);
        assert_eq!(result.total_bytes, 130);
        assert_eq!(result.files, 2);
        assert!(result
            .rows
            .iter()
            .any(|row| row.path == "a/b/c" && row.bytes == 123));
        assert!(result.rows.iter().all(|row| !row.path.contains("deep")));
    }

    #[test]
    fn cancellation_is_preserved_as_a_distinct_capture_status() {
        let directory = TestDirectory::new();
        fs::write(directory.0.join("file.bin"), [1u8; 4]).expect("write test file");
        let root = fs::canonicalize(&directory.0).expect("canonical root");
        let identity = super::super::downloads_review::FileIdentity::from_path(&root, false)
            .expect("read root identity");
        let cancellation = CancellationToken::default();
        cancellation.cancel();
        let progress = |_value: StorageCaptureProgress| {};
        let result = scan_storage_scope(
            &root,
            identity,
            "volume".to_owned(),
            &[],
            &cancellation,
            &progress,
            std::time::Instant::now(),
        )
        .expect("cancelled scan result");
        assert_eq!(result.status, StorageSnapshotStatus::Cancelled);
        assert_eq!(result.reason.as_deref(), Some("cancelled"));
        assert_eq!(result.files, 0);
    }

    #[test]
    fn local_scan_root_is_accepted() {
        let directory = TestDirectory::new();
        assert!(validate_storage_root(&directory.0).is_ok());
    }
}
