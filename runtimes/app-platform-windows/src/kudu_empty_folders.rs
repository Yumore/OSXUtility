use app_core::cancellation::CancellationToken;
use app_core::kudu_empty_folders::{
    validate_empty_folder_delete, EmptyFolderDeleteMode, KuduEmptyFolderDeleteResult,
    KuduEmptyFolderEntry, KuduEmptyFolderProgress, KuduEmptyFolderProvider,
    KuduEmptyFolderScanResult,
};
use app_core::operation_id::OperationId;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

const MAX_DEPTH: usize = 50;
const MAX_FOLDERS: usize = 100_000;
const MAX_ENTRIES: usize = 250_000;
const MAX_SCAN_DURATION: std::time::Duration = std::time::Duration::from_secs(60);

#[derive(Clone, Debug, Eq, PartialEq)]
struct FolderIdentity {
    volume: u32,
    index: u64,
    created: u64,
}

impl FolderIdentity {
    fn read(path: &Path) -> Result<Self, String> {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::Storage::FileSystem::{
            CreateFileW, GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
            FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
            FILE_SHARE_WRITE, OPEN_EXISTING,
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
        .map_err(|error| format!("读取目录身份失败：{error}"))?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        let read = unsafe { GetFileInformationByHandle(handle, &mut info) };
        let _ = unsafe { CloseHandle(handle) };
        if !read.as_bool() {
            return Err(format!(
                "读取目录身份失败：{}",
                std::io::Error::last_os_error()
            ));
        }
        if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 == 0
            || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
        {
            return Err("路径不是普通目录或指向重解析点。".to_owned());
        }
        let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
        if index == 0 {
            return Err("目录身份不可用。".to_owned());
        }
        Ok(Self {
            volume: info.dwVolumeSerialNumber,
            index,
            created: (u64::from(info.ftCreationTime.dwHighDateTime) << 32)
                | u64::from(info.ftCreationTime.dwLowDateTime),
        })
    }
}

#[derive(Clone, Debug)]
struct FolderRecord {
    path: PathBuf,
    identity: FolderIdentity,
}

#[derive(Clone, Debug)]
struct FolderSession {
    id: String,
    root: PathBuf,
    root_identity: FolderIdentity,
    folders: HashMap<String, FolderRecord>,
}

#[derive(Default)]
struct State {
    busy: bool,
    session: Option<FolderSession>,
}

struct ScanContext<'a> {
    root: &'a Path,
    home: Option<String>,
    max_depth: usize,
    local_exclusions: HashSet<String>,
    global_exclusions: Vec<String>,
    cancellation: &'a CancellationToken,
    records: HashMap<String, FolderRecord>,
    entries: Vec<KuduEmptyFolderEntry>,
    scanned: usize,
    visited_entries: usize,
    last_progress: Instant,
    progress: &'a dyn Fn(KuduEmptyFolderProgress),
    started: Instant,
    scan_id: String,
}

