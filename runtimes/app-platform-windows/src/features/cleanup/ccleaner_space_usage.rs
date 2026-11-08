use app_core::cancellation::CancellationToken;
use app_core::ccleaner_space_usage::{
    validate_space_delete_request, CCleanerSpaceUsageProvider, SpaceCandidate, SpaceDeleteMode,
    SpaceDeleteProgress, SpaceDeleteResult, SpaceItemKind, SpaceScanIssue, SpaceScanOptions,
    SpaceScanProgress, SpaceScanResult, CCLEANER_SPACE_MAX_RESULTS,
};
use app_core::operation_id::OperationId;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MAX_SCAN_ERRORS: usize = 8;
const MAX_SCAN_ENTRIES: usize = 250_000;
const MAX_DIRECTORY_DEPTH: usize = 128;
const MAX_DIRECTORY_DELETE_NODES: usize = 16_384;

#[derive(Clone, Debug, Eq, PartialEq)]
struct FileIdentity {
    volume: u32,
    index: u64,
    links: u32,
    size: u64,
    modified: u64,
    created: u64,
    attributes: u32,
}

impl FileIdentity {
    fn from_path(
        path: &Path,
        desired_access: u32,
        share_mode: windows::Win32::Storage::FileSystem::FILE_SHARE_MODE,
    ) -> Result<Self, String> {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        use windows::Win32::Storage::FileSystem::{
            CreateFileW, GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
            FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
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
                desired_access,
                share_mode,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                HANDLE::default(),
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
            return Err("路径指向重解析点。".to_owned());
        }
        let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
        if index == 0 {
            return Err("文件系统未提供可复核的文件 ID。".to_owned());
        }
        Ok(Self {
            volume: info.dwVolumeSerialNumber,
            index,
            links: info.nNumberOfLinks,
            size: (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow),
            modified: (u64::from(info.ftLastWriteTime.dwHighDateTime) << 32)
                | u64::from(info.ftLastWriteTime.dwLowDateTime),
            created: (u64::from(info.ftCreationTime.dwHighDateTime) << 32)
                | u64::from(info.ftCreationTime.dwLowDateTime),
            attributes: info.dwFileAttributes,
        })
    }

