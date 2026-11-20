use app_core::kudu_config::KuduSettingsProvider;
use app_core::kudu_history::{
    clear_authorized, valid_receipt_id, validate_cleanup_receipt, validate_entry, CleanupReceipt,
    CleanupReceiptDetailsPage, KuduCleanupReceiptStore, KuduScanHistoryStore, ScanHistoryEntry,
    SCAN_HISTORY_MAX_ENTRIES,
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
const MAX_RECEIPT_INDEX_BYTES: u64 = 4 * 1024 * 1024;
const MAX_RECEIPT_DETAIL_BYTES: u64 = 32 * 1024 * 1024;
const MAX_CLEANUP_RECEIPTS: usize = 100;
const RECEIPT_DETAIL_PAGE_SIZE: usize = 50;
const HISTORY_LOCK_TIMEOUT: Duration = Duration::from_secs(5);
const HISTORY_LOCK_RETRY: Duration = Duration::from_millis(10);
static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);

/// POSIX Kudu scan history stored beside the Kudu settings file.
#[derive(Default)]
pub struct PosixKuduScanHistory {
    settings: Option<std::sync::Arc<dyn KuduSettingsProvider>>,
}

impl PosixKuduScanHistory {
    pub fn with_settings(settings: std::sync::Arc<dyn KuduSettingsProvider>) -> Self {
        Self {
            settings: Some(settings),
        }
    }

    fn path_logging_enabled(&self) -> bool {
        self.settings
            .as_ref()
            .and_then(|settings| settings.read_config().ok().flatten())
            .and_then(|config| {
                config
                    .pointer("/settings/cleaner/keepDeletionLog")
                    .and_then(Value::as_bool)
            })
            .unwrap_or(false)
    }
}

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

impl KuduCleanupReceiptStore for PosixKuduScanHistory {
    fn load_cleanup_receipts(&self) -> Result<Vec<CleanupReceipt>, String> {
        let Some(directory) = receipt_directory(false)? else {
            return Ok(Vec::new());
        };
        let _lock = acquire_named_history_lock(&directory, "receipts.lock", "Kudu 清理收据")?;
        load_receipt_index(&directory)
    }

    fn load_cleanup_receipt_details(
        &self,
        id: &str,
        page: usize,
    ) -> Result<CleanupReceiptDetailsPage, String> {
        if !valid_receipt_id(id) {
            return Err("清理收据 ID 无效。".to_owned());
        }
        let directory =
            receipt_directory(false)?.ok_or_else(|| "找不到这条 Kudu 清理收据。".to_owned())?;
        let _lock = acquire_named_history_lock(&directory, "receipts.lock", "Kudu 清理收据")?;
        let path = directory.join(format!("{id}.json"));
        let bytes = read_private_file(&path, MAX_RECEIPT_DETAIL_BYTES, "Kudu 清理收据详情")?
            .ok_or_else(|| "找不到这条 Kudu 清理收据详情。".to_owned())?;
        let receipt: CleanupReceipt = serde_json::from_slice(&bytes)
            .map_err(|error| format!("解析 Kudu 清理收据详情失败：{error}"))?;
        if receipt.id != id {
            return Err("Kudu 清理收据详情 ID 与文件名不一致。".to_owned());
        }
        validate_cleanup_receipt(&receipt, true)?;
        let offset = page.saturating_mul(RECEIPT_DETAIL_PAGE_SIZE);
        let total = receipt.details.len();
        let items = receipt
            .details
            .into_iter()
            .skip(offset)
            .take(RECEIPT_DETAIL_PAGE_SIZE)
            .collect();
        Ok(CleanupReceiptDetailsPage { items, total })
    }

