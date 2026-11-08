use app_core::cancellation::CancellationToken;
use app_core::downloads_review::{
    classify_download, is_incomplete_download, validate_download_trash_request, DownloadEntry,
    DownloadsReviewProvider, DownloadsScanResult, DownloadsTrashResult,
};
use app_core::operation_id::OperationId;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, UNIX_EPOCH};

const MAX_SCAN_ENTRIES: usize = 10_000;
const MAX_SCAN_DURATION: Duration = Duration::from_secs(30);
const MAX_KUDU_SETTINGS_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct FileIdentity {
    pub(crate) volume: u32,
    pub(crate) index: u64,
    pub(crate) links: u32,
    pub(crate) size: u64,
    pub(crate) modified: u64,
    pub(crate) created: u64,
}

impl FileIdentity {
    pub(crate) fn from_path(path: &Path, reject_hard_links: bool) -> Result<Self, String> {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::Storage::FileSystem::{
            CreateFileW, GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
            FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
            OPEN_EXISTING,
        };
        let wide = path
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>();
        let handle = unsafe {
            CreateFileW(
                PCWSTR::from_raw(wide.as_ptr()),
                FILE_READ_ATTRIBUTES.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                None,
            )
        }
        .map_err(|error| format!("打开文件身份句柄失败：{error}"))?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        let read = unsafe { GetFileInformationByHandle(handle, &mut info) };
        let _ = unsafe { CloseHandle(handle) };
        if !read.as_bool() {
            return Err(format!(
                "读取文件身份失败：{}",
                std::io::Error::last_os_error()
            ));
        }
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err("下载路径指向重解析点。".to_owned());
        }
        let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
        let links = info.nNumberOfLinks;
        if index == 0 || (reject_hard_links && links != 1) {
            return Err("下载文件是硬链接或文件身份不可用。".to_owned());
        }
        Ok(Self {
            volume: info.dwVolumeSerialNumber,
            index,
            links,
            size: (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow),
            modified: (u64::from(info.ftLastWriteTime.dwHighDateTime) << 32)
                | u64::from(info.ftLastWriteTime.dwLowDateTime),
            created: (u64::from(info.ftCreationTime.dwHighDateTime) << 32)
                | u64::from(info.ftCreationTime.dwLowDateTime),
        })
    }

    pub(crate) fn matches_after_move(&self, other: &Self) -> bool {
        self.volume == other.volume
            && self.index == other.index
            && self.links == other.links
            && self.size == other.size
            && self.modified == other.modified
            && self.created == other.created
    }
}

#[derive(Clone, Debug)]
struct DownloadRecord {
    path: PathBuf,
    identity: FileIdentity,
}

#[derive(Clone, Debug)]
struct DownloadSession {
    id: String,
    root: PathBuf,
    root_identity: FileIdentity,
    files: HashMap<String, DownloadRecord>,
}

#[derive(Default)]
struct ReviewState {
    busy: bool,
    session: Option<DownloadSession>,
}

#[derive(Default)]
pub struct WindowsDownloadsReview {
    state: Mutex<ReviewState>,
}

struct BusyGuard<'a>(&'a Mutex<ReviewState>);

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut state) = self.0.lock() {
            state.busy = false;
        }
    }
}

impl WindowsDownloadsReview {
    fn begin_operation(&self, clear_session: bool) -> Result<BusyGuard<'_>, String> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "下载目录审查状态锁已损坏。".to_owned())?;
        if state.busy {
            return Err("下载目录审查正忙，请稍后重试。".to_owned());
        }
        state.busy = true;
        if clear_session {
            state.session = None;
        }
        drop(state);
        Ok(BusyGuard(&self.state))
    }
}

impl DownloadsReviewProvider for WindowsDownloadsReview {
    fn scan(&self, cancellation: &CancellationToken) -> Result<DownloadsScanResult, String> {
        let _busy = self.begin_operation(true)?;
        let root = downloads_directory()?;
        let (result, session) = scan_download_directory(&root, cancellation)?;
        if downloads_directory()? != root {
            return Err("下载目录在扫描期间发生变化，请重新扫描。".to_owned());
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| "下载目录审查状态锁已损坏。".to_owned())?;
        state.session = Some(session);
        Ok(result)
    }

