use app_core::cancellation::CancellationToken;
use app_core::ccleaner_download_organizer::{
    classify_download, download_suggestion, sort_download_candidates,
    validate_download_delete_request, CCleanerDownloadOrganizerProvider, DownloadCandidate,
    DownloadDeleteMode, DownloadDeleteProgress, DownloadDeleteResult, DownloadItemKind,
    DownloadScanIssue, DownloadScanOptions, DownloadScanProgress, DownloadScanResult,
    DownloadSortOrder,
};
use app_core::operation_id::OperationId;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

const MAX_SCAN_ERROR_SAMPLES: usize = 8;

#[derive(Clone, Debug, Eq, PartialEq)]
struct FileIdentity {
    volume: u32,
    index: u64,
    links: u32,
    size: u64,
    modified: u64,
    created: u64,
}

impl FileIdentity {
    fn from_path(path: &Path, reject_hard_links: bool) -> Result<Self, String> {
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
        // Opening an identity handle prevents a selected path from being trusted on name alone.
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
        .map_err(|error| format!("打开放入清理复核的文件失败：{error}"))?;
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

    fn same_directory(&self, other: &Self) -> bool {
        self.volume == other.volume && self.index == other.index && self.created == other.created
    }
}

#[derive(Clone, Debug)]
struct RootRecord {
    path: PathBuf,
    identity: FileIdentity,
}

#[derive(Clone, Debug)]
struct DownloadRecord {
    root: String,
    path: PathBuf,
    identity: FileIdentity,
    kind: DownloadItemKind,
}

#[derive(Clone, Debug)]
struct DownloadSession {
    id: String,
    roots: HashMap<String, RootRecord>,
    files: HashMap<String, DownloadRecord>,
}

#[derive(Default)]
struct State {
    busy: bool,
    session: Option<DownloadSession>,
}

struct BusyGuard<'a>(&'a Mutex<State>);

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut state) = self.0.lock() {
            state.busy = false;
        }
    }
}

#[derive(Default)]
pub struct WindowsCCleanerDownloadOrganizer {
    state: Mutex<State>,
}

impl WindowsCCleanerDownloadOrganizer {
    fn begin(&self, clear_session: bool) -> Result<BusyGuard<'_>, String> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "下载整理状态锁已损坏。".to_owned())?;
        if state.busy {
            return Err("下载整理正在运行，请稍后重试。".to_owned());
        }
        state.busy = true;
        if clear_session {
            state.session = None;
        }
        drop(state);
        Ok(BusyGuard(&self.state))
    }
}

impl CCleanerDownloadOrganizerProvider for WindowsCCleanerDownloadOrganizer {
    fn default_roots(&self) -> Vec<String> {
        default_download_roots()
            .into_iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect()
    }