    fn clear_cleanup_receipts(&self, confirmed: bool) -> Result<(), String> {
        if !clear_authorized(confirmed) {
            return Err("清除 Kudu 清理收据需要明确确认。".to_owned());
        }
        let Some(directory) = receipt_directory(false)? else {
            return Ok(());
        };
        let _lock = acquire_named_history_lock(&directory, "receipts.lock", "Kudu 清理收据")?;
        let mut detail_paths = Vec::new();
        for entry in fs::read_dir(&directory)
            .map_err(|error| format!("读取 Kudu 清理收据目录失败：{error}"))?
        {
            let entry = entry.map_err(|error| format!("读取 Kudu 清理收据目录失败：{error}"))?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            if name == "receipts.json" {
                continue;
            }
            let Some(id) = name.strip_suffix(".json") else {
                continue;
            };
            if !valid_receipt_id(id) {
                continue;
            }
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path)
                .map_err(|error| format!("检查 Kudu 清理收据详情失败：{error}"))?;
            validate_private_file_metadata(&metadata, "Kudu 清理收据详情")?;
            detail_paths.push(path);
        }
        let index_path = directory.join("receipts.json");
        write_private_file_atomically(
            &directory,
            &index_path,
            b"[]",
            MAX_RECEIPT_INDEX_BYTES,
            "Kudu 清理收据索引",
            false,
        )?;
        for path in detail_paths {
            fs::remove_file(path)
                .map_err(|error| format!("清空索引后删除 Kudu 清理收据详情失败：{error}"))?;
        }
        Ok(())
    }

    fn record_cleanup_receipt(
        &self,
        mut receipt: CleanupReceipt,
    ) -> Result<CleanupReceipt, String> {
        let directory =
            receipt_directory(true)?.ok_or_else(|| "无法创建 Kudu 清理收据目录。".to_owned())?;
        let _lock = acquire_named_history_lock(&directory, "receipts.lock", "Kudu 清理收据")?;
        receipt.path_logging = self.path_logging_enabled();
        if !receipt.path_logging {
            scrub_receipt_paths(&mut receipt);
        }
        validate_cleanup_receipt(&receipt, true)?;

        let mut entries = load_receipt_index(&directory)?;
        if entries.iter().any(|entry| entry.id == receipt.id) {
            return Err("Kudu 清理收据 ID 已存在，已拒绝覆盖。".to_owned());
        }
        let detail_path = directory.join(format!("{}.json", receipt.id));
        let detail_bytes = serde_json::to_vec(&receipt)
            .map_err(|error| format!("编码 Kudu 清理收据失败：{error}"))?;
        if detail_bytes.len() as u64 > MAX_RECEIPT_DETAIL_BYTES {
            return Err("Kudu 清理收据详情超过 32 MiB 上限。".to_owned());
        }
        write_private_file_atomically(
            &directory,
            &detail_path,
            &detail_bytes,
            MAX_RECEIPT_DETAIL_BYTES,
            "Kudu 清理收据详情",
            true,
        )?;

        let mut summary = receipt.clone();
        summary.details.clear();
        entries.insert(0, summary);
        entries.truncate(MAX_CLEANUP_RECEIPTS);
        let index_bytes = serde_json::to_vec_pretty(&entries)
            .map_err(|error| format!("编码 Kudu 清理收据索引失败：{error}"))?;
        if index_bytes.len() as u64 > MAX_RECEIPT_INDEX_BYTES {
            let _ = fs::remove_file(&detail_path);
            return Err("Kudu 清理收据索引超过 4 MiB 上限。".to_owned());
        }
        let index_path = directory.join("receipts.json");
        if let Err(error) = write_private_file_atomically(
            &directory,
            &index_path,
            &index_bytes,
            MAX_RECEIPT_INDEX_BYTES,
            "Kudu 清理收据索引",
            false,
        ) {
            let _ = fs::remove_file(&detail_path);
            return Err(error);
        }
        prune_receipt_details(&directory, &entries);
        Ok(receipt)
    }

    fn export_cleanup_receipt(&self, id: &str, destination: &Path) -> Result<(), String> {
        if !valid_receipt_id(id) {
            return Err("清理收据 ID 无效。".to_owned());
        }
        let directory =
            receipt_directory(false)?.ok_or_else(|| "找不到这条 Kudu 清理收据详情。".to_owned())?;
        let _lock = acquire_named_history_lock(&directory, "receipts.lock", "Kudu 清理收据")?;
        let bytes = read_private_file(
            &directory.join(format!("{id}.json")),
            MAX_RECEIPT_DETAIL_BYTES,
            "Kudu 清理收据详情",
        )?
        .ok_or_else(|| "找不到这条 Kudu 清理收据详情。".to_owned())?;
        let mut receipt: CleanupReceipt = serde_json::from_slice(&bytes)
            .map_err(|error| format!("解析 Kudu 清理收据详情失败：{error}"))?;
        if receipt.id != id {
            return Err("Kudu 清理收据详情 ID 与文件名不一致。".to_owned());
        }
        receipt.path_logging = self.path_logging_enabled();
        if !receipt.path_logging {
            scrub_receipt_paths(&mut receipt);
        }
        validate_cleanup_receipt(&receipt, true)?;
        let destination = validate_receipt_export_destination(&directory, destination)?;
        let parent = destination
            .parent()
            .ok_or_else(|| "清理收据导出目录无效。".to_owned())?;
        let json = serde_json::to_vec_pretty(&receipt)
            .map_err(|error| format!("编码清理收据 JSON 失败：{error}"))?;
        write_private_file_atomically(
            parent,
            &destination,
            &json,
            MAX_RECEIPT_DETAIL_BYTES,
            "Kudu 清理收据导出",
            false,
        )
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

fn receipt_directory(create: bool) -> Result<Option<PathBuf>, String> {
    let Some(data) = data_directory(create)? else {
        return Ok(None);
    };
    let directory = data.join("cleanup-receipts");
    match fs::symlink_metadata(&directory) {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && !create => {
            return Ok(None);
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            match fs::create_dir(&directory) {
                Ok(()) => fs::set_permissions(&directory, fs::Permissions::from_mode(0o700))
                    .map_err(|error| format!("限制 Kudu 清理收据目录权限失败：{error}"))?,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(format!("创建 Kudu 清理收据目录失败：{error}")),
            }
        }
        Err(error) => return Err(format!("检查 Kudu 清理收据目录失败：{error}")),
    }
    validate_receipt_directory_permissions(&directory)?;
    Ok(Some(directory))
}

fn validate_receipt_directory_permissions(directory: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(directory)
        .map_err(|error| format!("检查 Kudu 清理收据目录失败：{error}"))?;
    // SAFETY: geteuid takes no pointers and has no preconditions.
    let current_uid = unsafe { libc::geteuid() };
    if !metadata.is_dir() || metadata.file_type().is_symlink() || metadata.uid() != current_uid {
        return Err("Kudu 清理收据目录类型或所有者不安全。".to_owned());
    }
    if metadata.mode() & 0o077 != 0 {
        fs::set_permissions(directory, fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("限制 Kudu 清理收据目录权限失败：{error}"))?;
        let verified = fs::symlink_metadata(directory)
            .map_err(|error| format!("复核 Kudu 清理收据目录失败：{error}"))?;
        if !verified.is_dir()
            || verified.file_type().is_symlink()
            || verified.uid() != current_uid
            || verified.mode() & 0o077 != 0
        {
            return Err("Kudu 清理收据目录权限仍不安全。".to_owned());
        }
    }
    Ok(())
}

fn read_history_file(path: &Path) -> Result<Option<Vec<u8>>, String> {
    read_private_file(path, MAX_HISTORY_BYTES, "Kudu 扫描历史")
}

fn read_private_file(path: &Path, max_bytes: u64, label: &str) -> Result<Option<Vec<u8>>, String> {
    let before = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("检查{label}失败：{error}")),
    };
    validate_private_file_metadata(&before, label)?;
    if before.len() > max_bytes {
        return Err(format!("{label}超过大小上限。"));
    }

    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(path)
        .map_err(|error| format!("打开{label}失败：{error}"))?;
    let opened = file
        .metadata()
        .map_err(|error| format!("检查{label}失败：{error}"))?;
    validate_private_file_metadata(&opened, label)?;
    if opened.dev() != before.dev() || opened.ino() != before.ino() {
        return Err(format!("{label}在读取期间发生变化，拒绝读取。"));
    }
    if opened.len() > max_bytes {
        return Err(format!("{label}超过大小上限。"));
    }
    make_private_file(&file, &opened, label)?;
    let mut bytes = Vec::with_capacity(opened.len() as usize);
    Read::by_ref(&mut file)
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| format!("读取{label}失败：{error}"))?;
    if bytes.len() as u64 > max_bytes {
        return Err(format!("{label}超过大小上限。"));
    }
    Ok(Some(bytes))
}

