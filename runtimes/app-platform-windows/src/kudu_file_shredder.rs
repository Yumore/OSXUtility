use app_core::cancellation::CancellationToken;
use app_core::kudu_file_shredder::{
    validate_shred_request, KuduFileShredderProvider, KuduShredEntry, KuduShredError,
    KuduShredProgress, KuduShredResult, KuduShredScanResult,
};
use app_core::operation_id::OperationId;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

const MAX_DEPTH: usize = 50;
const MAX_FILES: usize = 100_000;
const MAX_SELECTIONS: usize = 100;
const CHUNK_SIZE: usize = 1024 * 1024;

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
    fn from_path(path: &Path) -> Result<Self, String> {
        let metadata = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
        if !metadata.is_file() || is_reparse(&metadata) {
            return Err("只允许普通文件；符号链接、重解析点和目录不会被覆写。".to_owned());
        }
        let identity = super::downloads_review::FileIdentity::from_path(path, true)
            .map_err(|error| error.replace("下载", "粉碎目标"))?;
        Ok(Self {
            volume: identity.volume,
            index: identity.index,
            links: identity.links,
            size: identity.size,
            modified: identity.modified,
            created: identity.created,
        })
    }

    fn from_open_file(file: &File) -> Result<Self, String> {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        };
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        let handle = windows::Win32::Foundation::HANDLE(file.as_raw_handle() as isize);
        let ok = unsafe { GetFileInformationByHandle(handle, &mut info) };
        if !ok.as_bool() {
            return Err(format!(
                "无法读取打开文件的身份：{}",
                std::io::Error::last_os_error()
            ));
        }
        let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
        let size = (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow);
        let identity = Self {
            volume: info.dwVolumeSerialNumber,
            index,
            links: info.nNumberOfLinks,
            size,
            modified: (u64::from(info.ftLastWriteTime.dwHighDateTime) << 32)
                | u64::from(info.ftLastWriteTime.dwLowDateTime),
            created: (u64::from(info.ftCreationTime.dwHighDateTime) << 32)
                | u64::from(info.ftCreationTime.dwLowDateTime),
        };
        if info.dwFileAttributes
            & windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT.0
            != 0
            || index == 0
            || identity.links != 1
        {
            return Err("目标文件为重解析点、硬链接，或缺少可验证身份。".to_owned());
        }
        Ok(identity)
    }
}

#[derive(Clone, Debug)]
struct FileRecord {
    path: PathBuf,
    identity: FileIdentity,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct DirectoryIdentity {
    volume: u32,
    index: u64,
    created: u64,
}

impl DirectoryIdentity {
    fn from_path(path: &Path) -> Result<Self, String> {
        let metadata = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
        if !metadata.is_dir() || is_reparse(&metadata) {
            return Err("目录已变化或指向重解析点。".to_owned());
        }
        let identity = super::downloads_review::FileIdentity::from_path(path, false)
            .map_err(|error| error.replace("下载", "粉碎目标"))?;
        Ok(Self {
            volume: identity.volume,
            index: identity.index,
            created: identity.created,
        })
    }
}

#[derive(Clone, Debug)]
struct DirectoryRecord {
    path: PathBuf,
    identity: DirectoryIdentity,
}

#[derive(Clone, Debug)]
struct SelectionRecord {
    files: Vec<FileRecord>,
    directories: Vec<DirectoryRecord>,
}

#[derive(Clone, Debug)]
struct ShredSession {
    id: String,
    selections: HashMap<String, SelectionRecord>,
    depth_limited: bool,
}

#[derive(Default)]
struct ShredState {
    busy: bool,
    session: Option<ShredSession>,
}

#[derive(Default)]
pub struct WindowsKuduFileShredder {
    state: Mutex<ShredState>,
}

struct BusyGuard<'a>(&'a Mutex<ShredState>);

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut state) = self.0.lock() {
            state.busy = false;
        }
    }
}

impl WindowsKuduFileShredder {
    fn begin(&self, clear_session: bool) -> Result<BusyGuard<'_>, String> {
        let mut state = self.state.lock().map_err(|_| "文件粉碎状态锁不可用。")?;
        if state.busy {
            return Err("文件粉碎操作正在运行。".to_owned());
        }
        state.busy = true;
        if clear_session {
            state.session = None;
        }
        drop(state);
        Ok(BusyGuard(&self.state))
    }
}