    fn scan(
        &self,
        root_texts: &[String],
        options: &DownloadScanOptions,
        cancellation: &CancellationToken,
        progress: &dyn Fn(DownloadScanProgress),
    ) -> Result<DownloadScanResult, String> {
        let _busy = self.begin(true)?;
        let roots = resolve_roots(root_texts);
        if roots.is_empty() {
            return Ok(empty_scan_result(
                "未找到下载目录，请手动选择目录".to_owned(),
            ));
        }

        let scan_id = OperationId::new().to_string();
        let mut session_roots = HashMap::new();
        let mut session_files = HashMap::new();
        let mut result_roots = Vec::new();
        let mut candidates = Vec::new();
        let mut errors = Vec::new();
        let mut errors_truncated = 0;
        let mut scanned_entries = 0;
        let mut skipped_entries = 0;
        let mut next_id = 0usize;
        let min_size = options.min_size_bytes;
        let min_age = options.min_age_days;

        for root in roots {
            if cancellation.is_cancelled() {
                break;
            }
            let root_key = normalize_windows_path(&root).to_lowercase();
            let root_identity = match directory_identity(&root) {
                Ok(identity) => identity,
                Err(error) => {
                    push_error(
                        &mut errors,
                        &mut errors_truncated,
                        DownloadScanIssue {
                            path: root.to_string_lossy().into_owned(),
                            message: error,
                        },
                    );
                    continue;
                }
            };
            let display_root = root.to_string_lossy().into_owned();
            let mut candidates_for_root = Vec::new();
            let entries = match std::fs::read_dir(&root) {
                Ok(entries) => entries,
                Err(error) => {
                    push_error(
                        &mut errors,
                        &mut errors_truncated,
                        DownloadScanIssue {
                            path: display_root,
                            message: format!("读取下载目录失败：{error}"),
                        },
                    );
                    continue;
                }
            };
            let mut entries = entries
                .filter_map(|entry| match entry {
                    Ok(entry) => Some(entry),
                    Err(error) => {
                        push_error(
                            &mut errors,
                            &mut errors_truncated,
                            DownloadScanIssue {
                                path: root.to_string_lossy().into_owned(),
                                message: format!("读取目录项失败：{error}"),
                            },
                        );
                        skipped_entries += 1;
                        None
                    }
                })
                .collect::<Vec<_>>();
            entries.sort_by_key(|entry| entry.file_name().to_string_lossy().to_lowercase());

            for entry in entries {
                if cancellation.is_cancelled() {
                    break;
                }
                scanned_entries += 1;
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                let metadata = match std::fs::symlink_metadata(&path) {
                    Ok(metadata) => metadata,
                    Err(error) => {
                        push_error(
                            &mut errors,
                            &mut errors_truncated,
                            DownloadScanIssue {
                                path: path.to_string_lossy().into_owned(),
                                message: error.to_string(),
                            },
                        );
                        skipped_entries += 1;
                        report_progress(progress, &display_root, scanned_entries, candidates.len());
                        continue;
                    }
                };
                let kind = if metadata.is_dir() {
                    DownloadItemKind::Directory
                } else if metadata.is_file() {
                    DownloadItemKind::File
                } else {
                    skipped_entries += 1;
                    report_progress(progress, &display_root, scanned_entries, candidates.len());
                    continue;
                };
                if (kind == DownloadItemKind::Directory && !options.include_directories)
                    || is_reparse_point(&metadata)
                {
                    skipped_entries += 1;
                    report_progress(progress, &display_root, scanned_entries, candidates.len());
                    continue;
                }
                let modified = metadata
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map(|duration| duration.as_secs())
                    .unwrap_or_default();
                let age_days = current_age_days(modified);
                if min_age > 0 && age_days < min_age {
                    skipped_entries += 1;
                    report_progress(progress, &display_root, scanned_entries, candidates.len());
                    continue;
                }
                let size = match kind {
                    DownloadItemKind::File => metadata.len(),
                    DownloadItemKind::Directory => directory_size(&path, cancellation),
                };
                if cancellation.is_cancelled() {
                    break;
                }
                if size < min_size {
                    skipped_entries += 1;
                    report_progress(progress, &display_root, scanned_entries, candidates.len());
                    continue;
                }
                let identity = match FileIdentity::from_path(&path, true) {
                    Ok(identity) if identity.volume == root_identity.volume => identity,
                    Ok(_) => {
                        skipped_entries += 1;
                        report_progress(progress, &display_root, scanned_entries, candidates.len());
                        continue;
                    }
                    Err(error) => {
                        push_error(
                            &mut errors,
                            &mut errors_truncated,
                            DownloadScanIssue {
                                path: path.to_string_lossy().into_owned(),
                                message: error,
                            },
                        );
                        skipped_entries += 1;
                        report_progress(progress, &display_root, scanned_entries, candidates.len());
                        continue;
                    }
                };
                if !canonical_path_matches(&path) {
                    skipped_entries += 1;
                    report_progress(progress, &display_root, scanned_entries, candidates.len());
                    continue;
                }
                let category = classify_download(&name, kind);
                let id = format!("{scan_id}-{next_id:x}");
                next_id += 1;
                let candidate = DownloadCandidate {
                    id: id.clone(),
                    root: display_root.clone(),
                    name: name.clone(),
                    path: path.to_string_lossy().into_owned(),
                    size_bytes: size,
                    modified_unix_secs: modified,
                    modified_text: format_modified_time(modified),
                    age_days,
                    kind,
                    category,
                    suggestion: download_suggestion(category, kind, size, age_days),
                };
                session_files.insert(
                    id,
                    DownloadRecord {
                        root: root_key.clone(),
                        path,
                        identity,
                        kind,
                    },
                );
                candidates_for_root.push(candidate);
                report_progress(
                    progress,
                    &display_root,
                    scanned_entries,
                    candidates.len() + candidates_for_root.len(),
                );
            }
            if !directory_identity_matches(&root, &root_identity)? {
                return Err("下载目录在扫描期间发生变化，请重新扫描。".to_owned());
            }
            session_roots.insert(
                root_key,
                RootRecord {
                    path: root.clone(),
                    identity: root_identity,
                },
            );
            result_roots.push(root.to_string_lossy().into_owned());
            candidates.extend(candidates_for_root);
        }

        sort_download_candidates(&mut candidates, DownloadSortOrder::Recommended);
        let limited = options.limit > 0 && candidates.len() > options.limit;
        if limited {
            candidates.truncate(options.limit);
            let retained = candidates
                .iter()
                .map(|candidate| candidate.id.as_str())
                .collect::<HashSet<_>>();
            session_files.retain(|id, _| retained.contains(id.as_str()));
        }
        let total_bytes = candidates
            .iter()
            .map(|candidate| candidate.size_bytes)
            .fold(0u64, u64::saturating_add);
        let cancelled = cancellation.is_cancelled();
        let message = if cancelled {
            format!("已取消，已列出 {} 个候选项", candidates.len())
        } else {
            format!(
                "已列出 {} 个下载候选项，合计约 {}",
                candidates.len(),
                human_size(total_bytes)
            )
        };
        let result = DownloadScanResult {
            scan_id: scan_id.clone(),
            roots: result_roots,
            candidates,
            scanned_entries,
            skipped_entries,
            total_bytes,
            errors,
            errors_truncated,
            limited,
            cancelled,
            message,
        };
        let mut state = self
            .state
            .lock()
            .map_err(|_| "下载整理状态锁已损坏。".to_owned())?;
        state.session = Some(DownloadSession {
            id: scan_id,
            roots: session_roots,
            files: session_files,
        });
        drop(state);
        report_progress(
            progress,
            "",
            result.scanned_entries,
            result.candidates.len(),
        );
        Ok(result)
    }