    fn trash_selected(
        &self,
        scan_id: &str,
        ids: &[String],
        confirmation: &str,
    ) -> Result<DownloadsTrashResult, String> {
        validate_download_trash_request(scan_id, ids, confirmation)?;
        let _busy = self.begin_operation(false)?;
        let mut result = DownloadsTrashResult::default();
        let session = self
            .state
            .lock()
            .map_err(|_| "下载目录审查状态锁已损坏。".to_owned())?
            .session
            .clone()
            .ok_or_else(|| "下载扫描已过期，请重新扫描。".to_owned())?;
        let exclusions = load_kudu_exclusions()?;
        if session.id != scan_id || !root_is_unchanged(&session.root, &session.root_identity)? {
            return Ok(DownloadsTrashResult {
                skipped_ids: ids.to_vec(),
                ..DownloadsTrashResult::default()
            });
        }
        let mut seen = std::collections::HashSet::new();
        let mut recovery_directory: Option<(PathBuf, FileIdentity)> = None;
        for id in ids {
            if !seen.insert(id) {
                continue;
            }
            let Some(record) = session.files.get(id) else {
                result.skipped_ids.push(id.clone());
                continue;
            };
            if !root_is_unchanged(&session.root, &session.root_identity)?
                || !file_is_unchanged(record)
                || is_excluded_path(&record.path, &exclusions)
            {
                result.skipped_ids.push(id.clone());
                continue;
            }
            if recovery_directory.is_none() {
                let path = create_recovery_directory(&session.root)?;
                let identity = directory_identity(&path)?;
                recovery_directory = Some((path, identity));
            }
            let (recovery_path, recovery_identity) = recovery_directory
                .as_ref()
                .expect("recovery directory created");
            let claimed = recovery_path.join(
                record
                    .path
                    .file_name()
                    .ok_or_else(|| "下载文件名无效。".to_owned())?,
            );
            if std::fs::rename(&record.path, &claimed).is_err() {
                result.skipped_ids.push(id.clone());
                continue;
            }
            let moved_identity = FileIdentity::from_path(&claimed, true).ok();
            let expected_file = moved_identity
                .as_ref()
                .is_some_and(|identity| record.identity.matches_after_move(identity));
            let stage_unchanged = root_is_unchanged(&session.root, &session.root_identity)
                .unwrap_or(false)
                && directory_identity_matches(recovery_path, recovery_identity).unwrap_or(false)
                && canonical_path_matches(recovery_path)
                && FileIdentity::from_path(&claimed, true)
                    .map(|identity| record.identity.matches_after_move(&identity))
                    .unwrap_or(false);
            if !expected_file || !stage_unchanged {
                preserve_or_restore(
                    &claimed,
                    &record.path,
                    expected_file && stage_unchanged,
                    &mut result,
                );
                result.skipped_ids.push(id.clone());
                continue;
            }
            match move_to_recycle_bin(&claimed) {
                Ok(()) => {
                    result.trashed_ids.push(id.clone());
                    if let Ok(mut state) = self.state.lock() {
                        if let Some(active) = state.session.as_mut() {
                            if active.id == scan_id {
                                active.files.remove(id);
                            }
                        }
                    }
                }
                Err(_) => {
                    let can_restore = root_is_unchanged(&session.root, &session.root_identity)
                        .unwrap_or(false)
                        && directory_identity_matches(recovery_path, recovery_identity)
                            .unwrap_or(false)
                        && canonical_path_matches(recovery_path)
                        && FileIdentity::from_path(&claimed, true)
                            .map(|identity| record.identity.matches_after_move(&identity))
                            .unwrap_or(false);
                    preserve_or_restore(&claimed, &record.path, can_restore, &mut result);
                    result.skipped_ids.push(id.clone());
                }
            }
        }
        if let Some((path, identity)) = recovery_directory {
            if directory_identity_matches(&path, &identity).unwrap_or(false) {
                let _ = std::fs::remove_dir(path);
            }
        }
        Ok(result)
    }