impl KuduFileShredderProvider for WindowsKuduFileShredder {
    fn scan_paths(
        &self,
        paths: &[PathBuf],
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduShredProgress),
    ) -> Result<KuduShredScanResult, String> {
        let _busy = self.begin(true)?;
        if paths.is_empty() || paths.len() > MAX_SELECTIONS {
            return Err("请选择 1 到 100 个文件或目录。".to_owned());
        }
        let mut entries = Vec::new();
        let mut selections = HashMap::new();
        let mut skipped = 0usize;
        let mut depth_limited = false;
        let mut unique = HashSet::new();
        let mut total_scanned_entries = 0usize;
        for path in paths {
            if cancellation.is_cancelled() {
                return Err("文件粉碎扫描已取消。".to_owned());
            }
            let selected_metadata = match fs::symlink_metadata(path) {
                Ok(metadata) if !is_reparse(&metadata) => metadata,
                _ => {
                    skipped += 1;
                    continue;
                }
            };
            super::portable_migration::ensure_no_reparse_ancestors(path)?;
            let canonical = match fs::canonicalize(path) {
                Ok(path) if unique.insert(path.clone()) => path,
                _ => {
                    skipped += 1;
                    continue;
                }
            };
            if is_protected_path(&canonical) {
                skipped += 1;
                continue;
            }
            let metadata = match fs::symlink_metadata(&canonical) {
                Ok(metadata) if !is_reparse(&metadata) => metadata,
                _ => {
                    skipped += 1;
                    continue;
                }
            };
            let (files, directories, limited) = if selected_metadata.is_file() && metadata.is_file()
            {
                match FileIdentity::from_path(&canonical) {
                    Ok(identity) => (
                        vec![FileRecord {
                            path: canonical.clone(),
                            identity,
                        }],
                        Vec::new(),
                        false,
                    ),
                    Err(_) => {
                        skipped += 1;
                        continue;
                    }
                }
            } else if metadata.is_dir() {
                let remaining = MAX_FILES.saturating_sub(total_scanned_entries);
                collect_directory(&canonical, cancellation, remaining)?
            } else {
                skipped += 1;
                continue;
            };
            total_scanned_entries = total_scanned_entries.saturating_add(files.len());
            if total_scanned_entries > MAX_FILES {
                return Err("所选目录合计超过 100000 个普通文件；请缩小选择范围。".to_owned());
            }
            depth_limited |= limited;
            if files.is_empty() && directories.is_empty() {
                skipped += 1;
                continue;
            }
            let id = OperationId::new().to_string();
            let name = canonical
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or("选中项")
                .to_owned();
            let entry = KuduShredEntry {
                id: id.clone(),
                path: canonical.to_string_lossy().into_owned(),
                name,
                is_directory: metadata.is_dir(),
                size_bytes: files.iter().map(|file| file.identity.size).sum(),
                file_count: files.len(),
            };
            progress(KuduShredProgress {
                current_path: entry.path.clone(),
                files_completed: entries.len() + 1,
                total_files: paths.len(),
                bytes_completed: 0,
                total_bytes: entry.size_bytes,
            });
            selections.insert(id, SelectionRecord { files, directories });
            entries.push(entry);
        }
        if entries.is_empty() {
            return Err("没有可粉碎的普通文件。受保护路径、链接或空目录已跳过。".to_owned());
        }
        let scan_id = OperationId::new().to_string();
        self.state
            .lock()
            .map_err(|_| "文件粉碎状态锁不可用。")?
            .session = Some(ShredSession {
            id: scan_id.clone(),
            selections,
            depth_limited,
        });
        Ok(KuduShredScanResult {
            scan_id,
            entries,
            skipped,
            depth_limited,
        })
    }

    fn shred_selected(
        &self,
        scan_id: &str,
        ids: &[String],
        confirmed: bool,
        confirmation: &str,
        cancellation: &CancellationToken,
        progress: &dyn Fn(KuduShredProgress),
    ) -> Result<KuduShredResult, String> {
        validate_shred_request(scan_id, ids, confirmed, confirmation)?;
        let _busy = self.begin(false)?;
        let session = self
            .state
            .lock()
            .map_err(|_| "文件粉碎状态锁不可用。")?
            .session
            .clone()
            .ok_or_else(|| "文件粉碎扫描已过期，请重新扫描。".to_owned())?;
        if session.id != scan_id {
            return Err("文件粉碎扫描会话已变化，请重新扫描。".to_owned());
        }
        let mut selected = Vec::new();
        let mut seen = HashSet::new();
        for id in ids {
            if !seen.insert(id) {
                continue;
            }
            selected.push(
                session
                    .selections
                    .get(id)
                    .cloned()
                    .ok_or_else(|| "所选粉碎项不属于当前扫描，请重新扫描。".to_owned())?,
            );
        }
        let mut files = Vec::new();
        let mut directories = Vec::new();
        let depth_limited = session.depth_limited;
        let mut seen_files = HashSet::new();
        for selection in selected {
            for file in selection.files {
                if seen_files.insert(file.path.clone()) {
                    files.push(file);
                }
            }
            directories.extend(selection.directories);
        }
        let total_bytes = files.iter().map(|file| file.identity.size).sum();
        let total_files = files.len();
        let mut result = KuduShredResult::default();
        for (index, record) in files.iter().enumerate() {
            if cancellation.is_cancelled() {
                result.cancelled = true;
                break;
            }
            progress(KuduShredProgress {
                current_path: record.path.to_string_lossy().into_owned(),
                files_completed: index,
                total_files,
                bytes_completed: result.bytes_overwritten,
                total_bytes,
            });
            match overwrite_and_remove(record, cancellation) {
                Ok(()) => {
                    result.shredded_files += 1;
                    result.bytes_overwritten = result
                        .bytes_overwritten
                        .saturating_add(record.identity.size);
                }
                Err(error) => {
                    result.failed_files += 1;
                    if error == "文件粉碎已取消；部分覆写文件已保留。" {
                        result.cancelled = true;
                    }
                    result.errors.push(KuduShredError {
                        path: record.path.to_string_lossy().into_owned(),
                        reason: error,
                    });
                    if result.cancelled {
                        break;
                    }
                }
            }
        }
        result.depth_limited = depth_limited;
        if !result.cancelled {
            directories
                .sort_by_key(|directory| std::cmp::Reverse(directory.path.components().count()));
            let mut seen_directories = HashSet::new();
            directories.retain(|directory| seen_directories.insert(directory.path.clone()));
            for directory in directories {
                if cancellation.is_cancelled() {
                    result.cancelled = true;
                    break;
                }
                if is_protected_path(&directory.path) {
                    continue;
                }
                match DirectoryIdentity::from_path(&directory.path) {
                    Ok(identity) if identity == directory.identity => {}
                    _ => {
                        result.errors.push(KuduShredError {
                            path: directory.path.to_string_lossy().into_owned(),
                            reason: "目录身份已变化；为避免移除其他目录，保留该路径。".to_owned(),
                        });
                        continue;
                    }
                }
                match fs::remove_dir(&directory.path) {
                    Ok(()) => {}
                    Err(error)
                        if error.raw_os_error()
                            == Some(windows::Win32::Foundation::ERROR_DIR_NOT_EMPTY.0 as i32)
                            || error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => result.errors.push(KuduShredError {
                        path: directory.path.to_string_lossy().into_owned(),
                        reason: format!("无法移除空目录：{error}"),
                    }),
                }
            }
        }
        progress(KuduShredProgress {
            current_path: String::new(),
            files_completed: result.shredded_files + result.failed_files,
            total_files,
            bytes_completed: result.bytes_overwritten,
            total_bytes,
        });
        Ok(result)
    }
}