impl ScanContext<'_> {
    fn visit(&mut self, directory: &Path, depth: usize) -> Result<bool, String> {
        if self.cancellation.is_cancelled() {
            return Ok(false);
        }
        if depth > self.max_depth || is_protected_tree_with_home(directory, self.home.as_deref()) {
            return Ok(false);
        }
        if self.scanned >= MAX_FOLDERS || self.started.elapsed() >= MAX_SCAN_DURATION {
            return Err("空文件夹扫描达到安全上限，请选择更小的目录或较浅的扫描深度。".to_owned());
        }
        let read = match std::fs::read_dir(directory) {
            Ok(read) => read,
            Err(_) => return Ok(false),
        };
        self.scanned += 1;
        if self.last_progress.elapsed() >= std::time::Duration::from_millis(500) {
            self.last_progress = Instant::now();
            (self.progress)(KuduEmptyFolderProgress {
                current_path: directory.to_string_lossy().into_owned(),
                folders_scanned: self.scanned,
                empty_found: self.entries.len(),
            });
        }
        let mut has_content = false;
        for item in read {
            if self.cancellation.is_cancelled() {
                return Ok(false);
            }
            if self.visited_entries >= MAX_ENTRIES || self.started.elapsed() >= MAX_SCAN_DURATION {
                return Err(
                    "空文件夹扫描达到安全上限，请选择更小的目录或较浅的扫描深度。".to_owned(),
                );
            }
            self.visited_entries += 1;
            let item = match item {
                Ok(item) => item,
                Err(_) => {
                    has_content = true;
                    continue;
                }
            };
            let name = item.file_name().to_string_lossy().into_owned();
            let path = item.path();
            if name.starts_with('.') || self.local_exclusions.contains(&name.to_lowercase()) {
                has_content = true;
                continue;
            }
            if super::downloads_review::is_excluded_path(&path, &self.global_exclusions) {
                has_content = true;
                continue;
            }
            let metadata = match std::fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(_) => {
                    has_content = true;
                    continue;
                }
            };
            if !metadata.is_dir() || super::downloads_review::is_reparse_point(&metadata) {
                has_content = true;
                continue;
            }
            if !self.visit(&path, depth + 1)? {
                has_content = true;
            }
        }
        let empty = !has_content;
        if empty
            && directory != self.root
            && !is_protected_folder_with_home(directory, self.home.as_deref())
            && !touches_exclusion(directory, &self.global_exclusions)
        {
            let id = format!("{}-{:x}", self.scan_id, self.scanned);
            let identity = FolderIdentity::read(directory)?;
            let name = directory
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let depth = directory
                .strip_prefix(self.root)
                .map(|path| path.components().count())
                .unwrap_or(depth);
            self.records.insert(
                id.clone(),
                FolderRecord {
                    path: directory.to_path_buf(),
                    identity,
                },
            );
            self.entries.push(KuduEmptyFolderEntry {
                id,
                name,
                path: directory.to_string_lossy().into_owned(),
                depth,
            });
        }
        Ok(empty)
    }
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
pub struct WindowsKuduEmptyFolderCleaner {
    state: Mutex<State>,
}

impl WindowsKuduEmptyFolderCleaner {
    fn begin(&self, clear_session: bool) -> Result<BusyGuard<'_>, String> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "空文件夹状态锁已损坏。".to_owned())?;
        if state.busy {
            return Err("空文件夹操作正忙，请稍后重试。".to_owned());
        }
        state.busy = true;
        if clear_session {
            state.session = None;
        }
        drop(state);
        Ok(BusyGuard(&self.state))
    }
}