    fn reveal(&self, scan_id: &str, id: &str) -> Result<(), String> {
        let session = self
            .state
            .lock()
            .map_err(|_| "下载目录审查状态锁已损坏。".to_owned())?
            .session
            .clone()
            .ok_or_else(|| "下载扫描已过期，请重新扫描。".to_owned())?;
        let record = session
            .files
            .get(id)
            .ok_or_else(|| "所选下载文件已不在当前扫描结果中。".to_owned())?;
        let exclusions = load_kudu_exclusions()?;
        if session.id != scan_id
            || !root_is_unchanged(&session.root, &session.root_identity)?
            || !file_is_unchanged(record)
            || is_excluded_path(&record.path, &exclusions)
        {
            return Err("下载文件已发生变化，请重新扫描。".to_owned());
        }
        open_download_location(&record.path)
    }
}

fn scan_download_directory(
    root: &Path,
    cancellation: &CancellationToken,
) -> Result<(DownloadsScanResult, DownloadSession), String> {
    let root_identity = directory_identity(root)?;
    let exclusions = load_kudu_exclusions()?;
    if is_excluded_path(root, &exclusions) {
        return Err("下载目录已在 Kudu 设置中排除。".to_owned());
    }
    let session_id = OperationId::new().to_string();
    let started = Instant::now();
    let entries = std::fs::read_dir(root).map_err(|error| format!("读取下载目录失败：{error}"))?;
    let mut files = HashMap::new();
    let mut visible = Vec::new();
    let mut skipped = 0;
    let mut limited = false;

    for (index, item) in entries.enumerate() {
        if cancellation.is_cancelled() {
            return Err("下载目录扫描已取消。".to_owned());
        }
        if index >= MAX_SCAN_ENTRIES || started.elapsed() >= MAX_SCAN_DURATION {
            limited = true;
            break;
        }
        let entry = match item {
            Ok(entry) => entry,
            Err(_) => {
                skipped += 1;
                continue;
            }
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_incomplete_download(&name) {
            skipped += 1;
            continue;
        }
        let path = entry.path();
        if is_excluded_path(&path, &exclusions) {
            skipped += 1;
            continue;
        }
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(_) => {
                skipped += 1;
                continue;
            }
        };
        if !metadata.is_file() || is_reparse_point(&metadata) {
            skipped += 1;
            continue;
        }
        let identity = match FileIdentity::from_path(&path, true) {
            Ok(identity) if identity.volume == root_identity.volume => identity,
            _ => {
                skipped += 1;
                continue;
            }
        };
        if !canonical_path_matches(&path) {
            skipped += 1;
            continue;
        }
        let modified_unix_ms = metadata
            .modified()
            .ok()
            .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis().min(u64::MAX as u128) as u64)
            .unwrap_or_default();
        let id = format!("{session_id}-{index:x}");
        visible.push(DownloadEntry {
            id: id.clone(),
            name,
            size: identity.size,
            modified_unix_ms,
            kind: classify_download(&entry.file_name().to_string_lossy()),
        });
        files.insert(id, DownloadRecord { path, identity });
    }

    if !directory_identity_matches(root, &root_identity)? {
        return Err("下载目录在扫描期间发生变化，请重新扫描。".to_owned());
    }
    let result = DownloadsScanResult {
        scan_id: session_id.clone(),
        directory: root.to_string_lossy().into_owned(),
        files: visible,
        skipped,
        limited,
    };
    let session = DownloadSession {
        id: session_id,
        root: root.to_path_buf(),
        root_identity,
        files,
    };
    Ok((result, session))
}

pub(crate) fn load_kudu_exclusions() -> Result<Vec<String>, String> {
    match load_kudu_config_content()? {
        Some(content) => parse_kudu_exclusions(&content),
        None => Ok(Vec::new()),
    }
}

pub fn kudu_native_cleanup_allowed() -> Result<bool, String> {
    Ok(load_kudu_exclusions()?.is_empty())
}

pub(crate) fn load_kudu_skip_recent_minutes() -> Result<u64, String> {
    let Some(content) = load_kudu_config_content()? else {
        return Ok(60);
    };
    parse_kudu_skip_recent_minutes(&content)
}