    fn from_information(
        info: &windows::Win32::Storage::FileSystem::BY_HANDLE_FILE_INFORMATION,
    ) -> Result<Self, String> {
        use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err("路径指向重解析点。".to_owned());
        }
        let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
        if index == 0 {
            return Err("文件系统未提供可复核的文件 ID。".to_owned());
        }
        Ok(Self {
            volume: info.dwVolumeSerialNumber,
            index,
            links: info.nNumberOfLinks,
            size: (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow),
            modified: (u64::from(info.ftLastWriteTime.dwHighDateTime) << 32)
                | u64::from(info.ftLastWriteTime.dwLowDateTime),
            created: (u64::from(info.ftCreationTime.dwHighDateTime) << 32)
                | u64::from(info.ftCreationTime.dwLowDateTime),
            attributes: info.dwFileAttributes,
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
struct CandidateRecord {
    root_key: String,
    path: PathBuf,
    identity: FileIdentity,
    kind: SpaceItemKind,
    tree_snapshot: Option<Vec<TreeEntryIdentity>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct TreeEntryIdentity {
    relative_path: PathBuf,
    identity: FileIdentity,
    kind: SpaceItemKind,
}

struct OwnedHandle(windows::Win32::Foundation::HANDLE);

impl OwnedHandle {
    fn close(mut self) -> Result<(), String> {
        use windows::Win32::Foundation::CloseHandle;
        let handle = std::mem::take(&mut self.0);
        if unsafe { CloseHandle(handle) }.as_bool() {
            Ok(())
        } else {
            Err(format!(
                "关闭文件身份句柄失败：{}",
                std::io::Error::last_os_error()
            ))
        }
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        use windows::Win32::Foundation::CloseHandle;
        if !self.0.is_invalid() {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

struct LockedTreeNode {
    path: PathBuf,
    handle: Option<OwnedHandle>,
}

struct LockedTree {
    _analysis_root_handle: OwnedHandle,
    nodes: Vec<LockedTreeNode>,
}

struct DeleteFailure {
    message: String,
    changed: bool,
}

impl DeleteFailure {
    fn before_change(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            changed: false,
        }
    }

    fn after_change(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            changed: true,
        }
    }
}

fn identity_for_handle(handle: windows::Win32::Foundation::HANDLE) -> Result<FileIdentity, String> {
    use windows::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    let read = unsafe { GetFileInformationByHandle(handle, &mut information) };
    if !read.as_bool() {
        return Err(format!(
            "读取文件身份失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    FileIdentity::from_information(&information)
}

fn open_locked_path(
    path: &Path,
    kind: SpaceItemKind,
    desired_access: u32,
    share_mode: windows::Win32::Storage::FileSystem::FILE_SHARE_MODE,
) -> Result<(OwnedHandle, FileIdentity), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_DIRECTORY, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, OPEN_EXISTING,
    };
    let wide = path
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let flags = FILE_FLAG_OPEN_REPARSE_POINT
        | if kind == SpaceItemKind::Directory {
            FILE_FLAG_BACKUP_SEMANTICS
        } else {
            Default::default()
        };
    let handle = unsafe {
        CreateFileW(
            PCWSTR::from_raw(wide.as_ptr()),
            desired_access,
            share_mode,
            None,
            OPEN_EXISTING,
            flags,
            HANDLE::default(),
        )
    }
    .map_err(|error| format!("按身份打开待处置项目失败：{}：{error}", path.display()))?;
    let handle = OwnedHandle(handle);
    let identity = identity_for_handle(handle.0)?;
    let actual_kind = if identity.attributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0 {
        SpaceItemKind::Directory
    } else {
        SpaceItemKind::File
    };
    if actual_kind != kind {
        return Err(format!("项目类型在复核期间发生变化：{}", path.display()));
    }
    Ok((handle, identity))
}

#[derive(Clone, Debug)]
struct ScanSession {
    id: String,
    roots: HashMap<String, RootRecord>,
    candidates: HashMap<String, CandidateRecord>,
}

#[derive(Default)]
struct State {
    busy: bool,
    session: Option<ScanSession>,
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
pub struct WindowsCCleanerSpaceUsageProvider {
    state: Mutex<State>,
}

impl WindowsCCleanerSpaceUsageProvider {
    fn begin(&self, clear_session: bool) -> Result<BusyGuard<'_>, String> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "空间占用状态锁已损坏。".to_owned())?;
        if state.busy {
            return Err("空间占用任务正在运行，请稍后重试。".to_owned());
        }
        state.busy = true;
        if clear_session {
            state.session = None;
        }
        drop(state);
        Ok(BusyGuard(&self.state))
    }

    fn remove_completed_candidate(&self, scan_id: &str, candidate_id: &str) {
        if let Ok(mut state) = self.state.lock() {
            if let Some(active) = state.session.as_mut() {
                if active.id == scan_id {
                    active.candidates.remove(candidate_id);
                }
            }
        }
    }
}

impl CCleanerSpaceUsageProvider for WindowsCCleanerSpaceUsageProvider {
    fn available_roots(&self) -> Vec<String> {
        available_drive_roots()
    }

    fn scan(
        &self,
        root_texts: &[String],
        options: &SpaceScanOptions,
        cancellation: &CancellationToken,
        progress: &dyn Fn(SpaceScanProgress),
    ) -> Result<SpaceScanResult, String> {
        let _busy = self.begin(true)?;
        let roots = resolve_roots(root_texts);
        if roots.is_empty() {
            return Ok(empty_scan_result(if root_texts.is_empty() {
                "请先选择磁盘或指定目录".to_owned()
            } else {
                "所选磁盘或目录不可访问".to_owned()
            }));
        }

        let scan_id = OperationId::new().to_string();
        let mut session_roots = HashMap::new();
        let mut session_candidates = HashMap::new();
        let mut result_roots = Vec::new();
        let mut candidates = Vec::new();
        let mut errors = Vec::new();
        let mut errors_truncated = 0usize;
        let mut scanned_entries = 0usize;
        let mut skipped_entries = 0usize;
        let mut limited = false;
        let mut next_id = 0usize;

        'roots: for root in roots {
            if cancellation.is_cancelled() {
                break;
            }
            let root_identity = match directory_identity(&root) {
                Ok(identity) => identity,
                Err(error) => {
                    push_error(
                        &mut errors,
                        &mut errors_truncated,
                        SpaceScanIssue {
                            path: root.to_string_lossy().into_owned(),
                            message: error,
                        },
                    );
                    continue;
                }
            };
            let root_key = normalize_windows_path(&root).to_lowercase();
            let root_text = root.to_string_lossy().into_owned();
            let entries = match std::fs::read_dir(&root) {
                Ok(entries) => entries,
                Err(error) => {
                    push_error(
                        &mut errors,
                        &mut errors_truncated,
                        SpaceScanIssue {
                            path: root_text.clone(),
                            message: format!("读取分析目录失败：{error}"),
                        },
                    );
                    continue;
                }
            };
            let mut root_total = 0u64;
            let mut pending = Vec::new();

            for entry_result in entries {
                if cancellation.is_cancelled() {
                    break 'roots;
                }
                if scanned_entries >= MAX_SCAN_ENTRIES {
                    limited = true;
                    break 'roots;
                }
                let entry = match entry_result {
                    Ok(entry) => entry,
                    Err(error) => {
                        skipped_entries += 1;
                        push_error(
                            &mut errors,
                            &mut errors_truncated,
                            SpaceScanIssue {
                                path: root_text.clone(),
                                message: format!("读取一级目录项失败：{error}"),
                            },
                        );
                        continue;
                    }
                };
                scanned_entries += 1;
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                let metadata = match std::fs::symlink_metadata(&path) {
                    Ok(metadata) => metadata,
                    Err(error) => {
                        skipped_entries += 1;
                        push_error(
                            &mut errors,
                            &mut errors_truncated,
                            SpaceScanIssue {
                                path: path.to_string_lossy().into_owned(),
                                message: format!("读取候选属性失败：{error}"),
                            },
                        );
                        report_progress(progress, &root_text, scanned_entries, candidates.len());
                        continue;
                    }
                };
                let kind = if metadata.is_dir() {
                    SpaceItemKind::Directory
                } else if metadata.is_file() {
                    SpaceItemKind::File
                } else {
                    skipped_entries += 1;
                    report_progress(progress, &root_text, scanned_entries, candidates.len());
                    continue;
                };
                if is_reparse_point(&metadata) {
                    skipped_entries += 1;
                    report_progress(progress, &root_text, scanned_entries, candidates.len());
                    continue;
                }

                let mut tree_safe = true;
                let mut tree_snapshot = None;
                let size = if kind == SpaceItemKind::File {
                    metadata.len()
                } else {
                    let mut measured = measure_directory(
                        &path,
                        root_identity.volume,
                        cancellation,
                        &mut scanned_entries,
                    );
                    root_total = root_total.saturating_add(measured.bytes);
                    tree_safe = measured.safe;
                    if measured.safe {
                        tree_snapshot = Some(std::mem::take(&mut measured.entries));
                    }
                    errors_truncated = errors_truncated.saturating_add(measured.issues_truncated);
                    for issue in measured.issues {
                        push_error(&mut errors, &mut errors_truncated, issue);
                    }
                    if measured.limited {
                        limited = true;
                    }
                    measured.bytes
                };
                if kind == SpaceItemKind::File {
                    root_total = root_total.saturating_add(size);
                }
                if size < options.min_size_bytes {
                    skipped_entries += 1;
                    report_progress(progress, &root_text, scanned_entries, candidates.len());
                    continue;
                }
                if candidates.len() + pending.len() >= CCLEANER_SPACE_MAX_RESULTS {
                    limited = true;
                    break 'roots;
                }
                let identity = match FileIdentity::from_path(
                    &path,
                    windows::Win32::Storage::FileSystem::FILE_READ_ATTRIBUTES.0,
                    windows::Win32::Storage::FileSystem::FILE_SHARE_READ
                        | windows::Win32::Storage::FileSystem::FILE_SHARE_WRITE
                        | windows::Win32::Storage::FileSystem::FILE_SHARE_DELETE,
                ) {
                    Ok(identity) if identity.volume == root_identity.volume => identity,
                    Ok(_) => {
                        skipped_entries += 1;
                        report_progress(progress, &root_text, scanned_entries, candidates.len());
                        continue;
                    }
                    Err(error) => {
                        skipped_entries += 1;
                        push_error(
                            &mut errors,
                            &mut errors_truncated,
                            SpaceScanIssue {
                                path: path.to_string_lossy().into_owned(),
                                message: error,
                            },
                        );
                        report_progress(progress, &root_text, scanned_entries, candidates.len());
                        continue;
                    }
                };
                let protected = is_protected_system_path(&path);
                let hard_linked_file = kind == SpaceItemKind::File && identity.links != 1;
                let read_only_item = identity.attributes
                    & windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_READONLY.0
                    != 0;
                let canonical_ok = canonical_path_matches(&path);
                let actionable = !protected
                    && !hard_linked_file
                    && !read_only_item
                    && canonical_ok
                    && match kind {
                        SpaceItemKind::File => tree_safe,
                        SpaceItemKind::Directory => tree_safe && tree_snapshot.is_some(),
                    };
                let action_block_reason = if protected {
                    "受保护的系统路径，禁止处置。".to_owned()
                } else if hard_linked_file {
                    "文件包含硬链接，禁止处置。".to_owned()
                } else if read_only_item {
                    "项目为只读属性；当前身份句柄操作不会自动改写属性，禁止处置。".to_owned()
                } else if !canonical_ok {
                    "路径解析结果与扫描路径不一致，禁止处置。".to_owned()
                } else if !tree_safe {
                    "目录树包含重解析点、硬链接、只读文件、不支持或无法读取的项目，或超过扫描深度/节点上限，禁止处置。".to_owned()
                } else {
                    String::new()
                };
                let id = format!("{scan_id}-{next_id:x}");
                next_id += 1;
                pending.push((
                    SpaceCandidate {
                        id: id.clone(),
                        root: root_text.clone(),
                        name,
                        path: path.to_string_lossy().into_owned(),
                        size_bytes: size,
                        root_total_bytes: 0,
                        percent_of_root: 0.0,
                        kind,
                        actionable,
                        action_block_reason,
                    },
                    CandidateRecord {
                        root_key: root_key.clone(),
                        path,
                        identity,
                        kind,
                        tree_snapshot,
                    },
                ));
                report_progress(
                    progress,
                    &root_text,
                    scanned_entries,
                    candidates.len() + pending.len(),
                );
            }

            if !directory_identity_matches(&root, &root_identity) {
                return Err("分析目录在扫描期间发生变化，请重新扫描。".to_owned());
            }
            for (mut candidate, record) in pending {
                candidate.root_total_bytes = root_total;
                candidate.percent_of_root = if root_total > 0 {
                    candidate.size_bytes as f64 * 100.0 / root_total as f64
                } else {
                    0.0
                };
                session_candidates.insert(candidate.id.clone(), record);
                candidates.push(candidate);
            }
            session_roots.insert(
                root_key,
                RootRecord {
                    path: root.clone(),
                    identity: root_identity,
                },
            );
            result_roots.push(root_text);
        }

        candidates.sort_by(|left, right| {
            right
                .size_bytes
                .cmp(&left.size_bytes)
                .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
        });
        let limit = if options.limit == 0 {
            CCLEANER_SPACE_MAX_RESULTS
        } else {
            options.limit.min(CCLEANER_SPACE_MAX_RESULTS)
        };
        if candidates.len() > limit {
            limited = true;
            candidates.truncate(limit);
        }
        let retained = candidates
            .iter()
            .map(|candidate| candidate.id.as_str())
            .collect::<HashSet<_>>();
        session_candidates.retain(|id, _| retained.contains(id.as_str()));
        let total_bytes = candidates
            .iter()
            .map(|candidate| candidate.size_bytes)
            .fold(0u64, u64::saturating_add);
        let cancelled = cancellation.is_cancelled();
        let message = if cancelled {
            format!("已取消，已列出 {} 个占用项", candidates.len())
        } else {
            format!(
                "已列出 {} 个占用项，当前列表合计约 {}",
                candidates.len(),
                human_size(total_bytes)
            )
        };
        let result = SpaceScanResult {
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
            .map_err(|_| "空间占用状态锁已损坏。".to_owned())?;
        state.session = Some(ScanSession {
            id: scan_id,
            roots: session_roots,
            candidates: session_candidates,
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
        mode: SpaceDeleteMode,
        confirmation: &str,
        cancellation: &CancellationToken,
        progress: &dyn Fn(SpaceDeleteProgress),
    ) -> Result<SpaceDeleteResult, String> {
        validate_space_delete_request(scan_id, ids, mode, confirmation)?;
        let _busy = self.begin(false)?;
        let session = self
            .state
            .lock()
            .map_err(|_| "空间占用状态锁已损坏。".to_owned())?
            .session
            .clone()
            .ok_or_else(|| "空间占用扫描已过期，请重新扫描。".to_owned())?;
        if session.id != scan_id {
            return Err("空间占用扫描已过期，请重新扫描。".to_owned());
        }
        let mut result = SpaceDeleteResult::default();
        for (index, id) in ids.iter().enumerate() {
            if cancellation.is_cancelled() {
                result.cancelled = true;
                break;
            }
            let Some(record) = session.candidates.get(id) else {
                result
                    .failed
                    .push((id.clone(), "候选不属于当前扫描会话。".to_owned()));
                continue;
            };
            let Some(root) = session.roots.get(&record.root_key) else {
                result
                    .failed
                    .push((id.clone(), "扫描根目录不属于当前会话。".to_owned()));
                continue;
            };
            progress(SpaceDeleteProgress {
                completed: index,
                total: ids.len(),
                current_path: record.path.to_string_lossy().into_owned(),
            });
            let operation = match mode {
                SpaceDeleteMode::Recycle => recycle_selected(record, root, cancellation),
                SpaceDeleteMode::Permanent => {
                    permanently_delete_selected(record, root, cancellation)
                }
            };
            match operation {
                Ok(()) => {
                    match mode {
                        SpaceDeleteMode::Recycle => result.recycled_ids.push(id.clone()),
                        SpaceDeleteMode::Permanent => {
                            result.permanently_deleted_ids.push(id.clone())
                        }
                    }
                    self.remove_completed_candidate(scan_id, id);
                }
                Err(failure) => {
                    if failure.changed {
                        result.partially_changed_ids.push(id.clone());
                        self.remove_completed_candidate(scan_id, id);
                    }
                    result.failed.push((id.clone(), failure.message));
                }
            }
        }
        result.cancelled |= cancellation.is_cancelled();
        progress(SpaceDeleteProgress {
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
            .map_err(|_| "空间占用状态锁已损坏。".to_owned())?
            .session
            .clone()
            .ok_or_else(|| "空间占用扫描已过期，请重新扫描。".to_owned())?;
        if session.id != scan_id {
            return Err("空间占用扫描已过期，请重新扫描。".to_owned());
        }
        let record = session
            .candidates
            .get(id)
            .ok_or_else(|| "空间占用候选不属于当前扫描。".to_owned())?;
        if !candidate_is_unchanged(record) {
            return Err("候选路径或身份已变化，请重新扫描。".to_owned());
        }
        std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", record.path.display()))
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("打开资源管理器失败：{error}"))
    }
}

struct MeasuredDirectory {
    bytes: u64,
    safe: bool,
    limited: bool,
    issues: Vec<SpaceScanIssue>,
    issues_truncated: usize,
    entries: Vec<TreeEntryIdentity>,
}

impl MeasuredDirectory {
    fn record_issue(&mut self, issue: SpaceScanIssue) {
        if self.issues.len() < MAX_SCAN_ERRORS {
            self.issues.push(issue);
        } else {
            self.issues_truncated = self.issues_truncated.saturating_add(1);
        }
    }
}

fn measure_directory(
    root: &Path,
    root_volume: u32,
    cancellation: &CancellationToken,
    scanned_entries: &mut usize,
) -> MeasuredDirectory {
    let mut result = MeasuredDirectory {
        bytes: 0,
        safe: true,
        limited: false,
        issues: Vec::new(),
        issues_truncated: 0,
        entries: Vec::new(),
    };
    let mut node_limit_reported = false;
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((directory, depth)) = stack.pop() {
        if cancellation.is_cancelled() {
            result.safe = false;
            break;
        }
        if depth >= MAX_DIRECTORY_DEPTH {
            result.safe = false;
            result.limited = true;
            result.record_issue(SpaceScanIssue {
                path: directory.to_string_lossy().into_owned(),
                message: "目录递归超过安全深度限制。".to_owned(),
            });
            continue;
        }
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) => {
                result.safe = false;
                result.record_issue(SpaceScanIssue {
                    path: directory.to_string_lossy().into_owned(),
                    message: format!("读取目录失败：{error}"),
                });
                continue;
            }
        };
        for entry in entries {
            if cancellation.is_cancelled() {
                result.safe = false;
                break;
            }
            if *scanned_entries >= MAX_SCAN_ENTRIES {
                result.safe = false;
                result.limited = true;
                return result;
            }
            *scanned_entries += 1;
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    result.safe = false;
                    result.record_issue(SpaceScanIssue {
                        path: directory.to_string_lossy().into_owned(),
                        message: format!("读取目录项失败：{error}"),
                    });
                    continue;
                }
            };
            let path = entry.path();
            let metadata = match std::fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) => {
                    result.safe = false;
                    result.record_issue(SpaceScanIssue {
                        path: path.to_string_lossy().into_owned(),
                        message: format!("读取子项属性失败：{error}"),
                    });
                    continue;
                }
            };
            if is_reparse_point(&metadata) {
                result.safe = false;
                result.record_issue(SpaceScanIssue {
                    path: path.to_string_lossy().into_owned(),
                    message: "目录包含重解析点，保留为只读候选。".to_owned(),
                });
                continue;
            }
            let kind = if metadata.is_dir() {
                SpaceItemKind::Directory
            } else if metadata.is_file() {
                SpaceItemKind::File
            } else {
                result.safe = false;
                result.record_issue(SpaceScanIssue {
                    path: path.to_string_lossy().into_owned(),
                    message: "目录包含不支持的文件类型。".to_owned(),
                });
                continue;
            };
            if result.entries.len() >= MAX_DIRECTORY_DELETE_NODES {
                result.safe = false;
                result.limited = true;
                if !node_limit_reported {
                    result.record_issue(SpaceScanIssue {
                        path: root.to_string_lossy().into_owned(),
                        message: format!(
                            "目录树超过 {} 个节点的安全处置上限，保留只读结果。",
                            MAX_DIRECTORY_DELETE_NODES
                        ),
                    });
                    node_limit_reported = true;
                }
                if kind == SpaceItemKind::File {
                    result.bytes = result.bytes.saturating_add(metadata.len());
                } else {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            let identity = match FileIdentity::from_path(
                &path,
                windows::Win32::Storage::FileSystem::FILE_READ_ATTRIBUTES.0,
                windows::Win32::Storage::FileSystem::FILE_SHARE_READ
                    | windows::Win32::Storage::FileSystem::FILE_SHARE_WRITE
                    | windows::Win32::Storage::FileSystem::FILE_SHARE_DELETE,
            ) {
                Ok(identity) if identity.volume == root_volume => identity,
                Ok(_) => {
                    result.safe = false;
                    result.record_issue(SpaceScanIssue {
                        path: path.to_string_lossy().into_owned(),
                        message: "目录树跨越卷边界，禁止处置。".to_owned(),
                    });
                    continue;
                }
                Err(error) => {
                    result.safe = false;
                    result.record_issue(SpaceScanIssue {
                        path: path.to_string_lossy().into_owned(),
                        message: error,
                    });
                    continue;
                }
            };
            if kind == SpaceItemKind::File {
                result.bytes = result.bytes.saturating_add(identity.size);
                if identity.links != 1 {
                    result.safe = false;
                    result.record_issue(SpaceScanIssue {
                        path: path.to_string_lossy().into_owned(),
                        message: "目录树包含硬链接，禁止递归处置。".to_owned(),
                    });
                }
                if identity.attributes
                    & windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_READONLY.0
                    != 0
                {
                    result.safe = false;
                    result.record_issue(SpaceScanIssue {
                        path: path.to_string_lossy().into_owned(),
                        message: "目录树包含只读项目；当前身份句柄操作不会自动改写属性。"
                            .to_owned(),
                    });
                }
            } else {
                stack.push((path.clone(), depth + 1));
            }
            let relative_path = match path.strip_prefix(root) {
                Ok(relative) if !relative.as_os_str().is_empty() => relative.to_path_buf(),
                _ => {
                    result.safe = false;
                    result.record_issue(SpaceScanIssue {
                        path: path.to_string_lossy().into_owned(),
                        message: "目录树项目不在候选目录之内。".to_owned(),
                    });
                    continue;
                }
            };
            result.entries.push(TreeEntryIdentity {
                relative_path,
                identity,
                kind,
            });
        }
    }
    result
}

fn resolve_roots(root_texts: &[String]) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut seen = HashSet::new();
    for text in root_texts {
        let path = PathBuf::from(text.trim());
        let Ok(metadata) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !metadata.is_dir() || is_reparse_point(&metadata) {
            continue;
        }
        let Ok(canonical) = std::fs::canonicalize(path) else {
            continue;
        };
        let key = normalize_windows_path(&canonical).to_lowercase();
        if seen.insert(key) {
            roots.push(canonical);
        }
    }
    roots
}

fn available_drive_roots() -> Vec<String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    use windows::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};
    let mask = unsafe { GetLogicalDrives() };
    (0..26)
        .filter(|index| mask & (1 << index) != 0)
        .filter_map(|index| {
            let root = format!("{}:\\\0", char::from(b'A' + index as u8));
            let wide = root.encode_utf16().collect::<Vec<_>>();
            let kind = unsafe { GetDriveTypeW(PCWSTR::from_raw(wide.as_ptr())) };
            (kind == DRIVE_FIXED || kind == DRIVE_REMOVABLE)
                .then(|| root.trim_end_matches('\0').to_owned())
        })
        .collect()
}

fn directory_identity(path: &Path) -> Result<FileIdentity, String> {
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| format!("读取分析目录属性失败：{error}"))?;
    if !metadata.is_dir() || is_reparse_point(&metadata) {
        return Err("分析根路径不是普通目录。".to_owned());
    }
    let identity = FileIdentity::from_path(
        path,
        windows::Win32::Storage::FileSystem::FILE_READ_ATTRIBUTES.0,
        windows::Win32::Storage::FileSystem::FILE_SHARE_READ
            | windows::Win32::Storage::FileSystem::FILE_SHARE_WRITE
            | windows::Win32::Storage::FileSystem::FILE_SHARE_DELETE,
    )?;
    if !canonical_path_matches(path) {
        return Err("分析目录解析路径与输入路径不一致。".to_owned());
    }
    Ok(identity)
}

fn directory_identity_matches(path: &Path, expected: &FileIdentity) -> bool {
    directory_identity(path)
        .map(|current| expected.same_directory(&current))
        .unwrap_or(false)
}

fn candidate_is_unchanged(record: &CandidateRecord) -> bool {
    let Ok(metadata) = std::fs::symlink_metadata(&record.path) else {
        return false;
    };
    let kind_matches = match record.kind {
        SpaceItemKind::File => metadata.is_file(),
        SpaceItemKind::Directory => metadata.is_dir(),
    };
    kind_matches
        && !is_reparse_point(&metadata)
        && FileIdentity::from_path(
            &record.path,
            windows::Win32::Storage::FileSystem::FILE_READ_ATTRIBUTES.0,
            windows::Win32::Storage::FileSystem::FILE_SHARE_READ
                | windows::Win32::Storage::FileSystem::FILE_SHARE_WRITE
                | windows::Win32::Storage::FileSystem::FILE_SHARE_DELETE,
        )
        .map(|identity| identity == record.identity)
        .unwrap_or(false)
        && canonical_path_matches(&record.path)
}

fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
}