impl KuduEmptyFolderProvider for WindowsKuduEmptyFolderCleaner {
    fn scan(
        &self,
        directory: &str,
        max_depth: usize,
        exclude_patterns: &[String],
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduEmptyFolderProgress),
    ) -> Result<KuduEmptyFolderScanResult, String> {
        let _busy = self.begin(true)?;
        if !(1..=MAX_DEPTH).contains(&max_depth) {
            return Err(format!("扫描深度必须在 1 到 {MAX_DEPTH} 之间。"));
        }
        let requested = PathBuf::from(directory);
        if !requested.is_absolute() {
            return Err("请选择绝对路径目录。".to_owned());
        }
        let root = std::fs::canonicalize(&requested)
            .map_err(|error| format!("解析扫描目录失败：{error}"))?;
        super::portable_migration::ensure_no_reparse_ancestors(&root)?;
        let metadata = std::fs::symlink_metadata(&root)
            .map_err(|error| format!("读取扫描目录失败：{error}"))?;
        if !metadata.is_dir() || super::downloads_review::is_reparse_point(&metadata) {
            return Err("扫描路径不是普通目录。".to_owned());
        }
        if is_protected_tree(&root) {
            return Err("所选目录位于受保护的系统或应用目录中。".to_owned());
        }
        let root_identity = FolderIdentity::read(&root)?;
        let exclusions = super::downloads_review::load_kudu_exclusions()?;
        if super::downloads_review::is_excluded_path(&root, &exclusions) {
            return Err("所选目录在 Kudu 设置中排除。".to_owned());
        }
        let local_exclusions = exclude_patterns
            .iter()
            .map(|pattern| pattern.trim().to_lowercase())
            .filter(|pattern| !pattern.is_empty())
            .collect::<HashSet<_>>();
        let scan_id = OperationId::new().to_string();
        let started = Instant::now();
        let home = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .and_then(|path| std::fs::canonicalize(path).ok())
            .map(|path| normalize(&path));
        let mut context = ScanContext {
            root: &root,
            home,
            max_depth,
            local_exclusions,
            global_exclusions: exclusions,
            cancellation,
            records: HashMap::new(),
            entries: Vec::new(),
            scanned: 0,
            visited_entries: 0,
            last_progress: Instant::now(),
            progress,
            started,
            scan_id: scan_id.clone(),
        };
        let _root_empty = context.visit(&root, 0)?;
        if cancellation.is_cancelled() {
            return Err("空文件夹扫描已取消。未保留部分扫描结果。".to_owned());
        }
        if FolderIdentity::read(&root)? != root_identity {
            return Err("扫描根目录在扫描期间发生变化，请重新扫描。".to_owned());
        }
        context.entries.sort_by(|left, right| {
            right
                .depth
                .cmp(&left.depth)
                .then_with(|| left.path.to_lowercase().cmp(&right.path.to_lowercase()))
        });
        let entries = std::mem::take(&mut context.entries);
        let folders = std::mem::take(&mut context.records);
        let total_folders_scanned = context.scanned;
        drop(context);
        let result = KuduEmptyFolderScanResult {
            scan_id: scan_id.clone(),
            directory: root.to_string_lossy().into_owned(),
            folders: entries,
            total_folders_scanned,
            duration_ms: started.elapsed().as_millis().min(u64::MAX as u128) as u64,
            limited: false,
        };
        let mut state = self
            .state
            .lock()
            .map_err(|_| "空文件夹状态锁已损坏。".to_owned())?;
        state.session = Some(FolderSession {
            id: scan_id,
            root,
            root_identity,
            folders,
        });
        Ok(result)
    }

    fn delete_selected(
        &self,
        scan_id: &str,
        ids: &[String],
        mode: EmptyFolderDeleteMode,
        confirmation: &str,
    ) -> Result<KuduEmptyFolderDeleteResult, String> {
        validate_empty_folder_delete(scan_id, ids, mode, confirmation)?;
        let _busy = self.begin(false)?;
        let session = self
            .state
            .lock()
            .map_err(|_| "空文件夹状态锁已损坏。".to_owned())?
            .session
            .clone()
            .ok_or_else(|| "空文件夹扫描已过期，请重新扫描。".to_owned())?;
        if session.id != scan_id {
            return Err("空文件夹扫描会话已过期，请重新扫描。".to_owned());
        }
        let exclusions = super::downloads_review::load_kudu_exclusions()?;
        let home = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .and_then(|path| std::fs::canonicalize(path).ok())
            .map(|path| normalize(&path));
        let mut result = KuduEmptyFolderDeleteResult::default();
        for id in ids {
            if !session.folders.contains_key(id) {
                result
                    .failed
                    .push((id.clone(), "候选不属于当前扫描会话。".to_owned()));
            }
        }
        let mut selected = ids
            .iter()
            .filter_map(|id| {
                session
                    .folders
                    .get(id)
                    .map(|record| (id.clone(), record.clone()))
            })
            .collect::<Vec<_>>();
        selected.sort_by_key(|(_, record)| std::cmp::Reverse(record.path.components().count()));
        let mut seen = HashSet::new();
        for (id, record) in selected {
            if !seen.insert(id.clone()) {
                continue;
            }
            if !root_unchanged(&session)
                || !record_unchanged(&record)
                || !path_within(&record.path, &session.root)
                || is_protected_folder_with_home(&record.path, home.as_deref())
                || touches_exclusion(&record.path, &exclusions)
            {
                result
                    .failed
                    .push((id, "目录身份、保护范围或排除规则已变化。".to_owned()));
                continue;
            }
            let is_empty = std::fs::read_dir(&record.path)
                .map(|mut entries| entries.next().is_none())
                .unwrap_or(false);
            if !is_empty {
                result
                    .failed
                    .push((id, "目录已不再为空或无法复核。".to_owned()));
                continue;
            }
            let deletion = match mode {
                EmptyFolderDeleteMode::Recycle => recycle_empty_folder(&record, &session),
                EmptyFolderDeleteMode::Permanent => std::fs::remove_dir(&record.path)
                    .map_err(|error| format!("永久删除空目录失败：{error}")),
            };
            match deletion {
                Ok(()) => {
                    result.deleted_ids.push(id.clone());
                    if let Ok(mut state) = self.state.lock() {
                        if let Some(active) = state.session.as_mut() {
                            if active.id == scan_id {
                                active.folders.remove(&id);
                            }
                        }
                    }
                }
                Err(error) => result.failed.push((id, error)),
            }
        }
        Ok(result)
    }

    fn reveal(&self, scan_id: &str, id: &str) -> Result<(), String> {
        let session = self
            .state
            .lock()
            .map_err(|_| "空文件夹状态锁已损坏。".to_owned())?
            .session
            .clone()
            .ok_or_else(|| "空文件夹扫描已过期，请重新扫描。".to_owned())?;
        let record = session
            .folders
            .get(id)
            .ok_or_else(|| "所选空文件夹已不在当前扫描结果中。".to_owned())?;
        if session.id != scan_id || !root_unchanged(&session) || !record_unchanged(record) {
            return Err("目录已发生变化，请重新扫描。".to_owned());
        }
        super::downloads_review::open_download_location(&record.path)
    }
}