fn validate_private_file_metadata(metadata: &fs::Metadata, label: &str) -> Result<(), String> {
    // SAFETY: geteuid takes no pointers and has no preconditions.
    let current_uid = unsafe { libc::geteuid() };
    if !metadata.is_file()
        || metadata.file_type().is_symlink()
        || metadata.uid() != current_uid
        || metadata.nlink() != 1
    {
        return Err(format!("{label}不是当前用户拥有的普通文件。"));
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
    parse_json_array(bytes, "Kudu 扫描历史")
}

fn parse_json_array(bytes: &[u8], label: &str) -> Result<Vec<Value>, String> {
    let value: Value =
        serde_json::from_slice(bytes).map_err(|error| format!("解析{label}失败：{error}"))?;
    value
        .as_array()
        .cloned()
        .ok_or_else(|| format!("{label}不是数组。"))
}

fn load_receipt_index(directory: &Path) -> Result<Vec<CleanupReceipt>, String> {
    let Some(bytes) = read_private_file(
        &directory.join("receipts.json"),
        MAX_RECEIPT_INDEX_BYTES,
        "Kudu 清理收据索引",
    )?
    else {
        return Ok(Vec::new());
    };
    Ok(parse_json_array(&bytes, "Kudu 清理收据索引")?
        .into_iter()
        .filter_map(|value| serde_json::from_value::<CleanupReceipt>(value).ok())
        .filter(|receipt| validate_cleanup_receipt(receipt, false).is_ok())
        .take(MAX_CLEANUP_RECEIPTS)
        .collect())
}

fn scrub_receipt_paths(receipt: &mut CleanupReceipt) {
    for detail in &mut receipt.details {
        detail.path = None;
    }
}

fn prune_receipt_details(directory: &Path, retained: &[CleanupReceipt]) {
    let retained_ids = retained
        .iter()
        .map(|receipt| receipt.id.as_str())
        .collect::<Vec<_>>();
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let Some(id) = name.strip_suffix(".json") else {
            continue;
        };
        if name == "receipts.json" || !valid_receipt_id(id) || retained_ids.contains(&id) {
            continue;
        }
        let path = entry.path();
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        if validate_private_file_metadata(&metadata, "Kudu 清理收据详情").is_ok() {
            let _ = fs::remove_file(path);
        }
    }
}