fn collect_directory(
    root: &Path,
    cancellation: &CancellationToken,
    max_files: usize,
) -> Result<(Vec<FileRecord>, Vec<DirectoryRecord>, bool), String> {
    let mut walk = ScanWalk {
        files: Vec::new(),
        directories: Vec::new(),
        depth_limited: false,
        visited: 0,
        max_files,
    };
    collect_recursive(root, 0, cancellation, &mut walk)?;
    Ok((walk.files, walk.directories, walk.depth_limited))
}

struct ScanWalk {
    files: Vec<FileRecord>,
    directories: Vec<DirectoryRecord>,
    depth_limited: bool,
    visited: usize,
    max_files: usize,
}

fn collect_recursive(
    directory: &Path,
    depth: usize,
    cancellation: &CancellationToken,
    walk: &mut ScanWalk,
) -> Result<(), String> {
    if depth >= MAX_DEPTH {
        walk.depth_limited = true;
        return Ok(());
    }
    if cancellation.is_cancelled() {
        return Err("文件粉碎扫描已取消。".to_owned());
    }
    let metadata = fs::symlink_metadata(directory).map_err(|error| error.to_string())?;
    if !metadata.is_dir() || is_reparse(&metadata) || is_protected_path(directory) {
        return Ok(());
    }
    let iterator = match fs::read_dir(directory) {
        Ok(iterator) => iterator,
        Err(_) => return Ok(()),
    };
    let Ok(identity) = DirectoryIdentity::from_path(directory) else {
        return Ok(());
    };
    walk.directories.push(DirectoryRecord {
        path: directory.to_path_buf(),
        identity,
    });
    for entry in iterator {
        if walk.visited > walk.max_files {
            return Err("目录文件数超过 100000 项限制；请缩小选择范围。".to_owned());
        }
        if cancellation.is_cancelled() {
            return Err("文件粉碎扫描已取消。".to_owned());
        }
        let Ok(entry) = entry else { continue };
        let path = entry.path();
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        if is_reparse(&metadata) {
            continue;
        }
        if metadata.is_dir() {
            if !is_protected_path(&path) {
                collect_recursive(&path, depth + 1, cancellation, walk)?;
            }
        } else if metadata.is_file() {
            if let Ok(identity) = FileIdentity::from_path(&path) {
                walk.files.push(FileRecord { path, identity });
                walk.visited += 1;
            }
        }
    }
    Ok(())
}