fn parse_kudu_skip_recent_minutes(content: &[u8]) -> Result<u64, String> {
    let parsed: serde_json::Value =
        serde_json::from_slice(content).map_err(|error| format!("Kudu 设置 JSON 无效：{error}"))?;
    let Some(cleaner) = parsed
        .get("settings")
        .and_then(|settings| settings.get("cleaner"))
    else {
        return Ok(60);
    };
    let Some(minutes) = cleaner.get("skipRecentMinutes") else {
        return Ok(60);
    };
    let minutes = minutes
        .as_f64()
        .filter(|value| value.is_finite())
        .ok_or_else(|| "Kudu 设置 cleaner.skipRecentMinutes 必须是有限数字。".to_owned())?;
    Ok(minutes.max(0.0).min(u64::MAX as f64) as u64)
}

pub(crate) fn load_kudu_show_notification_on_complete() -> Result<bool, String> {
    match load_kudu_config_content()? {
        Some(content) => parse_kudu_show_notification_on_complete(&content),
        None => Ok(true),
    }
}

pub fn load_kudu_close_browsers_before_clean() -> Result<bool, String> {
    match load_kudu_config_content()? {
        Some(content) => parse_kudu_close_browsers_before_clean(&content),
        None => Ok(false),
    }
}

fn load_kudu_config_content() -> Result<Option<Vec<u8>>, String> {
    let app_data = std::env::var_os("APPDATA")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .filter(|path| !path.is_empty())
                .map(PathBuf::from)
                .map(|profile| profile.join("AppData").join("Roaming"))
        });
    let Some(app_data) = app_data else {
        return Ok(None);
    };
    for product_dir in ["Kudu", "Kudu-Dev"] {
        let path = app_data.join(product_dir).join("config.json");
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("读取 Kudu 设置状态失败：{error}")),
        };
        if !metadata.is_file()
            || is_reparse_point(&metadata)
            || metadata.len() > MAX_KUDU_SETTINGS_BYTES
        {
            return Err("Kudu 设置文件不是受支持的普通文件或超过 1 MiB。".to_owned());
        }
        let content =
            std::fs::read(&path).map_err(|error| format!("读取 Kudu 设置失败：{error}"))?;
        if content.len() as u64 > MAX_KUDU_SETTINGS_BYTES {
            return Err("Kudu 设置文件超过 1 MiB。".to_owned());
        }
        return Ok(Some(content));
    }
    Ok(None)
}

fn parse_kudu_exclusions(content: &[u8]) -> Result<Vec<String>, String> {
    let parsed: serde_json::Value =
        serde_json::from_slice(content).map_err(|error| format!("Kudu 设置 JSON 无效：{error}"))?;
    if !parsed.is_object() {
        return Err("Kudu 设置 JSON 顶层必须是对象。".to_owned());
    }
    let Some(settings) = parsed.get("settings") else {
        return Ok(Vec::new());
    };
    if !settings.is_object() {
        return Err("Kudu 设置 JSON 的 settings 字段必须是对象。".to_owned());
    }
    let Some(exclusions) = settings.get("exclusions") else {
        return Ok(Vec::new());
    };
    let entries = exclusions
        .as_array()
        .ok_or_else(|| "Kudu 设置 exclusions 必须是字符串数组。".to_owned())?;
    let mut expanded = Vec::with_capacity(entries.len().saturating_mul(2));
    for entry in entries {
        let value = entry
            .as_str()
            .ok_or_else(|| "Kudu 设置 exclusions 包含非字符串项目。".to_owned())?;
        if value.trim().is_empty() {
            return Err("Kudu 设置 exclusions 包含空路径。".to_owned());
        }
        expanded.push(value.to_owned());
        if !value.starts_with("*.") {
            let path = PathBuf::from(value);
            if path.is_absolute() {
                if let Some(canonical) = resolve_exclusion_longest_prefix(&path) {
                    expanded.push(canonical);
                }
            }
        }
    }
    Ok(expanded)
}