fn is_direct_child(path: &Path, root: &Path) -> bool {
    path.parent()
        .map(|parent| {
            normalize_windows_path(parent).eq_ignore_ascii_case(&normalize_windows_path(root))
        })
        .unwrap_or(false)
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
        value.trim_end_matches('\\').to_owned()
    }
}

fn verify_operation_scope(record: &CandidateRecord, root: &RootRecord) -> Result<(), String> {
    if !directory_identity_matches(&root.path, &root.identity)
        || !is_direct_child(&record.path, &root.path)
        || !candidate_is_unchanged(record)
        || is_protected_system_path(&record.path)
        || reject_reparse_ancestors(&record.path).is_err()
    {
        return Err("处置前复核失败：扫描会话、路径、文件身份、属性或保护规则已变化。".to_owned());
    }
    if record.kind == SpaceItemKind::File && record.identity.links != 1 {
        return Err("文件包含硬链接，拒绝处置。".to_owned());
    }
    if record.identity.attributes & windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_READONLY.0
        != 0
    {
        return Err("项目为只读属性；当前身份句柄操作不会改写属性，拒绝处置。".to_owned());
    }
    if record.kind == SpaceItemKind::Directory && record.tree_snapshot.is_none() {
        return Err("目录树扫描不完整或包含不安全项目，拒绝递归处置。".to_owned());
    }
    Ok(())
}