    fn delete_selected(
        &self,
        scan_id: &str,
        ids: &[String],
        mode: DownloadDeleteMode,
        confirmation: &str,
        cancellation: &CancellationToken,
        progress: &dyn Fn(DownloadDeleteProgress),
    ) -> Result<DownloadDeleteResult, String> {
        validate_download_delete_request(scan_id, ids, mode, confirmation)?;
        let _busy = self.begin(false)?;
        let session = self
            .state
            .lock()
            .map_err(|_| "下载整理状态锁已损坏。".to_owned())?
            .session
            .clone()
            .ok_or_else(|| "下载扫描已过期，请重新扫描。".to_owned())?;
        if session.id != scan_id {
            return Err("下载扫描已过期，请重新扫描。".to_owned());
        }
        let mut result = DownloadDeleteResult::default();
        for (index, id) in ids.iter().enumerate() {
            if cancellation.is_cancelled() {
                result.cancelled = true;
                break;
            }
            let Some(record) = session.files.get(id) else {
                result
                    .failed
                    .push((id.clone(), "候选不属于当前扫描会话。".to_owned()));
                continue;
            };
            let Some(root) = session.roots.get(&record.root) else {
                result
                    .failed
                    .push((id.clone(), "下载目录不属于当前扫描会话。".to_owned()));
                continue;
            };
            if !root_is_unchanged(root)
                || !is_direct_child(&record.path, &root.path)
                || !file_is_unchanged(record)
                || is_protected_system_path(&record.path)
            {
                result.failed.push((
                    id.clone(),
                    "文件身份、扫描范围或系统安全规则已变化。".to_owned(),
                ));
                continue;
            }
            progress(DownloadDeleteProgress {
                completed: index,
                total: ids.len(),
                current_path: record.path.to_string_lossy().into_owned(),
            });
            let operation = match mode {
                DownloadDeleteMode::Recycle => recycle_selected(record, root),
                DownloadDeleteMode::Permanent => permanently_delete_selected(record, root),
            };
            match operation {
                Ok(()) => {
                    match mode {
                        DownloadDeleteMode::Recycle => result.recycled_ids.push(id.clone()),
                        DownloadDeleteMode::Permanent => {
                            result.permanently_deleted_ids.push(id.clone())
                        }
                    }
                    if let Ok(mut state) = self.state.lock() {
                        if let Some(active) = state.session.as_mut() {
                            if active.id == scan_id {
                                active.files.remove(id);
                            }
                        }
                    }
                }
                Err(error) => result.failed.push((id.clone(), error)),
            }
        }
        result.cancelled |= cancellation.is_cancelled();
        progress(DownloadDeleteProgress {
            completed: result.recycled_ids.len()
                + result.permanently_deleted_ids.len()
                + result.failed.len(),
            total: ids.len(),
            current_path: String::new(),
        });
        Ok(result)
    }

    fn reveal(&self, scan_id: &str, id: &str) -> Result<(), String> {
        let session = self
            .state
            .lock()
            .map_err(|_| "下载整理状态锁已损坏。".to_owned())?
            .session
            .clone()
            .ok_or_else(|| "下载扫描已过期，请重新扫描。".to_owned())?;
        let record = session
            .files
            .get(id)
            .ok_or_else(|| "所选下载项已不在当前扫描结果中。".to_owned())?;
        let root = session
            .roots
            .get(&record.root)
            .ok_or_else(|| "下载目录不属于当前扫描会话。".to_owned())?;
        if session.id != scan_id
            || !root_is_unchanged(root)
            || !is_direct_child(&record.path, &root.path)
            || !file_is_unchanged(record)
        {
            return Err("下载项已发生变化，请重新扫描。".to_owned());
        }
        open_download_location(&record.path)
    }
}