fn overwrite_and_remove(
    record: &FileRecord,
    cancellation: &CancellationToken,
) -> Result<(), String> {
    use std::io::{Seek, SeekFrom, Write};
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(&record.path)
        .map_err(|error| format!("无法以独占读写方式打开文件：{error}"))?;
    let opened = FileIdentity::from_open_file(&file)?;
    if opened != record.identity {
        return Err("扫描后文件身份、大小或时间已变化；未覆写。".to_owned());
    }
    let mut buffer = vec![0u8; CHUNK_SIZE];
    let mut offset = 0u64;
    while offset < record.identity.size {
        if cancellation.is_cancelled() {
            return Err("文件粉碎已取消；部分覆写文件已保留。".to_owned());
        }
        let len = (record.identity.size - offset).min(CHUNK_SIZE as u64) as usize;
        getrandom::fill(&mut buffer[..len])
            .map_err(|error| format!("无法生成覆写数据：{error}"))?;
        file.seek(SeekFrom::Start(offset))
            .map_err(|error| error.to_string())?;
        file.write_all(&buffer[..len])
            .map_err(|error| format!("随机覆写失败：{error}"))?;
        offset += len as u64;
    }
    file.sync_data()
        .map_err(|error| format!("随机覆写同步失败：{error}"))?;
    buffer.fill(0);
    offset = 0;
    while offset < record.identity.size {
        if cancellation.is_cancelled() {
            return Err("文件粉碎已取消；部分覆写文件已保留。".to_owned());
        }
        let len = (record.identity.size - offset).min(buffer.len() as u64) as usize;
        file.seek(SeekFrom::Start(offset))
            .map_err(|error| error.to_string())?;
        file.write_all(&buffer[..len])
            .map_err(|error| format!("零值覆写失败：{error}"))?;
        offset += len as u64;
    }
    file.sync_data()
        .map_err(|error| format!("零值覆写同步失败：{error}"))?;
    drop(file);
    let current = FileIdentity::from_path(&record.path)?;
    if current.volume != record.identity.volume
        || current.index != record.identity.index
        || current.links != 1
        || current.size != record.identity.size
    {
        return Err("覆写后文件路径身份变化；文件保留，未删除。".to_owned());
    }
    fs::remove_file(&record.path).map_err(|error| format!("已覆写但无法删除文件：{error}"))
}

fn is_reparse(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT.0
        != 0
}