type DeleteOutcome = Result<(), DeleteFailure>;

fn recycle_selected(
    record: &CandidateRecord,
    root: &RootRecord,
    cancellation: &CancellationToken,
) -> DeleteOutcome {
    verify_operation_scope(record, root).map_err(DeleteFailure::before_change)?;
    use windows::Win32::Storage::FileSystem::{
        DELETE, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    // Keep all checked handles open through the path-based Shell call. They do not close the
    // residual race, but preserve the validated objects and allow Shell's delete/rename access.
    let _verified_tree = if record.kind == SpaceItemKind::Directory {
        Some(
            lock_candidate_tree(record, root, share, cancellation)
                .map_err(DeleteFailure::before_change)?,
        )
    } else {
        None
    };
    let _verified_file = if record.kind == SpaceItemKind::File {
        let (handle, identity) = open_locked_path(
            &record.path,
            SpaceItemKind::File,
            DELETE.0 | FILE_READ_ATTRIBUTES.0,
            share,
        )
        .map_err(DeleteFailure::before_change)?;
        if identity != record.identity {
            return Err(DeleteFailure::before_change(
                "移入回收站前文件句柄身份已变化。",
            ));
        }
        Some(handle)
    } else {
        None
    };
    // SHFileOperation is path based. The complete tree and every identity are rechecked just
    // before invocation; Windows does not expose an identity-bound recycle-bin operation, so the
    // narrow path/tree replacement race remains and is disclosed in the panel.
    if !directory_identity_matches(&root.path, &root.identity)
        || !candidate_is_unchanged(record)
        || is_protected_system_path(&record.path)
        || reject_reparse_ancestors(&record.path).is_err()
    {
        return Err(DeleteFailure::before_change(
            "移入回收站前路径或身份复核失败，已停止该项处置。",
        ));
    }
    move_to_recycle_bin(&record.path)
}

fn permanently_delete_selected(
    record: &CandidateRecord,
    root: &RootRecord,
    cancellation: &CancellationToken,
) -> DeleteOutcome {
    verify_operation_scope(record, root).map_err(DeleteFailure::before_change)?;
    if record.kind == SpaceItemKind::Directory {
        delete_directory_by_verified_handles(record, root, cancellation)
    } else {
        delete_file_by_verified_handle(record)
    }
}

fn delete_file_by_verified_handle(record: &CandidateRecord) -> DeleteOutcome {
    use windows::Win32::Foundation::BOOLEAN;
    use windows::Win32::Storage::FileSystem::{
        FileDispositionInfo, SetFileInformationByHandle, DELETE, FILE_DISPOSITION_INFO,
        FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
    };
    let (handle, identity) = open_locked_path(
        &record.path,
        SpaceItemKind::File,
        DELETE.0 | FILE_READ_ATTRIBUTES.0,
        FILE_SHARE_READ,
    )
    .map_err(DeleteFailure::before_change)?;
    if identity != record.identity
        || !canonical_path_matches(&record.path)
        || is_protected_system_path(&record.path)
        || identity.attributes & windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_READONLY.0 != 0
    {
        return Err(DeleteFailure::before_change(
            "永久删除前文件身份、属性或保护规则已变化。",
        ));
    }
    let disposition = FILE_DISPOSITION_INFO {
        DeleteFile: BOOLEAN(1),
    };
    let deleted = unsafe {
        SetFileInformationByHandle(
            handle.0,
            FileDispositionInfo,
            &disposition as *const FILE_DISPOSITION_INFO as *const _,
            std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    }
    .as_bool();
    if !deleted {
        return Err(DeleteFailure::before_change(format!(
            "按文件身份标记永久删除失败：{}",
            windows::core::Error::from_win32()
        )));
    }
    if let Err(error) = handle.close() {
        return Err(DeleteFailure::after_change(format!(
            "文件已按身份标记删除，但关闭句柄失败：{error}"
        )));
    }
    verify_deleted_path_gone(&record.path)
}

fn delete_directory_by_verified_handles(
    record: &CandidateRecord,
    root: &RootRecord,
    cancellation: &CancellationToken,
) -> DeleteOutcome {
    use windows::Win32::Foundation::BOOLEAN;
    use windows::Win32::Storage::FileSystem::{
        FileDispositionInfo, SetFileInformationByHandle, FILE_DISPOSITION_INFO, FILE_SHARE_READ,
    };
    let mut tree = lock_candidate_tree(record, root, FILE_SHARE_READ, cancellation)
        .map_err(DeleteFailure::before_change)?;
    if cancellation.is_cancelled() {
        return Err(DeleteFailure::before_change("操作已在目录删除前取消。"));
    }
    let disposition = FILE_DISPOSITION_INFO {
        DeleteFile: BOOLEAN(1),
    };
    let mut changed = false;
    for index in (0..tree.nodes.len()).rev() {
        if cancellation.is_cancelled() {
            return Err(if changed {
                DeleteFailure::after_change(format!(
                    "目录已部分删除后取消；停止于 {}，请重新扫描。",
                    tree.nodes[index].path.display()
                ))
            } else {
                DeleteFailure::before_change("操作已在目录删除前取消。")
            });
        }
        let node = &mut tree.nodes[index];
        let handle = node
            .handle
            .as_ref()
            .expect("preflight keeps every node handle open");
        let deleted = unsafe {
            SetFileInformationByHandle(
                handle.0,
                FileDispositionInfo,
                &disposition as *const FILE_DISPOSITION_INFO as *const _,
                std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        }
        .as_bool();
        if !deleted {
            let failure = format!(
                "按身份删除目录树节点失败：{}：{}",
                node.path.display(),
                windows::core::Error::from_win32()
            );
            return Err(if changed {
                DeleteFailure::after_change(failure)
            } else {
                DeleteFailure::before_change(failure)
            });
        }
        changed = true;
        if let Some(handle) = node.handle.take() {
            if let Err(error) = handle.close() {
                return Err(DeleteFailure::after_change(format!(
                    "节点已按身份标记删除，但关闭句柄失败：{}：{error}",
                    node.path.display()
                )));
            }
        }
    }
    if let Err(failure) = verify_deleted_path_gone(&record.path) {
        return Err(DeleteFailure::after_change(failure.message));
    }
    Ok(())
}

fn verify_deleted_path_gone(path: &Path) -> DeleteOutcome {
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(DeleteFailure::after_change(format!(
            "已按身份标记删除，但复核源路径失败：{error}"
        ))),
        Ok(_) => Err(DeleteFailure::after_change(
            "已按身份标记删除，但源路径仍存在；可能有其他读取句柄延迟删除。请重新扫描。",
        )),
    }
}

fn lock_candidate_tree(
    record: &CandidateRecord,
    root: &RootRecord,
    share_mode: windows::Win32::Storage::FileSystem::FILE_SHARE_MODE,
    cancellation: &CancellationToken,
) -> Result<LockedTree, String> {
    use windows::Win32::Storage::FileSystem::{DELETE, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES};
    if record.kind != SpaceItemKind::Directory {
        return Err("目录树复核收到非目录候选。".to_owned());
    }
    let snapshot = record
        .tree_snapshot
        .as_ref()
        .ok_or_else(|| "目录树扫描不完整，拒绝处置。".to_owned())?;
    let root_access = FILE_LIST_DIRECTORY.0 | FILE_READ_ATTRIBUTES.0;
    let (analysis_root_handle, current_root) = open_locked_path(
        &root.path,
        SpaceItemKind::Directory,
        root_access,
        share_mode,
    )?;
    if !root.identity.same_directory(&current_root) || !canonical_path_matches(&root.path) {
        return Err("分析根目录身份已变化，拒绝处置。".to_owned());
    }
    if cancellation.is_cancelled() {
        return Err("目录树复核已取消，未处置任何项目。".to_owned());
    }
    let candidate_access = DELETE.0 | FILE_LIST_DIRECTORY.0 | FILE_READ_ATTRIBUTES.0;
    let (candidate_handle, candidate_identity) = open_locked_path(
        &record.path,
        SpaceItemKind::Directory,
        candidate_access,
        share_mode,
    )?;
    if candidate_identity != record.identity
        || !is_direct_child(&record.path, &root.path)
        || is_protected_system_path(&record.path)
        || !canonical_path_matches(&record.path)
        || reject_reparse_ancestors(&record.path).is_err()
    {
        return Err("目录候选身份、路径或保护规则已变化，拒绝处置。".to_owned());
    }

    let expected = snapshot
        .iter()
        .map(|entry| (entry.relative_path.as_path(), entry))
        .collect::<HashMap<_, _>>();
    if expected.len() != snapshot.len() {
        return Err("目录树扫描记录包含重复路径，拒绝处置。".to_owned());
    }
    let mut tree = LockedTree {
        _analysis_root_handle: analysis_root_handle,
        nodes: vec![LockedTreeNode {
            path: record.path.clone(),
            handle: Some(candidate_handle),
        }],
    };
    let mut seen = 0usize;
    let mut inspected = 0usize;
    lock_tree_directory(
        &record.path,
        Path::new(""),
        0,
        record.identity.volume,
        &expected,
        &mut seen,
        &mut inspected,
        share_mode,
        cancellation,
        &mut tree.nodes,
    )?;
    if seen != snapshot.len() {
        return Err(format!(
            "目录树项目数量已变化（扫描 {} 项，当前 {} 项），请重新扫描。",
            snapshot.len(),
            seen
        ));
    }
    Ok(tree)
}

#[allow(clippy::too_many_arguments)]
fn lock_tree_directory(
    directory: &Path,
    relative_directory: &Path,
    depth: usize,
    expected_volume: u32,
    expected: &HashMap<&Path, &TreeEntryIdentity>,
    seen: &mut usize,
    inspected: &mut usize,
    share_mode: windows::Win32::Storage::FileSystem::FILE_SHARE_MODE,
    cancellation: &CancellationToken,
    nodes: &mut Vec<LockedTreeNode>,
) -> Result<(), String> {
    use windows::Win32::Storage::FileSystem::{DELETE, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES};
    if depth >= MAX_DIRECTORY_DEPTH {
        return Err("目录树超过安全递归深度，拒绝处置。".to_owned());
    }
    if cancellation.is_cancelled() {
        return Err("目录树复核已取消，未开始删除。".to_owned());
    }
    let entries = std::fs::read_dir(directory)
        .map_err(|error| format!("复核目录内容失败：{}：{error}", directory.display()))?;
    for entry in entries {
        if cancellation.is_cancelled() {
            return Err("目录树复核已取消，未开始删除。".to_owned());
        }
        *inspected = inspected.saturating_add(1);
        if *inspected > MAX_SCAN_ENTRIES {
            return Err("目录树超过安全项目数上限，拒绝处置。".to_owned());
        }
        let entry =
            entry.map_err(|error| format!("复核目录项失败：{}：{error}", directory.display()))?;
        let relative_path = relative_directory.join(entry.file_name());
        let expected_entry = expected.get(relative_path.as_path()).ok_or_else(|| {
            format!(
                "目录树出现扫描后新增或变更的项目：{}，请重新扫描。",
                directory.join(entry.file_name()).display()
            )
        })?;
        let path = directory.join(entry.file_name());
        let access = DELETE.0
            | FILE_READ_ATTRIBUTES.0
            | if expected_entry.kind == SpaceItemKind::Directory {
                FILE_LIST_DIRECTORY.0
            } else {
                0
            };
        let (handle, identity) = open_locked_path(&path, expected_entry.kind, access, share_mode)?;
        if identity != expected_entry.identity
            || identity.volume != expected_volume
            || (expected_entry.kind == SpaceItemKind::File && identity.links != 1)
            || !canonical_path_matches(&path)
            || is_protected_system_path(&path)
            || reject_reparse_ancestors(&path).is_err()
        {
            return Err(format!(
                "目录树项目身份、属性或保护规则已变化：{}，拒绝处置。",
                path.display()
            ));
        }
        *seen += 1;
        let kind = expected_entry.kind;
        nodes.push(LockedTreeNode {
            path: path.clone(),
            handle: Some(handle),
        });
        if kind == SpaceItemKind::Directory {
            lock_tree_directory(
                &path,
                &relative_path,
                depth + 1,
                expected_volume,
                expected,
                seen,
                inspected,
                share_mode,
                cancellation,
                nodes,
            )?;
        }
    }
    Ok(())
}

fn move_to_recycle_bin(path: &Path) -> DeleteOutcome {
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
            Err(error) => Err(DeleteFailure::after_change(format!(
                "复核回收站操作结果失败；可能已部分处理：{error}"
            ))),
            Ok(_) => Err(DeleteFailure::after_change(
                "回收站操作结束，但源项目仍存在；可能已部分处理，请重新扫描。",
            )),
        };
    }
    Err(DeleteFailure::after_change(format!(
        "移入 Windows 回收站未确认完整成功，可能已部分处理（ShellFileOperation={status}，中止={}），请重新扫描。",
        operation.fAnyOperationsAborted.as_bool()
    )))
}