fn parse_kudu_show_notification_on_complete(content: &[u8]) -> Result<bool, String> {
    let parsed: serde_json::Value =
        serde_json::from_slice(content).map_err(|error| format!("Kudu 设置 JSON 无效：{error}"))?;
    if !parsed.is_object() {
        return Err("Kudu 设置 JSON 顶层必须是对象。".to_owned());
    }
    let Some(settings) = parsed.get("settings") else {
        return Ok(true);
    };
    if !settings.is_object() {
        return Err("Kudu 设置 JSON 的 settings 字段必须是对象。".to_owned());
    }
    settings
        .get("showNotificationOnComplete")
        .map_or(Ok(true), |value| {
            value
                .as_bool()
                .ok_or_else(|| "Kudu 设置 showNotificationOnComplete 必须是布尔值。".to_owned())
        })
}

fn parse_kudu_close_browsers_before_clean(content: &[u8]) -> Result<bool, String> {
    let parsed: serde_json::Value =
        serde_json::from_slice(content).map_err(|error| format!("Kudu 设置 JSON 无效：{error}"))?;
    if !parsed.is_object() {
        return Err("Kudu 设置 JSON 顶层必须是对象。".to_owned());
    }
    let Some(settings) = parsed.get("settings") else {
        return Ok(false);
    };
    if !settings.is_object() {
        return Err("Kudu 设置 JSON 的 settings 字段必须是对象。".to_owned());
    }
    let Some(cleaner) = settings.get("cleaner") else {
        return Ok(false);
    };
    if !cleaner.is_object() {
        return Err("Kudu 设置 cleaner 字段必须是对象。".to_owned());
    }
    cleaner
        .get("closeBrowsersBeforeClean")
        .map_or(Ok(false), |value| {
            value.as_bool().ok_or_else(|| {
                "Kudu 设置 cleaner.closeBrowsersBeforeClean 必须是布尔值。".to_owned()
            })
        })
}

fn resolve_exclusion_longest_prefix(path: &Path) -> Option<String> {
    let mut current = path.to_path_buf();
    let mut missing = Vec::new();
    loop {
        if let Ok(real) = std::fs::canonicalize(&current) {
            let mut resolved = real;
            for part in missing.iter().rev() {
                resolved.push(part);
            }
            return Some(normalize_windows_path(&resolved));
        }
        let name = current.file_name()?.to_os_string();
        missing.push(name);
        let parent = current.parent()?;
        if parent == current {
            return None;
        }
        current = parent.to_path_buf();
    }
}

pub(crate) fn is_excluded_path(path: &Path, exclusions: &[String]) -> bool {
    let candidate = normalize_windows_path(path).to_lowercase();
    exclusions.iter().any(|exclusion| {
        let pattern = exclusion.replace('/', "\\").to_lowercase();
        if pattern.starts_with("*.") {
            candidate.ends_with(&pattern[1..])
        } else {
            let root = pattern.trim_end_matches(['\\', '/']);
            candidate == root || candidate.starts_with(&format!("{root}\\"))
        }
    })
}

fn downloads_directory() -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        use windows::Win32::System::Com::CoTaskMemFree;
        use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath};
        let path = unsafe { SHGetKnownFolderPath(&FOLDERID_Downloads, Default::default(), None) }
            .map_err(|error| format!("无法读取 Windows 下载目录：{error}"))?;
        let directory_text = unsafe { path.to_string() };
        unsafe { CoTaskMemFree(Some(path.0.cast())) };
        let directory =
            PathBuf::from(directory_text.map_err(|error| format!("解析下载目录失败：{error}"))?);
        let canonical = std::fs::canonicalize(&directory)
            .map_err(|error| format!("解析下载目录失败：{error}"))?;
        super::portable_migration::ensure_no_reparse_ancestors(&canonical)?;
        Ok(PathBuf::from(normalize_windows_path(&canonical)))
    }
    #[cfg(not(windows))]
    {
        Err("Kudu 下载目录审查目前仅支持 Windows。".to_owned())
    }
}

pub(crate) fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
}

fn directory_identity(path: &Path) -> Result<FileIdentity, String> {
    let metadata = std::fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if !metadata.is_dir() || is_reparse_point(&metadata) {
        return Err("Windows 下载目录不是普通目录。".to_owned());
    }
    let identity = FileIdentity::from_path(path, false)?;
    Ok(identity)
}

fn root_is_unchanged(root: &Path, expected: &FileIdentity) -> Result<bool, String> {
    if downloads_directory()?.as_path() != root {
        return Ok(false);
    }
    directory_identity_matches(root, expected)
}