fn is_protected_tree(path: &Path) -> bool {
    let home = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .and_then(|path| std::fs::canonicalize(path).ok())
        .map(|path| normalize(&path));
    is_protected_tree_with_home(path, home.as_deref())
}

fn is_protected_tree_with_home(path: &Path, home: Option<&str>) -> bool {
    let path_text = normalize(path);
    let scoped = home
        .and_then(|home| strip_path_prefix(&path_text, home))
        .unwrap_or_else(|| path_text.clone());
    let protected = [
        "windows",
        "system32",
        "syswow64",
        "winsxs",
        "program files",
        "program files (x86)",
        "programdata",
        "recovery",
        "boot",
        "$recycle.bin",
        "system volume information",
        "perflogs",
        "msocache",
        "config.msi",
        "drivers",
        "inf",
        "logs",
        ".git",
        ".svn",
        ".hg",
        "node_modules",
        ".npm",
        ".cache",
        ".local",
        "__pycache__",
        ".venv",
        ".env",
        ".ssh",
        ".gnupg",
        ".config",
        "appdata",
        ".android",
        ".gradle",
    ];
    scoped
        .to_lowercase()
        .split('\\')
        .any(|part| protected.contains(&part.trim_end_matches(':')))
}

fn is_protected_folder_with_home(path: &Path, home: Option<&str>) -> bool {
    let Some(parent) = path.parent() else {
        return true;
    };
    if parent.parent().is_none() {
        return true;
    }
    let relative = home.and_then(|home| strip_path_prefix(&normalize(path), home));
    if relative.as_deref() == Some("") {
        return true;
    }
    let profile_dirs = [
        "desktop",
        "documents",
        "downloads",
        "pictures",
        "videos",
        "music",
        "onedrive",
    ];
    if relative
        .as_deref()
        .is_some_and(|relative| !relative.contains('\\') && profile_dirs.contains(&relative))
    {
        return true;
    }
    is_protected_tree_with_home(path, home)
}

fn touches_exclusion(path: &Path, exclusions: &[String]) -> bool {
    let candidate = normalize(path).to_lowercase();
    exclusions.iter().any(|exclusion| {
        let exclusion = exclusion.replace('/', "\\").to_lowercase();
        if exclusion.starts_with("*.") {
            false
        } else {
            let exclusion = exclusion.trim_end_matches('\\');
            candidate == exclusion
                || candidate.starts_with(&format!("{exclusion}\\"))
                || exclusion.starts_with(&format!("{}\\", candidate.trim_end_matches('\\')))
        }
    })
}