fn reject_reparse_ancestors(path: &Path) -> Result<(), String> {
    for ancestor in path.ancestors() {
        let metadata = std::fs::symlink_metadata(ancestor)
            .map_err(|error| format!("复核路径祖先失败：{error}"))?;
        if is_reparse_point(&metadata) {
            return Err(format!("路径祖先包含重解析点：{}", ancestor.display()));
        }
    }
    Ok(())
}

fn is_protected_system_path(path: &Path) -> bool {
    let normalized = normalize_windows_path(path).to_lowercase();
    let canonical = std::fs::canonicalize(path)
        .ok()
        .map(|resolved| normalize_windows_path(&resolved).to_lowercase());
    let mut candidates = vec![normalized];
    if let Some(canonical) = canonical {
        candidates.push(canonical);
    }
    let exact_roots = [
        std::env::var_os("USERPROFILE").map(PathBuf::from),
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from),
        std::env::var_os("PUBLIC").map(PathBuf::from),
        std::env::var_os("SystemDrive")
            .map(|drive| PathBuf::from(format!("{}\\Users", drive.to_string_lossy()))),
        std::env::var_os("SystemDrive")
            .map(|drive| PathBuf::from(format!("{}\\$Recycle.Bin", drive.to_string_lossy()))),
    ];
    let protected_descendants = [
        Some(
            std::env::var_os("SystemRoot")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(r"C:\Windows")),
        ),
        Some(
            std::env::var_os("ProgramData")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData")),
        ),
        std::env::var_os("ProgramFiles").map(PathBuf::from),
        std::env::var_os("ProgramFiles(x86)").map(PathBuf::from),
        std::env::var_os("SystemDrive")
            .map(|drive| PathBuf::from(format!("{}\\$Recycle.Bin", drive.to_string_lossy()))),
    ];
    candidates.iter().any(|candidate| {
        is_drive_root(candidate)
            || is_unc_share_root(candidate)
            || exact_roots.iter().flatten().any(|root| {
                let root = normalize_windows_path(root).to_lowercase();
                candidate == &root
            })
            || protected_descendants.iter().flatten().any(|root| {
                let root = normalize_windows_path(root).to_lowercase();
                candidate == &root
                    || candidate.starts_with(&format!("{}\\", root.trim_end_matches('\\')))
            })
    })
}