fn directory_identity_matches(root: &Path, expected: &FileIdentity) -> Result<bool, String> {
    match std::fs::symlink_metadata(root) {
        Ok(metadata) if metadata.is_dir() && !is_reparse_point(&metadata) => {}
        _ => return Ok(false),
    }
    let current = FileIdentity::from_path(root, false)?;
    Ok(expected.volume == current.volume
        && expected.index == current.index
        && expected.created == current.created)
}

fn file_is_unchanged(record: &DownloadRecord) -> bool {
    let Ok(metadata) = std::fs::symlink_metadata(&record.path) else {
        return false;
    };
    if !metadata.is_file() || is_reparse_point(&metadata) {
        return false;
    }
    FileIdentity::from_path(&record.path, true)
        .map(|identity| record.identity == identity)
        .unwrap_or(false)
        && canonical_path_matches(&record.path)
}

fn canonical_path_matches(path: &Path) -> bool {
    std::fs::canonicalize(path)
        .ok()
        .map(|canonical| {
            normalize_windows_path(&canonical).eq_ignore_ascii_case(&normalize_windows_path(path))
        })
        .unwrap_or(false)
}

fn normalize_windows_path(path: &Path) -> String {
    let value = path.to_string_lossy().replace('/', "\\");
    if let Some(unc) = value.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(drive) = value.strip_prefix(r"\\?\") {
        drive.to_owned()
    } else {
        value
    }
}

fn create_recovery_directory(root: &Path) -> Result<PathBuf, String> {
    let path = root.join(format!("Kudu Downloads Recovery-{}", OperationId::new()));
    std::fs::create_dir(&path).map_err(|error| format!("创建下载恢复暂存目录失败：{error}"))?;
    Ok(path)
}

fn preserve_or_restore(
    claimed: &Path,
    original: &Path,
    allow_restore: bool,
    result: &mut DownloadsTrashResult,
) {
    if !claimed.exists() {
        return;
    }
    if allow_restore
        && std::fs::hard_link(claimed, original).is_ok()
        && std::fs::remove_file(claimed).is_ok()
    {
        return;
    }
    result
        .recovery_paths
        .push(claimed.to_string_lossy().into_owned());
}

fn move_to_recycle_bin(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::{
        SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE,
        SHFILEOPSTRUCTW,
    };
    let mut from = path.as_os_str().encode_wide().collect::<Vec<_>>();
    from.extend([0, 0]);
    let mut operation = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR::from_raw(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16,
        ..Default::default()
    };
    let status = unsafe { SHFileOperationW(&mut operation) };
    if status == 0 && !operation.fAnyOperationsAborted.as_bool() {
        return match std::fs::symlink_metadata(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!("检查回收站暂存文件失败：{error}")),
            Ok(_) => Err("Windows 回收站操作结束，但暂存文件仍存在。".to_owned()),
        };
    }
    if status != 0 || operation.fAnyOperationsAborted.as_bool() {
        return Err(format!("Windows 回收站操作失败（{status}）。"));
    }
    Err("Windows 回收站操作未完成。".to_owned())
}

