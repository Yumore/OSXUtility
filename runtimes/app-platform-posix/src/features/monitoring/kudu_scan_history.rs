use app_core::kudu_history::{
    validate_entry, KuduScanHistoryStore, ScanHistoryEntry, SCAN_HISTORY_MAX_ENTRIES,
};
use serde_json::Value;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_HISTORY_BYTES: u64 = 4 * 1024 * 1024;
const HISTORY_LOCK_TIMEOUT: Duration = Duration::from_secs(5);
const HISTORY_LOCK_RETRY: Duration = Duration::from_millis(10);
static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);

/// POSIX Kudu scan history stored beside the Kudu settings file.
#[derive(Default)]
pub struct PosixKuduScanHistory;

impl KuduScanHistoryStore for PosixKuduScanHistory {
    fn load(&self) -> Result<Vec<ScanHistoryEntry>, String> {
        let Some(directory) = data_directory(false)? else {
            return Ok(Vec::new());
        };
        let Some(bytes) = read_history_file(&directory.join("history.json"))? else {
            return Ok(Vec::new());
        };
        let entries = parse_history_array(&bytes)?
            .into_iter()
            .filter_map(|value| serde_json::from_value::<ScanHistoryEntry>(value).ok())
            .filter(|entry| validate_entry(entry).is_ok())
            .take(SCAN_HISTORY_MAX_ENTRIES)
            .collect();
        Ok(entries)
    }

    fn record(&self, entry: ScanHistoryEntry) -> Result<(), String> {
        validate_entry(&entry)?;
        let directory =
            data_directory(true)?.ok_or_else(|| "无法创建 Kudu 扫描历史目录。".to_owned())?;
        let _lock = acquire_history_lock(&directory)?;
        let path = directory.join("history.json");
        let mut entries = match read_history_file(&path)? {
            Some(bytes) => parse_history_array(&bytes)?,
            None => Vec::new(),
        };
        entries.insert(
            0,
            serde_json::to_value(entry)
                .map_err(|error| format!("序列化 Kudu 扫描历史失败：{error}"))?,
        );
        entries.truncate(SCAN_HISTORY_MAX_ENTRIES);
        let bytes = serde_json::to_vec_pretty(&entries)
            .map_err(|error| format!("序列化 Kudu 扫描历史失败：{error}"))?;
        if bytes.len() as u64 > MAX_HISTORY_BYTES {
            return Err("Kudu 扫描历史超过 4 MiB 上限，未写入记录。".to_owned());
        }
        write_history_atomically(&directory, &path, &bytes)
    }
}

fn data_directory(create: bool) -> Result<Option<PathBuf>, String> {
    let directory = super::kudu_config::kudu_data_directory()?;
    if !directory.is_absolute() {
        return Err("Kudu 用户数据目录必须是绝对路径。".to_owned());
    }
    if directory == Path::new("/") {
        return Err("拒绝将文件系统根目录用作 Kudu 用户数据目录。".to_owned());
    }
    if directory
        .components()
        .any(|component| !matches!(component, Component::RootDir | Component::Normal(_)))
    {
        return Err("Kudu 用户数据目录包含不安全的路径组件。".to_owned());
    }

    let mut current = PathBuf::from("/");
    let mut components = directory.components().peekable();
    while let Some(component) = components.next() {
        let name = match component {
            Component::RootDir => continue,
            Component::Normal(name) => name,
            _ => return Err("Kudu 用户数据目录包含不安全的路径组件。".to_owned()),
        };
        current.push(name);
        let is_final = components.peek().is_none();
        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if !metadata.is_dir() || metadata.file_type().is_symlink() {
                    return Err("Kudu 用户数据路径包含非目录或符号链接。".to_owned());
                }
                if metadata.mode() & 0o022 != 0 {
                    return Err("Kudu 用户数据路径的父目录允许其他用户写入。".to_owned());
                }
                if is_final {
                    validate_data_directory(&metadata)?;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && !create => {
                return Ok(None);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                match fs::create_dir(&current) {
                    Ok(()) => fs::set_permissions(&current, fs::Permissions::from_mode(0o700))
                        .map_err(|error| format!("设置 Kudu 用户数据目录权限失败：{error}"))?,
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(error) => {
                        return Err(format!("创建 Kudu 用户数据目录失败：{error}"));
                    }
                }
                let metadata = fs::symlink_metadata(&current)
                    .map_err(|error| format!("检查 Kudu 用户数据目录失败：{error}"))?;
                if !metadata.is_dir() || metadata.file_type().is_symlink() {
                    return Err("Kudu 用户数据路径包含非目录或符号链接。".to_owned());
                }
                if metadata.mode() & 0o022 != 0 {
                    return Err("Kudu 用户数据路径的父目录允许其他用户写入。".to_owned());
                }
                if is_final {
                    validate_data_directory(&metadata)?;
                }
            }
            Err(error) => return Err(format!("检查 Kudu 用户数据目录失败：{error}")),
        }
    }

    let metadata = fs::symlink_metadata(&directory)
        .map_err(|error| format!("检查 Kudu 用户数据目录失败：{error}"))?;
    validate_data_directory(&metadata)?;
    Ok(Some(directory))
}