fn path_within(path: &Path, root: &Path) -> bool {
    let path = normalize(path).to_lowercase();
    let root = normalize(root)
        .to_lowercase()
        .trim_end_matches('\\')
        .to_owned();
    path == root || path.starts_with(&format!("{root}\\"))
}

fn normalize(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_owned()
}

fn strip_path_prefix(path: &str, root: &str) -> Option<String> {
    let path = path.to_lowercase();
    let root = root.to_lowercase().trim_end_matches('\\').to_owned();
    if path == root {
        Some(String::new())
    } else {
        path.strip_prefix(&format!("{root}\\"))
            .map(ToOwned::to_owned)
    }
}

fn root_unchanged(session: &FolderSession) -> bool {
    std::fs::canonicalize(&session.root)
        .map(|path| path == session.root)
        .unwrap_or(false)
        && FolderIdentity::read(&session.root)
            .map(|identity| identity == session.root_identity)
            .unwrap_or(false)
}

fn record_unchanged(record: &FolderRecord) -> bool {
    std::fs::symlink_metadata(&record.path)
        .map(|metadata| metadata.is_dir() && !super::downloads_review::is_reparse_point(&metadata))
        .unwrap_or(false)
        && std::fs::canonicalize(&record.path)
            .map(|path| path == record.path)
            .unwrap_or(false)
        && FolderIdentity::read(&record.path)
            .map(|identity| identity == record.identity)
            .unwrap_or(false)
}

fn move_directory_to_recycle_bin(path: &Path) -> Result<(), String> {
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
    if status == 0 && !operation.fAnyOperationsAborted.as_bool() && !path.exists() {
        Ok(())
    } else {
        Err(format!(
            "移入 Windows 回收站失败（ShellFileOperation={status}）。"
        ))
    }
}

fn recycle_empty_folder(record: &FolderRecord, session: &FolderSession) -> Result<(), String> {
    let original = &record.path;
    let parent = original
        .parent()
        .ok_or_else(|| "空文件夹没有有效的父目录。".to_owned())?;
    let claimed = parent.join(format!(".AntiDefender-EmptyFolder-{}", OperationId::new()));
    if !root_unchanged(session) || !record_unchanged(record) {
        return Err("空文件夹在回收前发生变化，请重新扫描。".to_owned());
    }
    std::fs::rename(original, &claimed).map_err(|error| format!("暂存空文件夹失败：{error}"))?;
    let safe_to_recycle = root_unchanged(session)
        && FolderIdentity::read(&claimed)
            .map(|identity| identity == record.identity)
            .unwrap_or(false)
        && std::fs::read_dir(&claimed)
            .map(|mut entries| entries.next().is_none())
            .unwrap_or(false);
    if !safe_to_recycle {
        return restore_claimed_folder(&claimed, original, "暂存后目录身份或空状态发生变化。");
    }
    match move_directory_to_recycle_bin(&claimed) {
        Ok(()) => Ok(()),
        Err(error) => restore_claimed_folder(&claimed, original, &error),
    }
}