fn is_drive_root(path: &str) -> bool {
    let trimmed = path.trim_end_matches('\\');
    trimmed.len() == 2 && trimmed.as_bytes().get(1) == Some(&b':')
}

fn is_unc_share_root(path: &str) -> bool {
    let Some(rest) = path.strip_prefix(r"\\") else {
        return false;
    };
    rest.split('\\').filter(|part| !part.is_empty()).count() <= 2
}

fn push_error(errors: &mut Vec<SpaceScanIssue>, truncated: &mut usize, issue: SpaceScanIssue) {
    if errors.len() < MAX_SCAN_ERRORS {
        errors.push(issue);
    } else {
        *truncated = truncated.saturating_add(1);
    }
}

fn report_progress(
    progress: &dyn Fn(SpaceScanProgress),
    current_root: &str,
    scanned_entries: usize,
    candidates_found: usize,
) {
    progress(SpaceScanProgress {
        current_root: current_root.to_owned(),
        scanned_entries,
        candidates_found,
    });
}

fn empty_scan_result(message: String) -> SpaceScanResult {
    SpaceScanResult {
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
    use super::{is_protected_system_path, WindowsCCleanerSpaceUsageProvider};
    use app_core::cancellation::CancellationToken;
    use app_core::ccleaner_space_usage::{
        CCleanerSpaceUsageProvider, SpaceDeleteMode, SpaceScanOptions,
        CCLEANER_SPACE_PERMANENT_CONFIRMATION, CCLEANER_SPACE_RECYCLE_CONFIRMATION,
    };
    use app_core::operation_id::OperationId;
    use std::path::PathBuf;

    struct TempDirectory(PathBuf);

    impl TempDirectory {
        fn new() -> Self {
            let path = std::env::temp_dir()
                .join(format!("AntiDefender-SpaceUsage-{}", OperationId::new()));
            std::fs::create_dir_all(&path).expect("create isolated fixture directory");
            Self(path)
        }
    }

    impl Drop for TempDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn scan_reports_top_level_candidates_recursive_sizes_and_root_percentages() {
        let temp = TempDirectory::new();
        std::fs::write(temp.0.join("large.bin"), vec![1_u8; 64]).expect("write fixture file");
        std::fs::create_dir(temp.0.join("folder")).expect("create fixture folder");
        std::fs::write(temp.0.join("folder").join("nested.bin"), vec![2_u8; 32])
            .expect("write nested fixture file");
        let provider = WindowsCCleanerSpaceUsageProvider::default();
        let scan = provider
            .scan(
                &[temp.0.to_string_lossy().into_owned()],
                &SpaceScanOptions {
                    min_size_bytes: 0,
                    limit: 200,
                },
                &CancellationToken::default(),
                &|_| {},
            )
            .expect("scan isolated fixture");
        assert_eq!(scan.candidates.len(), 2);
        let folder = scan
            .candidates
            .iter()
            .find(|item| item.name == "folder")
            .unwrap();
        let file = scan
            .candidates
            .iter()
            .find(|item| item.name == "large.bin")
            .unwrap();
        assert_eq!(folder.size_bytes, 32);
        assert_eq!(folder.root_total_bytes, 96);
        assert!((folder.percent_of_root - 100.0 / 3.0).abs() < 0.01);
        assert!((file.percent_of_root - 200.0 / 3.0).abs() < 0.01);
        assert!(folder.actionable);
        assert!(folder.action_block_reason.is_empty());
    }

    #[test]
    fn permanent_file_delete_is_bound_to_verified_identity_in_fixture() {
        let temp = TempDirectory::new();
        let target = temp.0.join("fixture-delete.bin");
        std::fs::write(&target, b"synthetic payload").expect("write fixture target");
        let provider = WindowsCCleanerSpaceUsageProvider::default();
        let scan = provider
            .scan(
                &[temp.0.to_string_lossy().into_owned()],
                &SpaceScanOptions {
                    min_size_bytes: 0,
                    limit: 200,
                },
                &CancellationToken::default(),
                &|_| {},
            )
            .expect("scan isolated fixture");
        let candidate = scan
            .candidates
            .iter()
            .find(|item| item.name == "fixture-delete.bin")
            .unwrap();
        let deleted = provider
            .delete_selected(
                &scan.scan_id,
                std::slice::from_ref(&candidate.id),
                SpaceDeleteMode::Permanent,
                CCLEANER_SPACE_PERMANENT_CONFIRMATION,
                &CancellationToken::default(),
                &|_| {},
            )
            .expect("delete fixture file");
        assert_eq!(
            deleted.permanently_deleted_ids.as_slice(),
            std::slice::from_ref(&candidate.id)
        );
        assert!(!target.exists());
    }

    #[test]
    fn stale_file_recycle_fails_and_complete_directory_deletes_by_handles_in_fixture() {
        let temp = TempDirectory::new();
        let file = temp.0.join("fixture-recycle.bin");
        let directory = temp.0.join("fixture-folder");
        std::fs::write(&file, b"synthetic payload").expect("write fixture file");
        std::fs::create_dir_all(directory.join("nested")).expect("create fixture directory");
        std::fs::write(directory.join("nested").join("nested.bin"), b"nested")
            .expect("write nested fixture");
        let provider = WindowsCCleanerSpaceUsageProvider::default();
        let scan = provider
            .scan(
                &[temp.0.to_string_lossy().into_owned()],
                &SpaceScanOptions {
                    min_size_bytes: 0,
                    limit: 200,
                },
                &CancellationToken::default(),
                &|_| {},
            )
            .expect("scan isolated fixture");
        let recycle_candidate = scan
            .candidates
            .iter()
            .find(|item| item.name == "fixture-recycle.bin")
            .unwrap();
        std::fs::write(&file, b"changed after the read-only scan")
            .expect("change fixture before recycle preflight");
        let recycle = provider
            .delete_selected(
                &scan.scan_id,
                std::slice::from_ref(&recycle_candidate.id),
                SpaceDeleteMode::Recycle,
                CCLEANER_SPACE_RECYCLE_CONFIRMATION,
                &CancellationToken::default(),
                &|_| {},
            )
            .expect("report recycle operation");
        assert_eq!(recycle.failed.len(), 1);
        assert!(file.exists());
        let folder = scan
            .candidates
            .iter()
            .find(|item| item.name == "fixture-folder")
            .unwrap();
        let permanent = provider
            .delete_selected(
                &scan.scan_id,
                std::slice::from_ref(&folder.id),
                SpaceDeleteMode::Permanent,
                CCLEANER_SPACE_PERMANENT_CONFIRMATION,
                &CancellationToken::default(),
                &|_| {},
            )
            .expect("report directory operation");
        assert_eq!(
            permanent.permanently_deleted_ids.as_slice(),
            std::slice::from_ref(&folder.id)
        );
        assert!(permanent.failed.is_empty());
        assert!(!directory.exists());
    }

    #[test]
    fn changed_directory_tree_fails_preflight_without_deleting_fixture_nodes() {
        let temp = TempDirectory::new();
        let directory = temp.0.join("fixture-tree");
        std::fs::create_dir_all(directory.join("nested")).expect("create fixture tree");
        let original = directory.join("nested").join("original.bin");
        std::fs::write(&original, b"before scan").expect("write original fixture");
        let changed_existing = directory.join("nested").join("changed-existing.bin");
        std::fs::write(&changed_existing, b"before scan too")
            .expect("write second original fixture");
        let provider = WindowsCCleanerSpaceUsageProvider::default();
        let scan = provider
            .scan(
                &[temp.0.to_string_lossy().into_owned()],
                &SpaceScanOptions {
                    min_size_bytes: 0,
                    limit: 200,
                },
                &CancellationToken::default(),
                &|_| {},
            )
            .expect("scan isolated fixture");
        let candidate = scan
            .candidates
            .iter()
            .find(|item| item.name == "fixture-tree")
            .unwrap();
        let changed = directory.join("nested").join("changed-after-scan.bin");
        std::fs::write(&changed, b"new fixture item").expect("add fixture after preview");
        std::fs::write(&changed_existing, b"changed existing file after preview")
            .expect("change fixture identity after preview");
        let result = provider
            .delete_selected(
                &scan.scan_id,
                std::slice::from_ref(&candidate.id),
                SpaceDeleteMode::Permanent,
                CCLEANER_SPACE_PERMANENT_CONFIRMATION,
                &CancellationToken::default(),
                &|_| {},
            )
            .expect("report changed tree");
        assert_eq!(result.failed.len(), 1);
        assert!(result.partially_changed_ids.is_empty());
        assert!(original.exists());
        assert!(changed_existing.exists());
        assert!(changed.exists());
    }

    #[test]
    fn changed_file_identity_is_rejected_and_fixture_is_preserved() {
        let temp = TempDirectory::new();
        let target = temp.0.join("fixture-change.bin");
        std::fs::write(&target, b"before").expect("write fixture target");
        let provider = WindowsCCleanerSpaceUsageProvider::default();
        let scan = provider
            .scan(
                &[temp.0.to_string_lossy().into_owned()],
                &SpaceScanOptions {
                    min_size_bytes: 0,
                    limit: 200,
                },
                &CancellationToken::default(),
                &|_| {},
            )
            .expect("scan isolated fixture");
        let candidate = scan
            .candidates
            .iter()
            .find(|item| item.name == "fixture-change.bin")
            .unwrap();
        std::fs::write(&target, b"changed content after preview").expect("change fixture");
        let result = provider
            .delete_selected(
                &scan.scan_id,
                std::slice::from_ref(&candidate.id),
                SpaceDeleteMode::Permanent,
                CCLEANER_SPACE_PERMANENT_CONFIRMATION,
                &CancellationToken::default(),
                &|_| {},
            )
            .expect("report identity mismatch");
        assert_eq!(result.failed.len(), 1);
        assert!(target.exists());
    }

    #[test]
    fn drive_roots_and_system_roots_are_protected() {
        assert!(is_protected_system_path(PathBuf::from(r"C:\").as_path()));
        if let Some(system_root) = std::env::var_os("SystemRoot") {
            assert!(is_protected_system_path(
                PathBuf::from(system_root).as_path()
            ));
        }
    }
}