fn validate_data_directory(metadata: &fs::Metadata) -> Result<(), String> {
    // SAFETY: geteuid takes no pointers and has no preconditions.
    let current_uid = unsafe { libc::geteuid() };
    if !metadata.is_dir() || metadata.file_type().is_symlink() || metadata.uid() != current_uid {
        return Err("Kudu 用户数据目录类型或所有者不安全。".to_owned());
    }
    if metadata.mode() & 0o022 != 0 {
        return Err("Kudu 用户数据目录允许其他用户写入。".to_owned());
    }
    Ok(())
}

fn read_history_file(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let before = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("检查 Kudu 扫描历史失败：{error}")),
    };
    validate_history_metadata(&before)?;
    if before.len() > MAX_HISTORY_BYTES {
        return Err("Kudu 扫描历史超过 4 MiB 上限。".to_owned());
    }

    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(path)
        .map_err(|error| format!("打开 Kudu 扫描历史失败：{error}"))?;
    let opened = file
        .metadata()
        .map_err(|error| format!("检查 Kudu 扫描历史失败：{error}"))?;
    validate_history_metadata(&opened)?;
    if opened.dev() != before.dev() || opened.ino() != before.ino() {
        return Err("Kudu 扫描历史在读取期间发生变化，拒绝读取。".to_owned());
    }
    if opened.len() > MAX_HISTORY_BYTES {
        return Err("Kudu 扫描历史超过 4 MiB 上限。".to_owned());
    }
    make_private_file(&file, &opened, "Kudu 扫描历史")?;
    let mut bytes = Vec::with_capacity(opened.len() as usize);
    Read::by_ref(&mut file)
        .take(MAX_HISTORY_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("读取 Kudu 扫描历史失败：{error}"))?;
    if bytes.len() as u64 > MAX_HISTORY_BYTES {
        return Err("Kudu 扫描历史超过 4 MiB 上限。".to_owned());
    }
    Ok(Some(bytes))
}

fn validate_history_metadata(metadata: &fs::Metadata) -> Result<(), String> {
    // SAFETY: geteuid takes no pointers and has no preconditions.
    let current_uid = unsafe { libc::geteuid() };
    if !metadata.is_file()
        || metadata.file_type().is_symlink()
        || metadata.uid() != current_uid
        || metadata.nlink() != 1
    {
        return Err("Kudu 扫描历史不是当前用户拥有的普通文件。".to_owned());
    }
    Ok(())
}

fn make_private_file(file: &File, metadata: &fs::Metadata, label: &str) -> Result<(), String> {
    if metadata.mode() & 0o077 != 0 {
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|error| format!("限制{label}文件权限失败：{error}"))?;
    }
    let verified = file
        .metadata()
        .map_err(|error| format!("复核{label}文件权限失败：{error}"))?;
    if !verified.is_file()
        || verified.uid() != metadata.uid()
        || verified.nlink() != 1
        || verified.mode() & 0o077 != 0
    {
        return Err(format!("{label}文件所有者或权限不安全。"));
    }
    Ok(())
}