fn resolve_roots(root_texts: &[String]) -> Vec<PathBuf> {
    let mut candidates = root_texts
        .iter()
        .map(|text| normalize_root_text(text))
        .filter(|text| !text.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .collect::<Vec<_>>();
    if candidates.is_empty() {
        candidates = default_download_roots();
    }
    let mut roots = Vec::new();
    let mut seen = HashSet::new();
    for candidate in candidates {
        let Ok(canonical) = std::fs::canonicalize(candidate) else {
            continue;
        };
        let key = normalize_windows_path(&canonical).to_lowercase();
        if seen.insert(key) {
            roots.push(canonical);
        }
    }
    roots
}

fn normalize_root_text(value: &str) -> String {
    let raw = value
        .split_once(" |")
        .map(|(path, _)| path)
        .unwrap_or(value)
        .trim()
        .trim_matches(['"', '\'']);
    let mut expanded = String::with_capacity(raw.len());
    let mut remaining = raw;
    while let Some(start) = remaining.find('%') {
        expanded.push_str(&remaining[..start]);
        let after_start = &remaining[start + 1..];
        let Some(end) = after_start.find('%') else {
            expanded.push_str(&remaining[start..]);
            remaining = "";
            break;
        };
        let name = &after_start[..end];
        if name.is_empty() {
            expanded.push('%');
        } else if let Some(variable) = std::env::var_os(name) {
            expanded.push_str(&variable.to_string_lossy());
        } else {
            expanded.push_str(&remaining[start..start + end + 2]);
        }
        remaining = &after_start[end + 1..];
    }
    expanded.push_str(remaining);
    expanded.replace('/', "\\")
}

fn default_download_roots() -> Vec<PathBuf> {
    let Some(profile) = std::env::var_os("USERPROFILE") else {
        return Vec::new();
    };
    let profile = PathBuf::from(profile);
    let candidates = [
        profile.join("Downloads"),
        profile.join("下载"),
        profile.join("OneDrive").join("Downloads"),
        profile.join("OneDrive").join("下载"),
    ];
    let mut roots = Vec::new();
    let mut seen = HashSet::new();
    for candidate in candidates {
        if !candidate.is_dir() {
            continue;
        }
        let canonical = std::fs::canonicalize(&candidate).unwrap_or(candidate);
        if seen.insert(normalize_windows_path(&canonical).to_lowercase()) {
            roots.push(canonical);
        }
    }
    roots
}

fn directory_identity(path: &Path) -> Result<FileIdentity, String> {
    let metadata = std::fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if !metadata.is_dir() || is_reparse_point(&metadata) {
        return Err("下载路径不是普通目录。".to_owned());
    }
    FileIdentity::from_path(path, false)
}

fn root_is_unchanged(root: &RootRecord) -> bool {
    directory_identity(&root.path)
        .map(|current| root.identity.same_directory(&current))
        .unwrap_or(false)
}

fn directory_identity_matches(path: &Path, expected: &FileIdentity) -> Result<bool, String> {
    let current = directory_identity(path)?;
    Ok(expected.same_directory(&current))
}

fn file_is_unchanged(record: &DownloadRecord) -> bool {
    let Ok(metadata) = std::fs::symlink_metadata(&record.path) else {
        return false;
    };
    let kind_matches = match record.kind {
        DownloadItemKind::File => metadata.is_file(),
        DownloadItemKind::Directory => metadata.is_dir(),
    };
    kind_matches
        && !is_reparse_point(&metadata)
        && FileIdentity::from_path(&record.path, true)
            .map(|identity| identity == record.identity)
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

fn is_direct_child(path: &Path, root: &Path) -> bool {
    path.parent()
        .map(|parent| {
            normalize_windows_path(parent).eq_ignore_ascii_case(&normalize_windows_path(root))
        })
        .unwrap_or(false)
}

fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
}

fn directory_size(path: &Path, cancellation: &CancellationToken) -> u64 {
    let mut stack = vec![path.to_path_buf()];
    let mut total = 0u64;
    while let Some(directory) = stack.pop() {
        if cancellation.is_cancelled() {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        for item in entries {
            if cancellation.is_cancelled() {
                break;
            }
            let Ok(item) = item else {
                continue;
            };
            let Ok(metadata) = std::fs::symlink_metadata(item.path()) else {
                continue;
            };
            if is_reparse_point(&metadata) {
                continue;
            }
            if metadata.is_dir() {
                stack.push(item.path());
            } else if metadata.is_file() {
                total = total.saturating_add(metadata.len());
            }
        }
    }
    total
}

fn current_age_days(modified_unix_secs: u64) -> u32 {
    let now = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    now.saturating_sub(modified_unix_secs)
        .checked_div(86_400)
        .unwrap_or_default()
        .min(u64::from(u32::MAX)) as u32
}

fn format_modified_time(unix_secs: u64) -> String {
    let ticks = unix_secs
        .saturating_mul(10_000_000)
        .saturating_add(116_444_736_000_000_000);
    let file_time = NativeFileTime {
        low: ticks as u32,
        high: (ticks >> 32) as u32,
    };
    let mut local_time = NativeFileTime::default();
    let mut system_time = NativeSystemTime::default();
    // Use Windows local-time conversion to match the frozen UI's localtime display.
    let local_ok = unsafe { FileTimeToLocalFileTime(&file_time, &mut local_time) };
    let system_ok =
        local_ok != 0 && unsafe { FileTimeToSystemTime(&local_time, &mut system_time) } != 0;
    if system_ok {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            system_time.year,
            system_time.month,
            system_time.day,
            system_time.hour,
            system_time.minute
        )
    } else {
        "-".to_owned()
    }
}

#[repr(C)]
#[derive(Default)]
struct NativeFileTime {
    low: u32,
    high: u32,
}

#[repr(C)]
#[derive(Default)]
struct NativeSystemTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[link(name = "kernel32")]
extern "system" {
    fn FileTimeToLocalFileTime(file_time: *const NativeFileTime, local: *mut NativeFileTime)
        -> i32;
    fn FileTimeToSystemTime(
        file_time: *const NativeFileTime,
        system_time: *mut NativeSystemTime,
    ) -> i32;
}

fn recycle_selected(record: &DownloadRecord, root: &RootRecord) -> Result<(), String> {
    let parent = record
        .path
        .parent()
        .ok_or_else(|| "下载项没有有效的父目录。".to_owned())?;
    let claimed = parent.join(format!(".AntiDefender-Download-{}", OperationId::new()));
    std::fs::rename(&record.path, &claimed).map_err(|error| format!("暂存下载项失败：{error}"))?;
    let expected = FileIdentity::from_path(&claimed, true)
        .map(|identity| identity == record.identity)
        .unwrap_or(false);
    let safe = expected
        && root_is_unchanged(root)
        && canonical_path_matches(&claimed)
        && !is_protected_system_path(&claimed);
    if !safe {
        return restore_claimed(
            &claimed,
            &record.path,
            &record.identity,
            "暂存后下载项身份发生变化。",
        );
    }
    match move_to_recycle_bin(&claimed) {
        Ok(()) => Ok(()),
        Err(error) => restore_claimed(&claimed, &record.path, &record.identity, &error),
    }
}

fn restore_claimed(
    claimed: &Path,
    original: &Path,
    expected_identity: &FileIdentity,
    reason: &str,
) -> Result<(), String> {
    let claimed_matches = FileIdentity::from_path(claimed, true)
        .map(|identity| identity == *expected_identity)
        .unwrap_or(false);
    if !claimed_matches {
        return Err(format!(
            "{reason} 暂存路径身份无法验证，文件保留在：{}",
            claimed.display()
        ));
    }
    if std::fs::symlink_metadata(original).is_ok() {
        return Err(format!(
            "{reason} 原路径已被占用，文件保留在：{}",
            claimed.display()
        ));
    }
    std::fs::rename(claimed, original).map_err(|error| {
        format!(
            "{reason} 自动恢复失败（{error}），请检查：{}",
            claimed.display()
        )
    })?;
    Err(format!("{reason} 已恢复原下载项。"))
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
            Err(error) => Err(format!("检查回收站操作结果失败：{error}")),
            Ok(_) => Err("Windows 回收站操作结束，但暂存项仍存在。".to_owned()),
        };
    }
    Err(format!(
        "移入 Windows 回收站失败（ShellFileOperation={status}）。"
    ))
}