fn restore_claimed_folder(claimed: &Path, original: &Path, reason: &str) -> Result<(), String> {
    if !claimed.exists() {
        return Err(format!("{reason} 暂存目录已不存在，需检查原路径和回收站。"));
    }
    if original.exists() {
        return Err(format!(
            "{reason} 无法覆盖已出现的原路径；请手动检查恢复目录：{}",
            claimed.display()
        ));
    }
    match std::fs::rename(claimed, original) {
        Ok(()) => Err(format!("{reason} 已恢复原目录。")),
        Err(error) => Err(format!(
            "{reason} 自动恢复失败（{error}）；请手动检查恢复目录：{}",
            claimed.display()
        )),
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::{
        is_protected_folder_with_home, is_protected_tree, is_protected_tree_with_home, path_within,
        touches_exclusion, FolderIdentity, ScanContext,
    };
    use app_core::cancellation::CancellationToken;
    use app_core::kudu_empty_folders::KuduEmptyFolderProgress;
    use std::collections::{HashMap, HashSet};
    use std::path::Path;
    use std::time::{Instant, SystemTime, UNIX_EPOCH};

    #[test]
    fn path_and_protected_directory_checks_use_segment_boundaries() {
        assert!(path_within(
            Path::new(r"C:\Temp\sub"),
            Path::new(r"C:\Temp")
        ));
        assert!(!path_within(
            Path::new(r"C:\Temp-old"),
            Path::new(r"C:\Temp")
        ));
        assert!(is_protected_tree(Path::new(r"C:\Windows\Temp")));
        assert!(is_protected_tree(Path::new(r"c:\WINDOWS\temp")));
        assert!(is_protected_folder_with_home(
            Path::new(r"C:\Windows"),
            None
        ));
        assert!(is_protected_folder_with_home(
            Path::new(r"C:\Users\Tester\Downloads"),
            Some(r"C:\Users\Tester")
        ));
        assert!(is_protected_folder_with_home(
            Path::new(r"C:\Users\Tester"),
            Some(r"C:\Users\Tester")
        ));
        assert!(!is_protected_folder_with_home(
            Path::new(r"C:\Users\Tester\Projects\Empty"),
            Some(r"C:\Users\Tester")
        ));
        assert!(is_protected_tree_with_home(
            Path::new(r"C:\Users\Tester\AppData\Local"),
            Some(r"C:\Users\Tester")
        ));
        assert!(touches_exclusion(
            Path::new(r"C:\Temp\keep"),
            &[r"C:\Temp\keep\nested".to_owned()]
        ));
        assert!(touches_exclusion(
            Path::new(r"C:\Temp"),
            &[r"C:\Temp\keep\nested".to_owned()]
        ));
    }

    #[test]
    fn recursive_scan_skips_hidden_and_configured_directories_and_orders_parent_candidates() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let base = std::env::current_exe()
            .expect("current test executable")
            .parent()
            .expect("test executable directory")
            .join(format!("kudu-empty-folders-test-{nonce}"));
        let root = base.join("root");
        let empty_parent = root.join("parent");
        let empty_child = empty_parent.join("child");
        std::fs::create_dir_all(&empty_child).expect("create empty child");
        std::fs::create_dir_all(root.join("hidden").join(".private"))
            .expect("create hidden directory");
        std::fs::create_dir_all(root.join("ignored")).expect("create excluded directory");
        std::fs::create_dir_all(root.join("nonempty")).expect("create nonempty directory");
        std::fs::write(root.join("nonempty").join("keep.txt"), b"keep")
            .expect("write nonempty marker");
        let root = std::fs::canonicalize(root).expect("canonicalize root");
        let started = Instant::now();
        let cancellation = CancellationToken::default();
        let noop_progress = |_: KuduEmptyFolderProgress| {};
        let mut context = ScanContext {
            root: &root,
            home: None,
            max_depth: 10,
            local_exclusions: HashSet::from(["ignored".to_owned()]),
            global_exclusions: Vec::new(),
            cancellation: &cancellation,
            records: HashMap::new(),
            entries: Vec::new(),
            scanned: 0,
            visited_entries: 0,
            last_progress: Instant::now(),
            progress: &noop_progress,
            started,
            scan_id: "test-scan".to_owned(),
        };

        assert!(!context.visit(&root, 0).expect("scan test tree"));
        let names = context
            .entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect::<HashSet<_>>();
        assert_eq!(names, HashSet::from(["child", "parent"]));
        assert_eq!(
            context
                .entries
                .iter()
                .map(|entry| entry.depth)
                .collect::<Vec<_>>(),
            [2, 1]
        );
        assert_eq!(
            FolderIdentity::read(&root)
                .expect("read root identity")
                .index,
            FolderIdentity::read(&root)
                .expect("read stable root identity")
                .index
        );
        std::fs::remove_dir_all(base).expect("remove scan tree");
    }
}