pub(crate) fn open_download_location(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let explorer = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("explorer.exe");
    let file = explorer
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let parent = path
        .parent()
        .ok_or_else(|| "下载文件目录无效。".to_owned())?;
    let args = format!("/select,\"{}\"", path.display())
        .encode_utf16()
        .chain([0])
        .collect::<Vec<_>>();
    let working_directory = parent
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let result = unsafe {
        ShellExecuteW(
            None,
            PCWSTR::null(),
            PCWSTR::from_raw(file.as_ptr()),
            PCWSTR::from_raw(args.as_ptr()),
            PCWSTR::from_raw(working_directory.as_ptr()),
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        return Err(format!(
            "无法打开下载文件位置（ShellExecuteW {}）。",
            result.0
        ));
    }
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::{
        create_recovery_directory, file_is_unchanged, is_excluded_path, normalize_windows_path,
        parse_kudu_exclusions, parse_kudu_show_notification_on_complete,
        resolve_exclusion_longest_prefix, scan_download_directory, DownloadRecord, FileIdentity,
    };
    use app_core::cancellation::CancellationToken;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root() -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "AntiDefender-DownloadsReview-{}-{nonce}",
            std::process::id()
        ))
    }

    #[test]
    fn stable_file_identity_rejects_hard_links_and_detects_content_changes() {
        let root = temp_root();
        std::fs::create_dir_all(&root).expect("create test root");
        let file = root.join("download.zip");
        std::fs::write(&file, "original").expect("write test file");
        let metadata = std::fs::symlink_metadata(&file).expect("read metadata");
        let identity = FileIdentity::from_path(&file, true).expect("read file identity");
        let record = DownloadRecord {
            path: file.clone(),
            identity,
        };
        assert!(file_is_unchanged(&record));
        std::fs::write(&file, "changed size").expect("change test file");
        assert!(!file_is_unchanged(&record));
        std::fs::write(&file, "original").expect("restore file bytes");
        let hard_link = root.join("second-name.zip");
        std::fs::hard_link(&file, &hard_link).expect("create same-volume hard link");
        assert!(FileIdentity::from_path(&file, true).is_err());
        assert_eq!(metadata.len(), 8);
        std::fs::remove_dir_all(&root).expect("remove test root");
    }

    #[test]
    fn recovery_directory_is_created_inside_the_download_root() {
        let root = temp_root();
        std::fs::create_dir_all(&root).expect("create test root");
        let recovery = create_recovery_directory(&root).expect("create recovery directory");
        assert_eq!(recovery.parent(), Some(root.as_path()));
        assert!(recovery.is_dir());
        std::fs::remove_dir_all(&root).expect("remove test root");
    }

    #[test]
    fn scan_lists_only_top_level_stable_regular_files() {
        let root = temp_root();
        std::fs::create_dir_all(&root).expect("create test root");
        for name in [
            "setup.msi",
            "archive.zip",
            "notes.pdf",
            ".private",
            "file.crdownload",
        ] {
            std::fs::write(root.join(name), "download").expect("write test file");
        }
        let nested = root.join("nested");
        std::fs::create_dir(&nested).expect("create nested directory");
        std::fs::write(nested.join("nested.zip"), "nested").expect("write nested file");
        std::fs::write(root.join("hardlink.zip"), "linked").expect("write link source");
        std::fs::hard_link(root.join("hardlink.zip"), root.join("hardlink-copy.zip"))
            .expect("create hard links");

        let (result, session) = scan_download_directory(&root, &CancellationToken::default())
            .expect("scan download directory");
        let names = result
            .files
            .iter()
            .map(|file| file.name.as_str())
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(
            names,
            std::collections::HashSet::from(["setup.msi", "archive.zip", "notes.pdf"])
        );
        assert_eq!(result.skipped, 5);
        assert_eq!(result.files.len(), session.files.len());
        assert!(result
            .files
            .iter()
            .any(|file| file.kind.as_str() == "installer"));
        assert!(result
            .files
            .iter()
            .any(|file| file.kind.as_str() == "archive"));
        std::fs::remove_dir_all(&root).expect("remove test root");
    }

    #[test]
    fn cancelled_download_scan_discards_partial_session() {
        let root = temp_root();
        std::fs::create_dir_all(&root).expect("create test root");
        std::fs::write(root.join("file.zip"), "download").expect("write test file");
        let cancellation = CancellationToken::default();
        cancellation.cancel();
        assert!(scan_download_directory(&root, &cancellation).is_err());
        std::fs::remove_dir_all(&root).expect("remove test root");
    }

    #[test]
    fn normalizes_extended_drive_and_unc_paths_for_identity_comparison() {
        assert_eq!(
            normalize_windows_path(std::path::Path::new(r"\\?\C:\Users\test\Downloads")),
            r"C:\Users\test\Downloads"
        );
        assert_eq!(
            normalize_windows_path(std::path::Path::new(r"\\?\UNC\server\share\Downloads")),
            r"\\server\share\Downloads"
        );
    }

    #[test]
    fn imports_legacy_kudu_exclusions_and_rejects_malformed_values() {
        let exclusions =
            parse_kudu_exclusions(br#"{"settings":{"exclusions":["relative\\keep", "*.tmp"]}}"#)
                .expect("parse Kudu settings");
        assert_eq!(exclusions.len(), 2);
        assert!(exclusions[0].contains("keep"));
        assert_eq!(exclusions[1], "*.tmp");
        assert!(parse_kudu_exclusions(br#"{"settings":{"exclusions":[123]}}"#).is_err());
        assert!(parse_kudu_exclusions(br#"{"settings":{"exclusions":"*.tmp"}}"#).is_err());
        assert!(parse_kudu_exclusions(b"[]").is_err());
    }

    #[test]
    fn reads_legacy_kudu_completion_notification_preference() {
        assert!(!parse_kudu_show_notification_on_complete(
            br#"{"settings":{"showNotificationOnComplete":false}}"#
        )
        .expect("read disabled notification setting"));
        assert!(parse_kudu_show_notification_on_complete(
            br#"{"settings":{"showNotificationOnComplete":true}}"#
        )
        .expect("read enabled notification setting"));
        assert!(
            parse_kudu_show_notification_on_complete(br#"{"settings":{}}"#)
                .expect("default notification setting")
        );
        assert!(parse_kudu_show_notification_on_complete(
            br#"{"settings":{"showNotificationOnComplete":"false"}}"#
        )
        .is_err());
    }

    #[test]
    fn reads_legacy_kudu_browser_close_preference_and_defaults_off() {
        assert!(super::parse_kudu_close_browsers_before_clean(
            br#"{"settings":{"cleaner":{"closeBrowsersBeforeClean":true}}}"#
        )
        .unwrap());
        assert!(!super::parse_kudu_close_browsers_before_clean(
            br#"{"settings":{"cleaner":{"closeBrowsersBeforeClean":false}}}"#
        )
        .unwrap());
        assert!(!super::parse_kudu_close_browsers_before_clean(br#"{"settings":{}}"#).unwrap());
        assert!(super::parse_kudu_close_browsers_before_clean(
            br#"{"settings":{"cleaner":{"closeBrowsersBeforeClean":"true"}}}"#
        )
        .is_err());
    }

    #[test]
    fn reads_legacy_recent_file_protection_setting_and_defaults() {
        assert_eq!(
            super::parse_kudu_skip_recent_minutes(
                br#"{"settings":{"cleaner":{"skipRecentMinutes":15}}}"#
            )
            .unwrap(),
            15
        );
        assert_eq!(
            super::parse_kudu_skip_recent_minutes(br#"{"settings":{"cleaner":{}}}"#).unwrap(),
            60
        );
        assert_eq!(
            super::parse_kudu_skip_recent_minutes(
                br#"{"settings":{"cleaner":{"skipRecentMinutes":-4}}}"#
            )
            .unwrap(),
            0
        );
        assert!(super::parse_kudu_skip_recent_minutes(
            br#"{"settings":{"cleaner":{"skipRecentMinutes":"60"}}}"#
        )
        .is_err());
    }

    #[test]
    fn resolves_kudu_exclusions_with_missing_children_from_existing_prefix() {
        let root = temp_root();
        std::fs::create_dir_all(&root).expect("create test root");
        let requested = root.join("future").join("nested");
        let existing = std::fs::canonicalize(&root).expect("canonicalize test root");
        let expected = normalize_windows_path(&existing.join("future").join("nested"));

        assert_eq!(resolve_exclusion_longest_prefix(&requested), Some(expected));
        std::fs::remove_dir_all(&root).expect("remove test root");
    }

    #[test]
    fn exclusions_match_extension_and_path_prefix_boundaries() {
        let exclusions = vec![
            r"C:\Users\Test\Downloads\private".to_owned(),
            "*.tmp".to_owned(),
        ];
        assert!(is_excluded_path(
            std::path::Path::new(r"C:\Users\Test\Downloads\private\item.zip"),
            &exclusions
        ));
        assert!(!is_excluded_path(
            std::path::Path::new(r"C:\Users\Test\Downloads\private-old\item.zip"),
            &exclusions
        ));
        assert!(is_excluded_path(
            std::path::Path::new(r"C:\Users\Test\Downloads\partial.TMP"),
            &exclusions
        ));
    }
}