fn open_download_location(path: &Path) -> Result<(), String> {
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
        .ok_or_else(|| "下载项目没有有效的父目录。".to_owned())?;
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
            "无法打开下载项目位置（ShellExecuteW {}）。",
            result.0
        ));
    }
    Ok(())
}

fn permanently_delete_selected(record: &DownloadRecord, root: &RootRecord) -> Result<(), String> {
    if !root_is_unchanged(root)
        || !file_is_unchanged(record)
        || is_protected_system_path(&record.path)
    {
        return Err("永久删除前文件身份或系统安全规则发生变化。".to_owned());
    }
    match record.kind {
        DownloadItemKind::File => remove_file_readonly(&record.path),
        DownloadItemKind::Directory => remove_directory_tree(&record.path),
    }
}

fn remove_file_readonly(path: &Path) -> Result<(), String> {
    let was_readonly = std::fs::metadata(path)
        .map_err(|error| format!("读取文件权限失败：{error}"))?
        .permissions();
    let was_readonly = was_readonly.readonly();
    if was_readonly {
        set_readonly_attribute(path, false)?;
    }
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) => {
            if was_readonly {
                let _ = set_readonly_attribute(path, true);
            }
            Err(format!("永久删除文件失败：{error}"))
        }
    }
}

fn remove_directory_tree(path: &Path) -> Result<(), String> {
    let metadata =
        std::fs::symlink_metadata(path).map_err(|error| format!("读取待删除目录失败：{error}"))?;
    if !metadata.is_dir() || is_reparse_point(&metadata) {
        return Err("待删除目录已变成重解析点或其他文件类型。".to_owned());
    }
    let entries =
        std::fs::read_dir(path).map_err(|error| format!("读取待删除目录失败：{error}"))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("读取待删除目录项失败：{error}"))?;
        let child = entry.path();
        let metadata = std::fs::symlink_metadata(&child)
            .map_err(|error| format!("复核待删除目录项失败：{error}"))?;
        if is_reparse_point(&metadata) {
            return Err(format!(
                "目录包含重解析点，已停止永久删除：{}",
                child.display()
            ));
        }
        if metadata.is_dir() {
            remove_directory_tree(&child)?;
        } else if metadata.is_file() {
            remove_file_readonly(&child)?;
        } else {
            return Err(format!(
                "目录包含不支持的项目，已停止删除：{}",
                child.display()
            ));
        }
    }
    let was_readonly = std::fs::metadata(path)
        .map_err(|error| format!("读取目录权限失败：{error}"))?
        .permissions();
    let was_readonly = was_readonly.readonly();
    if was_readonly {
        set_readonly_attribute(path, false)?;
    }
    match std::fs::remove_dir(path) {
        Ok(()) => Ok(()),
        Err(error) => {
            if was_readonly {
                let _ = set_readonly_attribute(path, true);
            }
            Err(format!("永久删除目录失败：{error}"))
        }
    }
}