fn is_protected_path(path: &Path) -> bool {
    let normalized = path
        .components()
        .filter_map(|component| match component {
            Component::Normal(name) => Some(name.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect::<Vec<_>>();
    if normalized.is_empty() || normalized.len() <= 1 {
        return true;
    }
    let win32 = [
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
    ];
    let generic = [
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
    let user_roots = [
        "desktop",
        "documents",
        "downloads",
        "pictures",
        "videos",
        "music",
        "onedrive",
    ];
    if normalized.iter().any(|part| win32.contains(&part.as_str())) {
        return true;
    }
    let name = normalized.last().map(String::as_str).unwrap_or_default();
    if generic.contains(&name) {
        return true;
    }
    let profile = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from));
    if profile.as_ref().is_some_and(|profile| {
        path.to_string_lossy()
            .eq_ignore_ascii_case(&profile.to_string_lossy())
    }) {
        return true;
    }
    if user_roots.contains(&name) {
        if let (Some(profile), Some(parent)) = (profile, path.parent()) {
            if parent
                .to_string_lossy()
                .eq_ignore_ascii_case(&profile.to_string_lossy())
            {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{
        is_protected_path, overwrite_and_remove, FileIdentity, FileRecord, WindowsKuduFileShredder,
    };
    use app_core::cancellation::CancellationToken;
    use app_core::kudu_file_shredder::{
        KuduFileShredderProvider, KuduShredProgress, KUDU_FILE_SHREDDER_CONFIRMATION,
    };
    use app_core::operation_id::OperationId;
    use std::fs;

    #[test]
    fn blocks_system_and_profile_root_paths_but_allows_regular_user_files() {
        let profile = std::env::var_os("USERPROFILE")
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(std::path::PathBuf::from))
            .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Users\Alice"));
        let protected_documents = profile.join("Documents");
        assert!(is_protected_path(std::path::Path::new(
            r"C:\Windows\System32"
        )));
        assert!(is_protected_path(&protected_documents));
        assert!(is_protected_path(std::path::Path::new(
            r"C:\Users\Alice\AppData"
        )));
        assert!(!is_protected_path(std::path::Path::new(
            r"C:\Users\Alice\work\report.txt"
        )));
    }

    #[test]
    fn completed_two_pass_overwrite_removes_only_the_captured_temporary_file() {
        let directory =
            std::env::temp_dir().join(format!("anti-defender-shred-{}", OperationId::new()));
        fs::create_dir(&directory).unwrap();
        let path = directory.join("target.bin");
        fs::write(&path, b"temporary test payload").unwrap();
        let record = FileRecord {
            identity: FileIdentity::from_path(&path).unwrap(),
            path: path.clone(),
        };
        overwrite_and_remove(&record, &CancellationToken::default()).unwrap();
        assert!(!path.exists());
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn cancellation_before_overwrite_preserves_the_original_file() {
        let directory =
            std::env::temp_dir().join(format!("anti-defender-shred-cancel-{}", OperationId::new()));
        fs::create_dir(&directory).unwrap();
        let path = directory.join("target.bin");
        let original = vec![0x5a; 8192];
        fs::write(&path, &original).unwrap();
        let record = FileRecord {
            identity: FileIdentity::from_path(&path).unwrap(),
            path: path.clone(),
        };
        let cancellation = CancellationToken::default();
        cancellation.cancel();
        assert!(overwrite_and_remove(&record, &cancellation).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
        fs::remove_file(path).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn empty_selected_directory_can_be_removed_only_after_exact_confirmation() {
        let directory =
            std::env::temp_dir().join(format!("anti-defender-shred-empty-{}", OperationId::new()));
        fs::create_dir(&directory).unwrap();
        let provider = WindowsKuduFileShredder::default();
        let scan = provider
            .scan_paths(
                std::slice::from_ref(&directory),
                &CancellationToken::default(),
                &|_| {},
            )
            .unwrap();
        assert_eq!(scan.entries[0].file_count, 0);
        let result = provider
            .shred_selected(
                &scan.scan_id,
                &[scan.entries[0].id.clone()],
                true,
                KUDU_FILE_SHREDDER_CONFIRMATION,
                &CancellationToken::default(),
                &|_: KuduShredProgress| {},
            )
            .unwrap();
        assert_eq!(result.shredded_files, 0);
        assert!(!directory.exists());
    }
}