fn validate_receipt_export_destination(
    receipt_directory: &Path,
    destination: &Path,
) -> Result<PathBuf, String> {
    if !destination.is_absolute() {
        return Err("清理收据导出路径必须是绝对路径。".to_owned());
    }
    let data_directory = receipt_directory
        .parent()
        .ok_or_else(|| "Kudu 清理收据数据目录无效。".to_owned())?
        .canonicalize()
        .map_err(|error| format!("检查 Kudu 用户数据目录失败：{error}"))?;
    let parent = destination
        .parent()
        .filter(|parent| parent.is_dir())
        .ok_or_else(|| "清理收据导出目录不存在。".to_owned())?
        .canonicalize()
        .map_err(|error| format!("检查清理收据导出目录失败：{error}"))?;
    let name = destination
        .file_name()
        .ok_or_else(|| "清理收据导出文件名无效。".to_owned())?;
    let destination = parent.join(name);
    if destination.starts_with(&data_directory) {
        return Err("清理收据不能导出到 Kudu 用户数据目录。".to_owned());
    }
    match fs::symlink_metadata(&destination) {
        Ok(metadata) => validate_private_file_metadata(&metadata, "清理收据导出目标")?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("检查清理收据导出目标失败：{error}")),
    }
    Ok(destination)
}