fn set_readonly_attribute(path: &Path, readonly: bool) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        GetFileAttributesW, SetFileAttributesW, FILE_ATTRIBUTE_READONLY, FILE_FLAGS_AND_ATTRIBUTES,
        INVALID_FILE_ATTRIBUTES,
    };

    let wide = path
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let path_wide = PCWSTR::from_raw(wide.as_ptr());
    let attributes = unsafe { GetFileAttributesW(path_wide) };
    if attributes == INVALID_FILE_ATTRIBUTES {
        return Err(format!(
            "读取 Windows 文件属性失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    let attributes = if readonly {
        attributes | FILE_ATTRIBUTE_READONLY.0
    } else {
        attributes & !FILE_ATTRIBUTE_READONLY.0
    };
    let updated = unsafe { SetFileAttributesW(path_wide, FILE_FLAGS_AND_ATTRIBUTES(attributes)) };
    if !updated.as_bool() {
        return Err(format!(
            "更新 Windows 文件属性失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}

fn is_protected_system_path(path: &Path) -> bool {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        let Ok(current) = std::env::current_dir() else {
            return true;
        };
        current.join(path)
    };
    let normalized = normalize_windows_path(&absolute).to_lowercase();
    let canonical = std::fs::canonicalize(path)
        .ok()
        .map(|resolved| normalize_windows_path(&resolved).to_lowercase());
    let candidates = canonical
        .as_deref()
        .map(|resolved| [normalized.as_str(), resolved])
        .unwrap_or([normalized.as_str(), normalized.as_str()]);

    let system_root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let program_data = std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    let program_files = std::env::var_os("ProgramFiles")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    let program_files_x86 = std::env::var_os("ProgramFiles(x86)")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)"));
    let exact_roots = [
        std::env::var_os("USERPROFILE").map(PathBuf::from),
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from),
        std::env::var_os("PUBLIC").map(PathBuf::from),
        std::env::var_os("SystemDrive")
            .map(|drive| PathBuf::from(format!("{}\\Users", drive.to_string_lossy()))),
        std::env::var_os("SystemDrive")
            .map(|drive| PathBuf::from(format!("{}\\$Recycle.Bin", drive.to_string_lossy()))),
    ];
    let descendant_roots = [
        system_root.clone(),
        program_data.clone(),
        program_files,
        program_files_x86,
    ];
    if is_drive_root(&normalized) || is_unc_share_root(&normalized) {
        return true;
    }
    candidates.iter().any(|candidate| {
        exact_roots
            .iter()
            .flatten()
            .any(|root| candidate.eq_ignore_ascii_case(&normalize_windows_path(root)))
            || is_recycle_bin_root(candidate)
            || (descendant_roots
                .iter()
                .any(|root| path_is_same_or_child(candidate, root))
                && !is_vetted_cleanup_target(candidate, &system_root, &program_data))
    })
}

fn path_is_same_or_child(candidate: &str, root: &Path) -> bool {
    let root = normalize_windows_path(root).to_lowercase();
    candidate == root.as_str()
        || candidate.starts_with(&format!("{}\\", root.trim_end_matches('\\')))
}

fn is_vetted_cleanup_target(candidate: &str, system_root: &Path, program_data: &Path) -> bool {
    let join = |root: &Path, parts: &[&str]| {
        parts
            .iter()
            .fold(root.to_path_buf(), |path, part| path.join(*part))
    };
    let approved_directories = [
        system_root.join("Temp"),
        system_root.join("Prefetch"),
        join(system_root, &["Logs", "CBS"]),
        join(system_root, &["Logs", "DISM"]),
        system_root.join("LiveKernelReports"),
        join(
            system_root,
            &[
                "System32",
                "config",
                "systemprofile",
                "AppData",
                "Local",
                "Microsoft",
                "Windows",
                "WER",
            ],
        ),
        system_root.join("Minidump"),
        join(system_root, &["SoftwareDistribution", "Download"]),
        join(
            system_root,
            &["SoftwareDistribution", "DeliveryOptimization"],
        ),
        join(program_data, &["NVIDIA Corporation", "NV_Cache"]),
    ];
    if approved_directories
        .iter()
        .any(|root| path_is_same_or_child(candidate, root))
    {
        return true;
    }
    candidate.eq_ignore_ascii_case(&normalize_windows_path(&system_root.join("MEMORY.DMP")))
}

fn is_recycle_bin_root(candidate: &str) -> bool {
    let Some((drive, tail)) = candidate.split_once(":\\") else {
        return false;
    };
    drive.len() == 1
        && drive.as_bytes()[0].is_ascii_alphabetic()
        && tail.eq_ignore_ascii_case("$Recycle.Bin")
}

fn is_drive_root(path: &str) -> bool {
    let trimmed = path.trim_end_matches('\\');
    trimmed.len() == 2 && trimmed.as_bytes().get(1) == Some(&b':')
}

fn is_unc_share_root(path: &str) -> bool {
    let Some(rest) = path.strip_prefix(r"\") else {
        return false;
    };
    let parts = rest
        .split('\\')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();
    parts.len() <= 2
}

fn normalize_windows_path(path: &Path) -> String {
    let value = path.to_string_lossy().replace('/', "\\");
    if let Some(unc) = value.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(drive) = value.strip_prefix(r"\\?\") {
        drive.to_owned()
    } else {
        value.trim_end_matches('\\').to_owned()
    }
}

fn empty_scan_result(message: String) -> DownloadScanResult {
    DownloadScanResult {
        scan_id: String::new(),
        roots: Vec::new(),
        candidates: Vec::new(),
        scanned_entries: 0,
        skipped_entries: 0,
        total_bytes: 0,
        errors: Vec::new(),
        errors_truncated: 0,
        limited: false,
        cancelled: false,
        message,
    }
}

fn push_error(
    errors: &mut Vec<DownloadScanIssue>,
    truncated: &mut usize,
    issue: DownloadScanIssue,
) {
    if errors.len() < MAX_SCAN_ERROR_SAMPLES {
        errors.push(issue);
    } else {
        *truncated = truncated.saturating_add(1);
    }
}

fn report_progress(
    progress: &dyn Fn(DownloadScanProgress),
    current_root: &str,
    scanned_entries: usize,
    candidates_found: usize,
) {
    progress(DownloadScanProgress {
        current_root: current_root.to_owned(),
        scanned_entries,
        candidates_found,
    });
}

fn human_size(bytes: u64) -> String {
    let mut size = bytes as f64;
    for unit in ["B", "KB", "MB", "GB", "TB"] {
        if size < 1024.0 || unit == "TB" {
            return format!("{size:.2} {unit}");
        }
        size /= 1024.0;
    }
    format!("{bytes} B")
}

#[cfg(all(test, windows))]
mod tests {
    use super::{is_protected_system_path, is_recycle_bin_root, WindowsCCleanerDownloadOrganizer};
    use app_core::cancellation::CancellationToken;
    use app_core::ccleaner_download_organizer::{
        CCleanerDownloadOrganizerProvider, DownloadCategory, DownloadDeleteMode,
        DownloadScanOptions, CCLEANER_DOWNLOAD_PERMANENT_CONFIRMATION,
    };
    use app_core::operation_id::OperationId;
    use std::path::PathBuf;

    struct TempDirectory(PathBuf);

    impl TempDirectory {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "AntiDefender-DownloadOrganizer-{}",
                OperationId::new()
            ));
            std::fs::create_dir_all(&path).expect("create synthetic test directory");
            Self(path)
        }
    }

    impl Drop for TempDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn scan_filters_to_selected_top_level_and_preserves_default_recommendation_order() {
        let temp = TempDirectory::new();
        std::fs::write(temp.0.join("notes.txt"), b"note").expect("write note");
        std::fs::write(temp.0.join("setup.exe"), b"installer").expect("write installer");
        std::fs::create_dir(temp.0.join("folder")).expect("create folder");
        std::fs::write(temp.0.join("folder").join("inside.pdf"), b"nested").expect("write nested");
        let provider = WindowsCCleanerDownloadOrganizer::default();
        let options = DownloadScanOptions {
            min_size_bytes: 0,
            min_age_days: 0,
            include_directories: true,
            limit: 500,
        };
        let result = provider
            .scan(
                &[temp.0.to_string_lossy().into_owned()],
                &options,
                &CancellationToken::default(),
                &|_| {},
            )
            .expect("scan synthetic fixture");
        let names = result
            .candidates
            .iter()
            .map(|candidate| candidate.name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(names.len(), 3);
        assert!(names.contains(&"notes.txt"));
        assert!(names.contains(&"setup.exe"));
        assert!(names.contains(&"folder"));
        assert!(!names.contains(&"inside.pdf"));
        assert_eq!(result.candidates[0].category, DownloadCategory::Installer);
        let folder = result
            .candidates
            .iter()
            .find(|candidate| candidate.name == "folder")
            .expect("find top-level synthetic directory");
        assert_eq!(folder.size_bytes, b"nested".len() as u64);
    }

    #[test]
    fn permanent_delete_requires_fresh_session_confirmation_and_removes_only_selected_test_file() {
        let temp = TempDirectory::new();
        let target = temp.0.join("remove-me.txt");
        std::fs::write(&target, b"synthetic data").expect("write synthetic target");
        let provider = WindowsCCleanerDownloadOrganizer::default();
        let scan = provider
            .scan(
                &[temp.0.to_string_lossy().into_owned()],
                &DownloadScanOptions {
                    min_size_bytes: 0,
                    ..DownloadScanOptions::default()
                },
                &CancellationToken::default(),
                &|_| {},
            )
            .expect("scan synthetic fixture");
        let candidate = scan
            .candidates
            .iter()
            .find(|candidate| candidate.name == "remove-me.txt")
            .expect("find synthetic target");
        let wrong = provider.delete_selected(
            &scan.scan_id,
            std::slice::from_ref(&candidate.id),
            DownloadDeleteMode::Permanent,
            "",
            &CancellationToken::default(),
            &|_| {},
        );
        assert!(wrong.is_err());
        assert!(target.exists());
        let result = provider
            .delete_selected(
                &scan.scan_id,
                std::slice::from_ref(&candidate.id),
                DownloadDeleteMode::Permanent,
                CCLEANER_DOWNLOAD_PERMANENT_CONFIRMATION,
                &CancellationToken::default(),
                &|_| {},
            )
            .expect("confirmed permanent delete in isolated temporary fixture");
        assert_eq!(
            result.permanently_deleted_ids.as_slice(),
            std::slice::from_ref(&candidate.id)
        );
        assert!(!target.exists());
    }

    #[test]
    fn selected_paths_under_protected_system_roots_are_denied() {
        if let Some(windows) = std::env::var_os("SystemRoot") {
            assert!(is_protected_system_path(
                &PathBuf::from(windows).join("system.ini")
            ));
        }
    }

    #[test]
    fn system_path_guard_preserves_only_the_frozen_vetted_cleanup_allowlist() {
        let system_root = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let program_data = std::env::var_os("ProgramData")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
        assert!(is_protected_system_path(&system_root.join("System32")));
        assert!(!is_protected_system_path(
            &system_root.join(r"Temp\sample.tmp")
        ));
        assert!(is_protected_system_path(
            &program_data.join(r"Vendor\state.dat")
        ));
        assert!(!is_protected_system_path(
            &program_data.join(r"NVIDIA Corporation\NV_Cache\sample.bin")
        ));
        assert!(is_recycle_bin_root(r"z:\$Recycle.Bin"));
        assert!(!is_recycle_bin_root(r"z:\$Recycle.Bin\S-1-5-21"));
    }
}