fn parse_history_array(bytes: &[u8]) -> Result<Vec<Value>, String> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("解析 Kudu 扫描历史失败：{error}"))?;
    value
        .as_array()
        .cloned()
        .ok_or_else(|| "Kudu 扫描历史不是数组。".to_owned())
}

struct HistoryLock {
    _file: File,
    _process: MutexGuard<'static, ()>,
}

fn acquire_history_lock(directory: &Path) -> Result<HistoryLock, String> {
    static PROCESS_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    let process = PROCESS_LOCK.get_or_init(|| Mutex::new(()));
    let process_guard = process
        .lock()
        .map_err(|_| "Kudu 扫描历史进程内锁已损坏。".to_owned())?;
    let path = directory.join("history.lock");
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(&path)
        .map_err(|error| format!("打开 Kudu 扫描历史锁失败：{error}"))?;
    let metadata = file
        .metadata()
        .map_err(|error| format!("检查 Kudu 扫描历史锁失败：{error}"))?;
    validate_history_metadata(&metadata)
        .map_err(|_| "Kudu 扫描历史锁不是当前用户拥有的普通文件。".to_owned())?;
    make_private_file(&file, &metadata, "Kudu 扫描历史锁")?;

    let started = Instant::now();
    loop {
        // SAFETY: flock operates on this open regular-file descriptor and takes no pointers.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            return Ok(HistoryLock {
                _file: file,
                _process: process_guard,
            });
        }
        let error = std::io::Error::last_os_error();
        if error.kind() == std::io::ErrorKind::Interrupted {
            continue;
        }
        if error.kind() != std::io::ErrorKind::WouldBlock {
            return Err(format!("获取 Kudu 扫描历史锁失败：{error}"));
        }
        if started.elapsed() >= HISTORY_LOCK_TIMEOUT {
            return Err("Kudu 扫描历史正由另一进程更新，请稍后重试。".to_owned());
        }
        std::thread::sleep(HISTORY_LOCK_RETRY);
    }
}

fn write_history_atomically(directory: &Path, path: &Path, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() as u64 > MAX_HISTORY_BYTES {
        return Err("Kudu 扫描历史超过 4 MiB 上限，未写入记录。".to_owned());
    }
    let original = match fs::symlink_metadata(path) {
        Ok(metadata) => {
            validate_history_metadata(&metadata)?;
            Some(metadata)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("检查 Kudu 扫描历史失败：{error}")),
    };

    let temp_path = temporary_history_path(directory)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(&temp_path)
        .map_err(|error| format!("创建 Kudu 扫描历史临时文件失败：{error}"))?;
    let write_result = (|| {
        file.write_all(bytes)
            .map_err(|error| format!("写入 Kudu 扫描历史失败：{error}"))?;
        file.sync_all()
            .map_err(|error| format!("同步 Kudu 扫描历史失败：{error}"))?;
        drop(file);

        ensure_history_destination_identity(path, original.as_ref())?;
        fs::rename(&temp_path, path).map_err(|error| format!("替换 Kudu 扫描历史失败：{error}"))?;
        File::open(directory)
            .and_then(|directory| directory.sync_all())
            .map_err(|error| format!("同步 Kudu 扫描历史目录失败：{error}"))
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    write_result
}

fn ensure_history_destination_identity(
    path: &Path,
    original: Option<&fs::Metadata>,
) -> Result<(), String> {
    let current = match fs::symlink_metadata(path) {
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("复核 Kudu 扫描历史失败：{error}")),
    };
    match (original, current.as_ref()) {
        (None, None) => Ok(()),
        (Some(original), Some(current))
            if current.is_file()
                && !current.file_type().is_symlink()
                && current.uid() == original.uid()
                && current.dev() == original.dev()
                && current.ino() == original.ino()
                && current.nlink() == 1 =>
        {
            Ok(())
        }
        _ => Err("Kudu 扫描历史在写入期间发生变化，拒绝替换。".to_owned()),
    }
}

fn temporary_history_path(directory: &Path) -> Result<PathBuf, String> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("读取系统时间失败：{error}"))?
        .as_nanos();
    let sequence = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    Ok(directory.join(format!(
        ".history.{}.{}.{}.tmp",
        std::process::id(),
        timestamp,
        sequence
    )))
}