struct HistoryLock {
    _file: File,
    _process: MutexGuard<'static, ()>,
}

fn acquire_history_lock(directory: &Path) -> Result<HistoryLock, String> {
    acquire_named_history_lock(directory, "history.lock", "Kudu 扫描历史")
}

fn acquire_named_history_lock(
    directory: &Path,
    lock_file_name: &str,
    label: &str,
) -> Result<HistoryLock, String> {
    static PROCESS_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    let process = PROCESS_LOCK.get_or_init(|| Mutex::new(()));
    let process_guard = process
        .lock()
        .map_err(|_| format!("{label}进程内锁已损坏。"))?;
    let path = directory.join(lock_file_name);
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(&path)
        .map_err(|error| format!("打开{label}锁失败：{error}"))?;
    let metadata = file
        .metadata()
        .map_err(|error| format!("检查{label}锁失败：{error}"))?;
    validate_private_file_metadata(&metadata, &format!("{label}锁"))?;
    make_private_file(&file, &metadata, &format!("{label}锁"))?;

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
            return Err(format!("获取{label}锁失败：{error}"));
        }
        if started.elapsed() >= HISTORY_LOCK_TIMEOUT {
            return Err(format!("{label}正由另一进程更新，请稍后重试。"));
        }
        std::thread::sleep(HISTORY_LOCK_RETRY);
    }
}

fn write_history_atomically(directory: &Path, path: &Path, bytes: &[u8]) -> Result<(), String> {
    write_private_file_atomically(
        directory,
        path,
        bytes,
        MAX_HISTORY_BYTES,
        "Kudu 扫描历史",
        false,
    )
}

fn write_private_file_atomically(
    directory: &Path,
    path: &Path,
    bytes: &[u8],
    max_bytes: u64,
    label: &str,
    create_only: bool,
) -> Result<(), String> {
    if bytes.len() as u64 > max_bytes {
        return Err(format!("{label}超过大小上限，未写入。"));
    }
    let original = match fs::symlink_metadata(path) {
        Ok(metadata) => {
            validate_private_file_metadata(&metadata, label)?;
            if create_only {
                return Err(format!("{label}目标已存在，已拒绝覆盖。"));
            }
            Some(metadata)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("检查{label}失败：{error}")),
    };

    let temp_path = temporary_private_path(directory, path)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(&temp_path)
        .map_err(|error| format!("创建{label}临时文件失败：{error}"))?;
    let write_result = (|| {
        file.write_all(bytes)
            .map_err(|error| format!("写入{label}失败：{error}"))?;
        file.sync_all()
            .map_err(|error| format!("同步{label}失败：{error}"))?;
        drop(file);

        ensure_private_destination_identity(path, original.as_ref(), label)?;
        fs::rename(&temp_path, path).map_err(|error| format!("替换{label}失败：{error}"))?;
        File::open(directory)
            .and_then(|directory| directory.sync_all())
            .map_err(|error| format!("同步{label}目录失败：{error}"))
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    write_result
}

fn ensure_private_destination_identity(
    path: &Path,
    original: Option<&fs::Metadata>,
    label: &str,
) -> Result<(), String> {
    let current = match fs::symlink_metadata(path) {
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("复核{label}失败：{error}")),
    };
    if let Some(current) = current.as_ref() {
        validate_private_file_metadata(current, label)?;
    }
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
        _ => Err(format!("{label}在写入期间发生变化，拒绝替换。")),
    }
}

fn temporary_private_path(directory: &Path, destination: &Path) -> Result<PathBuf, String> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("读取系统时间失败：{error}"))?
        .as_nanos();
    let sequence = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("kudu-export");
    Ok(directory.join(format!(
        ".{name}.{}.{}.{}.tmp",
        std::process::id(),
        timestamp,
        sequence
    )))
}
