use app_core::kudu_history::{
    deletion_csv_record, filter_deletions, filter_deletions_all, normalized_deletion_query,
    validate_cleanup_receipt, validate_cloud_entry, validate_entry, CleanupReceipt,
    CleanupReceiptDetailsPage, CloudActionEntry, DeletedFileRecord, DeletionLogPage,
    DeletionLogQuery, DeletionOrigin, KuduHistoryProvider, ScanHistoryEntry,
    SCAN_HISTORY_MAX_ENTRIES,
};
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

const MAX_HISTORY_BYTES: u64 = 4 * 1024 * 1024;
const MAX_DELETION_LOG_BYTES: u64 = 16 * 1024 * 1024;
const MAX_DELETION_RECORDS: usize = 500_000;
const MAX_RECEIPT_INDEX_BYTES: u64 = 4 * 1024 * 1024;
const MAX_RECEIPT_DETAIL_BYTES: u64 = 32 * 1024 * 1024;
const RECEIPT_DETAIL_PAGE_SIZE: usize = 50;
const CREATE_NO_WINDOW: u32 = 0x08000000;
const STORE_LOCK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
const STORE_LOCK_STALE: std::time::Duration = std::time::Duration::from_secs(30);

#[derive(Default)]
pub struct WindowsKuduHistory {
    operation: Mutex<()>,
}

impl KuduHistoryProvider for WindowsKuduHistory {
    fn load(&self) -> Result<Vec<ScanHistoryEntry>, String> {
        let _operation = self
            .operation
            .lock()
            .map_err(|_| "Kudu 历史记录状态锁已损坏。".to_owned())?;
        let path = find_history_path()?;
        let bytes = match read_bounded_file(&path, MAX_HISTORY_BYTES, "扫描历史")? {
            Some(bytes) => bytes,
            None => return Ok(Vec::new()),
        };
        let value: Value = serde_json::from_slice(&bytes)
            .map_err(|error| format!("解析 Kudu 扫描历史失败：{error}"))?;
        let entries = value
            .as_array()
            .ok_or_else(|| "Kudu 扫描历史不是数组。".to_owned())?
            .iter()
            .filter_map(|item| serde_json::from_value::<ScanHistoryEntry>(item.clone()).ok())
            .filter(|entry| validate_entry(entry).is_ok())
            .take(SCAN_HISTORY_MAX_ENTRIES)
            .collect();
        Ok(entries)
    }

    fn record(&self, entry: ScanHistoryEntry) -> Result<(), String> {
        validate_entry(&entry)?;
        let _operation = self
            .operation
            .lock()
            .map_err(|_| "Kudu 历史记录状态锁已损坏。".to_owned())?;
        let directory = find_data_directory()?;
        if !directory.exists() {
            let parent = directory
                .parent()
                .ok_or_else(|| "Kudu 用户数据目录无效。".to_owned())?;
            validate_directory(parent)?;
            fs::create_dir_all(&directory)
                .map_err(|error| format!("创建 Kudu 用户数据目录失败：{error}"))?;
        }
        validate_directory(&directory)?;
        let path = directory.join("history.json");
        let mut entries = match read_bounded_file(&path, MAX_HISTORY_BYTES, "扫描历史")? {
            Some(bytes) => {
                let value: Value = serde_json::from_slice(&bytes)
                    .map_err(|error| format!("解析 Kudu 扫描历史失败：{error}"))?;
                value
                    .as_array()
                    .cloned()
                    .ok_or_else(|| "Kudu 扫描历史不是数组。".to_owned())?
            }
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
        write_file_atomically(&path, &bytes)
    }

    fn clear(&self, confirmed: bool) -> Result<(), String> {
        if !app_core::kudu_history::clear_authorized(confirmed) {
            return Err("清除 Kudu 历史记录需要明确确认。".to_owned());
        }
        let _operation = self
            .operation
            .lock()
            .map_err(|_| "Kudu 历史记录状态锁已损坏。".to_owned())?;
        let data_dir = ensure_data_directory()?;
        let history = data_dir.join("history.json");
        clear_regular_file(&history, MAX_HISTORY_BYTES, "扫描历史")?;
        fs::write(&history, b"[]").map_err(|error| format!("重置 Kudu 扫描历史失败：{error}"))?;
        clear_regular_file(
            &data_dir.join("deleted-files.jsonl"),
            MAX_DELETION_LOG_BYTES,
            "删除明细",
        )?;
        clear_regular_file(
            &data_dir.join("deleted-files.old.jsonl"),
            MAX_DELETION_LOG_BYTES,
            "轮换删除明细",
        )?;
        Ok(())
    }

    fn clear_scan_history(&self, confirmed: bool) -> Result<(), String> {
        if !app_core::kudu_history::clear_authorized(confirmed) {
            return Err("清除 Kudu 扫描历史需要明确确认。".to_owned());
        }
        let _operation = self
            .operation
            .lock()
            .map_err(|_| "Kudu 历史记录状态锁已损坏。".to_owned())?;
        clear_scan_history_file(&ensure_data_directory()?)
    }

    fn load_cloud(&self) -> Result<Vec<CloudActionEntry>, String> {
        let _operation = self
            .operation
            .lock()
            .map_err(|_| "Kudu 历史记录状态锁已损坏。".to_owned())?;
        let candidates = candidate_data_directories()?;
        let data_dir = match find_directory_containing(&candidates, "cloud-history.json")? {
            Some(directory) => directory,
            None => find_data_directory()?,
        };
        let Some(bytes) = read_bounded_file(
            &data_dir.join("cloud-history.json"),
            MAX_HISTORY_BYTES,
            "云操作历史",
        )?
        else {
            return Ok(Vec::new());
        };
        parse_cloud_history(&bytes)
    }

    fn clear_cloud(&self, confirmed: bool) -> Result<(), String> {
        if !app_core::kudu_history::clear_authorized(confirmed) {
            return Err("清除 Kudu 云操作历史需要明确确认。".to_owned());
        }
        let _operation = self
            .operation
            .lock()
            .map_err(|_| "Kudu 历史记录状态锁已损坏。".to_owned())?;
        let candidates = candidate_data_directories()?;
        let data_dir = match find_directory_containing(&candidates, "cloud-history.json")? {
            Some(directory) => directory,
            None => find_data_directory()?,
        };
        if !data_dir.exists() {
            let parent = data_dir
                .parent()
                .ok_or_else(|| "Kudu 用户数据目录无效。".to_owned())?;
            validate_directory(parent)?;
            fs::create_dir_all(&data_dir)
                .map_err(|error| format!("创建 Kudu 用户数据目录失败：{error}"))?;
        }
        validate_directory(&data_dir)?;
        let history = data_dir.join("cloud-history.json");
        clear_regular_file(&history, MAX_HISTORY_BYTES, "云操作历史")?;
        fs::write(&history, b"[]").map_err(|error| format!("重置 Kudu 云操作历史失败：{error}"))
    }

    fn load_cleanup_receipts(&self) -> Result<Vec<CleanupReceipt>, String> {
        let _operation = self
            .operation
            .lock()
            .map_err(|_| "Kudu 历史记录状态锁已损坏。".to_owned())?;
        let directory = find_receipt_directory()?;
        let Some(bytes) = read_bounded_file(
            &directory.join("receipts.json"),
            MAX_RECEIPT_INDEX_BYTES,
            "清理收据索引",
        )?
        else {
            return Ok(Vec::new());
        };
        parse_receipt_index(&bytes)
    }

    fn load_cleanup_receipt_details(
        &self,
        id: &str,
        page: usize,
    ) -> Result<CleanupReceiptDetailsPage, String> {
        if !app_core::kudu_history::valid_receipt_id(id) || page > 100 {
            return Err("清理收据 ID 或页码无效。".to_owned());
        }
        let _operation = self
            .operation
            .lock()
            .map_err(|_| "Kudu 历史记录状态锁已损坏。".to_owned())?;
        let directory = find_receipt_directory()?;
        let Some(bytes) = read_bounded_file(
            &directory.join(format!("{id}.json")),
            MAX_RECEIPT_DETAIL_BYTES,
            "清理收据详情",
        )?
        else {
            return Err("找不到这条清理收据详情。".to_owned());
        };
        parse_receipt_details(&bytes, id, page)
    }

    fn clear_cleanup_receipts(&self, confirmed: bool) -> Result<(), String> {
        if !app_core::kudu_history::clear_authorized(confirmed) {
            return Err("清除 Kudu 清理收据需要明确确认。".to_owned());
        }
        let _operation = self
            .operation
            .lock()
            .map_err(|_| "Kudu 历史记录状态锁已损坏。".to_owned())?;
        let directory = find_receipt_directory()?;
        ensure_receipt_directory(&directory)?;
        with_store_lock(
            &directory,
            "receipts.lock",
            "Kudu 清理收据索引",
            || {
                let entries = fs::read_dir(&directory)
                    .map_err(|error| format!("枚举清理收据失败：{error}"))?;
                for entry in entries {
                    let entry = entry.map_err(|error| format!("读取清理收据目录失败：{error}"))?;
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if is_owned_receipt_file(&name) {
                        let metadata = fs::symlink_metadata(entry.path())
                            .map_err(|error| format!("检查清理收据文件失败：{error}"))?;
                        if !metadata.is_file()
                            || super::downloads_review::is_reparse_point(&metadata)
                        {
                            return Err("清理收据目录中存在非普通收据文件，已停止清除。".to_owned());
                        }
                        fs::remove_file(entry.path())
                            .map_err(|error| format!("删除清理收据失败：{error}"))?;
                    }
                }
                write_file_atomically(&directory.join("receipts.json"), b"[]")
            },
        )
    }

    fn record_cleanup_receipt(&self, receipt: CleanupReceipt) -> Result<CleanupReceipt, String> {
        let _operation = self
            .operation
            .lock()
            .map_err(|_| "Kudu 历史记录状态锁已损坏。".to_owned())?;
        let directory = find_receipt_directory()?;
        persist_cleanup_receipt(&directory, receipt)
    }

    fn export_cleanup_receipt(&self, id: &str, destination: &Path) -> Result<(), String> {
        if !app_core::kudu_history::valid_receipt_id(id) {
            return Err("清理收据 ID 无效。".to_owned());
        }
        let _operation = self
            .operation
            .lock()
            .map_err(|_| "Kudu 历史记录状态锁已损坏。".to_owned())?;
        let directory = find_receipt_directory()?;
        let Some(bytes) = read_bounded_file(
            &directory.join(format!("{id}.json")),
            MAX_RECEIPT_DETAIL_BYTES,
            "清理收据详情",
        )?
        else {
            return Err("找不到这条清理收据详情。".to_owned());
        };
        let mut receipt: CleanupReceipt = serde_json::from_slice(&bytes)
            .map_err(|error| format!("解析 Kudu 清理收据详情失败：{error}"))?;
        if receipt.id != id {
            return Err("清理收据详情 ID 与文件名不一致。".to_owned());
        }
        validate_cleanup_receipt(&receipt, true)?;
        scrub_receipt_paths_when_disabled(&mut receipt);
        let destination = validate_receipt_export_destination(&directory, destination)?;
        let json = serde_json::to_vec_pretty(&receipt)
            .map_err(|error| format!("编码清理收据 JSON 失败：{error}"))?;
        write_file_atomically(&destination, &json)
    }

    fn record_deletions(&self, records: &[DeletedFileRecord]) -> Result<(), String> {
        if records.is_empty() {
            return Ok(());
        }
        let _operation = self
            .operation
            .lock()
            .map_err(|_| "Kudu 历史记录状态锁已损坏。".to_owned())?;
        let data_dir = super::kudu_config::kudu_user_data_directory()?;
        if !deletion_logging_enabled(&data_dir) {
            return Ok(());
        }
        with_store_lock(&data_dir, "deleted-files.lock", "Kudu 删除明细", || {
            append_deletion_records(&data_dir, records)
        })
    }

    fn query_deletions(&self, query: &DeletionLogQuery) -> Result<DeletionLogPage, String> {
        let _operation = self
            .operation
            .lock()
            .map_err(|_| "Kudu 历史记录状态锁已损坏。".to_owned())?;
        let data_dir = find_data_directory()?;
        let records = read_deletion_records_locked(&data_dir)?;
        let (records, total) = filter_deletions(&records, query)?;
        Ok(DeletionLogPage {
            records,
            total,
            log_path: data_dir
                .join("deleted-files.jsonl")
                .to_string_lossy()
                .into_owned(),
            enabled: deletion_logging_enabled(&data_dir),
        })
    }

    fn export_deletions(
        &self,
        query: &DeletionLogQuery,
        destination: &Path,
    ) -> Result<usize, String> {
        let _operation = self
            .operation
            .lock()
            .map_err(|_| "Kudu 历史记录状态锁已损坏。".to_owned())?;
        let data_dir = find_data_directory()?;
        let (from, to, _, _) = normalized_deletion_query(query)?;
        let records = read_deletion_records_locked(&data_dir)?;
        let records = filter_deletions_all(&records, query, from, to)?;
        if records.is_empty() {
            return Err("当前筛选条件没有可导出的删除明细。".to_owned());
        }
        let destination = destination
            .to_str()
            .ok_or_else(|| "导出路径包含不支持的字符。".to_owned())?;
        let destination = PathBuf::from(destination);
        let canonical_parent = destination
            .parent()
            .filter(|parent| parent.is_dir())
            .ok_or_else(|| "导出目标目录不存在。".to_owned())?
            .canonicalize()
            .map_err(|error| format!("检查导出目标目录失败：{error}"))?;
        let file_name = destination
            .file_name()
            .ok_or_else(|| "导出文件名无效。".to_owned())?;
        let destination = canonical_parent.join(file_name);
        if is_kudu_data_path(&data_dir, &destination)? {
            return Err("导出目标不能写入 Kudu 用户数据目录。".to_owned());
        }
        if let Ok(metadata) = fs::symlink_metadata(&destination) {
            if !metadata.is_file() || super::downloads_review::is_reparse_point(&metadata) {
                return Err("导出目标不是普通文件。".to_owned());
            }
        }
        let mut csv = String::from("Deleted At,Category,Size (bytes),Path\r\n");
        for record in &records {
            csv.push_str(&deletion_csv_record(record));
        }
        write_file_atomically(&destination, csv.as_bytes())?;
        Ok(records.len())
    }

    fn reveal_deletion_log(&self) -> Result<String, String> {
        let data_dir = find_data_directory()?;
        let log_path = data_dir.join("deleted-files.jsonl");
        let root = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .ok_or_else(|| "无法读取 Windows SystemRoot。".to_owned())?;
        let explorer = root.join("System32").join("explorer.exe");
        let mut command = Command::new(explorer);
        command.creation_flags(CREATE_NO_WINDOW);
        if log_path.exists() {
            command.arg(format!("/select,{}", log_path.display()));
        } else {
            if !data_dir.is_dir() {
                return Err("Kudu 用户数据目录尚不存在。".to_owned());
            }
            command.arg(data_dir.as_os_str());
        }
        command
            .spawn()
            .map_err(|error| format!("打开 Kudu 删除明细位置失败：{error}"))?;
        Ok(log_path.to_string_lossy().into_owned())
    }
}

fn is_kudu_data_path(data_dir: &Path, destination: &Path) -> Result<bool, String> {
    let canonical_data_dir = data_dir
        .canonicalize()
        .map_err(|error| format!("检查 Kudu 数据目录失败：{error}"))?;
    let destination_name = destination
        .file_name()
        .ok_or_else(|| "导出文件名无效。".to_owned())?;
    let canonical_destination_parent = destination
        .parent()
        .ok_or_else(|| "导出目标目录无效。".to_owned())?
        .canonicalize()
        .map_err(|error| format!("检查导出目标目录失败：{error}"))?;
    let canonical_destination = canonical_destination_parent.join(destination_name);
    let data_dir = canonical_data_dir.to_string_lossy();
    let destination_parent = canonical_destination
        .parent()
        .ok_or_else(|| "导出目标目录无效。".to_owned())?
        .to_string_lossy();
    let normalized_dir = data_dir.trim_end_matches(['\\', '/']);
    let normalized_parent = destination_parent.as_ref();
    Ok(normalized_parent.eq_ignore_ascii_case(normalized_dir)
        || normalized_parent
            .get(..normalized_dir.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(normalized_dir))
            && normalized_parent
                .get(normalized_dir.len()..)
                .is_some_and(|suffix| suffix.starts_with('\\') || suffix.starts_with('/')))
}

fn parse_cloud_history(bytes: &[u8]) -> Result<Vec<CloudActionEntry>, String> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("解析 Kudu 云操作历史失败：{error}"))?;
    let entries = value
        .as_array()
        .ok_or_else(|| "Kudu 云操作历史不是数组。".to_owned())?
        .iter()
        .filter_map(|item| serde_json::from_value::<CloudActionEntry>(item.clone()).ok())
        .filter(|entry| validate_cloud_entry(entry).is_ok())
        .take(200)
        .collect();
    Ok(entries)
}

fn parse_receipt_index(bytes: &[u8]) -> Result<Vec<CleanupReceipt>, String> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("解析 Kudu 清理收据索引失败：{error}"))?;
    let entries = value
        .as_array()
        .ok_or_else(|| "Kudu 清理收据索引不是数组。".to_owned())?
        .iter()
        .filter_map(|item| serde_json::from_value::<CleanupReceipt>(item.clone()).ok())
        .filter(|receipt| validate_cleanup_receipt(receipt, false).is_ok())
        .take(100)
        .collect();
    Ok(entries)
}

fn parse_receipt_details(
    bytes: &[u8],
    expected_id: &str,
    page: usize,
) -> Result<CleanupReceiptDetailsPage, String> {
    if !app_core::kudu_history::valid_receipt_id(expected_id) || page > 100 {
        return Err("清理收据 ID 或页码无效。".to_owned());
    }
    let receipt: CleanupReceipt = serde_json::from_slice(bytes)
        .map_err(|error| format!("解析 Kudu 清理收据详情失败：{error}"))?;
    if receipt.id != expected_id {
        return Err("清理收据详情 ID 与文件名不一致。".to_owned());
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

fn persist_cleanup_receipt(
    directory: &Path,
    mut receipt: CleanupReceipt,
) -> Result<CleanupReceipt, String> {
    ensure_receipt_directory(directory)?;
    let data_directory = directory
        .parent()
        .ok_or_else(|| "Kudu 清理收据数据目录无效。".to_owned())?;
    receipt.path_logging = deletion_logging_enabled(data_directory);
    if !receipt.path_logging {
        scrub_receipt_paths_when_disabled(&mut receipt);
    }
    validate_cleanup_receipt(&receipt, true)?;
    with_store_lock(
        directory,
        "receipts.lock",
        "Kudu 清理收据索引",
        || {
            let index_path = directory.join("receipts.json");
            let entries =
                match read_bounded_file(&index_path, MAX_RECEIPT_INDEX_BYTES, "清理收据索引")?
                {
                    Some(bytes) => parse_receipt_index(&bytes)?,
                    None => Vec::new(),
                };
            if entries.iter().any(|entry| entry.id == receipt.id) {
                return Err("清理收据 ID 已存在，已拒绝覆盖。".to_owned());
            }
            let detail_path = directory.join(format!("{}.json", receipt.id));
            match fs::symlink_metadata(&detail_path) {
                Ok(metadata) => {
                    if !metadata.is_file() || super::downloads_review::is_reparse_point(&metadata) {
                        return Err("清理收据目标不是普通文件。".to_owned());
                    }
                    return Err("清理收据目标已存在，已拒绝覆盖。".to_owned());
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("检查清理收据目标失败：{error}")),
            }
            let detail_bytes = serde_json::to_vec(&receipt)
                .map_err(|error| format!("编码 Kudu 清理收据失败：{error}"))?;
            if detail_bytes.len() as u64 > MAX_RECEIPT_DETAIL_BYTES {
                return Err("Kudu 清理收据详情超过 32 MiB 上限。".to_owned());
            }
            write_file_atomically(&detail_path, &detail_bytes)?;

            let mut index_summary = receipt.clone();
            index_summary.details.clear();
            let mut updated = Vec::with_capacity(100);
            updated.push(index_summary);
            updated.extend(entries.iter().take(99).cloned());
            let index_bytes = serde_json::to_vec(&updated)
                .map_err(|error| format!("编码 Kudu 清理收据索引失败：{error}"))?;
            if index_bytes.len() as u64 > MAX_RECEIPT_INDEX_BYTES {
                let _ = fs::remove_file(&detail_path);
                return Err("Kudu 清理收据索引超过 4 MiB 上限。".to_owned());
            }
            if let Err(error) = write_file_atomically(&index_path, &index_bytes) {
                let _ = fs::remove_file(&detail_path);
                return Err(error);
            }
            for expired in entries.iter().skip(99) {
                let expired_path = directory.join(format!("{}.json", expired.id));
                match fs::symlink_metadata(&expired_path) {
                    Ok(metadata)
                        if metadata.is_file()
                            && !super::downloads_review::is_reparse_point(&metadata) =>
                    {
                        let _ = fs::remove_file(&expired_path);
                    }
                    Ok(_) => {}
                    Err(_) => {}
                }
            }
            Ok(())
        },
    )?;
    Ok(receipt)
}

fn scrub_receipt_paths_when_disabled(receipt: &mut CleanupReceipt) {
    if !receipt.path_logging {
        for detail in &mut receipt.details {
            detail.path = None;
        }
    }
}

fn write_file_atomically(destination: &Path, bytes: &[u8]) -> Result<(), String> {
    let temp = destination.with_file_name(format!(
        ".{}.{}.tmp",
        destination
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("kudu-export"),
        std::process::id()
    ));
    let mut temp_created = false;
    let write_result = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|error| format!("创建 Kudu 导出临时文件失败：{error}"))?;
        temp_created = true;
        file.write_all(bytes)
            .map_err(|error| format!("写入 Kudu 导出临时文件失败：{error}"))?;
        file.sync_all()
            .map_err(|error| format!("刷新 Kudu 导出临时文件失败：{error}"))?;
        drop(file);
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };
        let source = temp
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let destination_wide = destination
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let moved = unsafe {
            MoveFileExW(
                PCWSTR::from_raw(source.as_ptr()),
                PCWSTR::from_raw(destination_wide.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if !moved.as_bool() {
            return Err(format!(
                "原子替换 Kudu 导出文件失败：{}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
    })();
    if write_result.is_err() && temp_created {
        let _ = fs::remove_file(&temp);
    }
    write_result
}

fn read_deletion_records_locked(data_dir: &Path) -> Result<Vec<DeletedFileRecord>, String> {
    match fs::symlink_metadata(data_dir) {
        Ok(_) => validate_directory(data_dir)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("读取 Kudu 用户数据目录失败：{error}")),
    }
    with_store_lock(data_dir, "deleted-files.lock", "Kudu 删除明细", || {
        validate_directory(data_dir)?;
        read_deletion_records(data_dir)
    })
}

fn read_deletion_records(data_dir: &Path) -> Result<Vec<DeletedFileRecord>, String> {
    let mut records = Vec::new();
    let previous = read_bounded_file(
        &data_dir.join("deleted-files.old.jsonl"),
        MAX_DELETION_LOG_BYTES,
        "删除明细",
    )?;
    let current = read_bounded_file(
        &data_dir.join("deleted-files.jsonl"),
        MAX_DELETION_LOG_BYTES,
        "删除明细",
    )?;
    let mut files = previous.into_iter().collect::<Vec<_>>();
    files.extend(current);
    for bytes in files {
        let text = String::from_utf8_lossy(&bytes);
        for line in text
            .lines()
            .take(MAX_DELETION_RECORDS.saturating_sub(records.len()))
        {
            let Ok(value) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let Some(object) = value.as_object() else {
                continue;
            };
            let (Some(ts), Some(path)) = (
                object.get("ts").and_then(Value::as_str),
                object.get("path").and_then(Value::as_str),
            ) else {
                continue;
            };
            if ts.len() > 50 || path.len() > 32 * 1024 {
                continue;
            }
            let origin = match object.get("origin").and_then(Value::as_str) {
                Some("cloud") => DeletionOrigin::Cloud,
                Some("cli") => DeletionOrigin::Cli,
                _ => DeletionOrigin::Local,
            };
            let size = object
                .get("size")
                .and_then(Value::as_u64)
                .or_else(|| {
                    object
                        .get("size")
                        .and_then(Value::as_i64)
                        .map(|size| size.max(0) as u64)
                })
                .unwrap_or_default();
            let category = object
                .get("category")
                .and_then(Value::as_str)
                .filter(|category| category.len() <= 200)
                .unwrap_or_default()
                .to_owned();
            let truncated = object
                .get("truncated")
                .and_then(Value::as_u64)
                .filter(|count| *count > 0);
            records.push(DeletedFileRecord {
                ts: ts.to_owned(),
                path: path.to_owned(),
                size,
                category,
                origin,
                truncated,
            });
        }
    }
    Ok(records)
}

fn deletion_logging_enabled(data_dir: &Path) -> bool {
    let config = data_dir.join("config.json");
    let Ok(Some(bytes)) = read_bounded_file(&config, 8 * 1024 * 1024, "设置") else {
        return false;
    };
    serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|value| {
            value
                .get("settings")?
                .get("cleaner")?
                .get("keepDeletionLog")?
                .as_bool()
        })
        .unwrap_or(false)
}

fn append_deletion_records(data_dir: &Path, records: &[DeletedFileRecord]) -> Result<(), String> {
    const ROTATE_AT_BYTES: usize = 8 * 1024 * 1024;
    const MAX_BATCH_BYTES: usize = 4 * 1024 * 1024;
    let mut appended = Vec::new();
    for record in records {
        if record.ts.len() > 50
            || app_core::kudu_history::parse_iso_millis(&record.ts).is_err()
            || record.path.is_empty()
            || record.path.len() > 32 * 1024
            || record.path.contains('\0')
            || record.path.chars().any(char::is_control)
            || record.category.len() > 200
        {
            return Err("Kudu 删除明细包含无效记录，未写入。".to_owned());
        }
        let line = serde_json::to_vec(record)
            .map_err(|error| format!("序列化 Kudu 删除明细失败：{error}"))?;
        if appended.len().saturating_add(line.len()).saturating_add(1) > MAX_BATCH_BYTES {
            return Err("Kudu 删除明细批次超过 4 MiB 上限，未写入。".to_owned());
        }
        appended.extend_from_slice(&line);
        appended.push(b'\n');
    }
    if appended.is_empty() {
        return Ok(());
    }

    validate_directory(data_dir)?;
    let current_path = data_dir.join("deleted-files.jsonl");
    let current =
        read_bounded_file(&current_path, MAX_DELETION_LOG_BYTES, "删除明细")?.unwrap_or_default();
    if current.len().saturating_add(appended.len()) > ROTATE_AT_BYTES {
        if !current.is_empty() {
            let previous_path = data_dir.join("deleted-files.old.jsonl");
            let _ = read_bounded_file(&previous_path, MAX_DELETION_LOG_BYTES, "删除明细")?;
            use std::os::windows::ffi::OsStrExt;
            use windows::core::PCWSTR;
            use windows::Win32::Storage::FileSystem::{
                MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
            };
            let source = current_path
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect::<Vec<_>>();
            let destination = previous_path
                .as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect::<Vec<_>>();
            let moved = unsafe {
                MoveFileExW(
                    PCWSTR::from_raw(source.as_ptr()),
                    PCWSTR::from_raw(destination.as_ptr()),
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
            };
            if !moved.as_bool() {
                return Err(format!(
                    "轮转 Kudu 删除明细失败：{}",
                    std::io::Error::last_os_error()
                ));
            }
        }
        write_file_atomically(&current_path, &appended)
    } else {
        let mut combined = current;
        combined.extend_from_slice(&appended);
        if combined.len() as u64 > MAX_DELETION_LOG_BYTES {
            return Err("Kudu 删除明细超过 16 MiB 上限，未写入。".to_owned());
        }
        write_file_atomically(&current_path, &combined)
    }
}

fn candidate_data_directories() -> Result<Vec<PathBuf>, String> {
    let app_data = std::env::var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .map(|profile| profile.join("AppData").join("Roaming"))
        })
        .ok_or_else(|| "无法定位 Kudu 用户数据目录。".to_owned())?;
    Ok(vec![
        app_data.join("Kudu"),
        app_data.join("Kudu").join("Kudu-Dev"),
        app_data.join("Kudu-Dev"),
    ])
}

fn find_data_directory() -> Result<PathBuf, String> {
    let candidates = candidate_data_directories()?;
    for directory in &candidates {
        if directory.join("history.json").exists()
            || directory.join("cloud-history.json").exists()
            || directory.join("deleted-files.jsonl").exists()
            || directory.join("deleted-files.old.jsonl").exists()
        {
            validate_directory(directory)?;
            return Ok(directory.clone());
        }
    }
    candidates
        .into_iter()
        .next()
        .ok_or_else(|| "无法定位 Kudu 用户数据目录。".to_owned())
}

fn find_directory_containing(
    candidates: &[PathBuf],
    file_name: &str,
) -> Result<Option<PathBuf>, String> {
    for directory in candidates {
        if directory.join(file_name).exists() {
            validate_directory(directory)?;
            return Ok(Some(directory.clone()));
        }
    }
    Ok(None)
}

fn find_receipt_directory() -> Result<PathBuf, String> {
    let candidates = candidate_data_directories()?;
    for data_dir in &candidates {
        let directory = data_dir.join("cleanup-receipts");
        if directory.join("receipts.json").exists() || directory.exists() {
            validate_directory(data_dir)?;
            validate_directory(&directory)?;
            return Ok(directory);
        }
    }
    candidates
        .into_iter()
        .next()
        .map(|data_dir| data_dir.join("cleanup-receipts"))
        .ok_or_else(|| "无法定位 Kudu 清理收据目录。".to_owned())
}

fn ensure_receipt_directory(directory: &Path) -> Result<(), String> {
    if directory.exists() {
        return validate_directory(directory);
    }
    let mut ancestor = directory;
    while !ancestor.exists() {
        ancestor = ancestor
            .parent()
            .ok_or_else(|| "Kudu 清理收据目录路径无效。".to_owned())?;
    }
    validate_directory(ancestor)?;
    fs::create_dir_all(directory).map_err(|error| format!("创建清理收据目录失败：{error}"))?;
    validate_directory(directory)
}

fn with_store_lock<T>(
    directory: &Path,
    lock_file_name: &str,
    label: &str,
    operation: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let lock_path = directory.join(lock_file_name);
    let token = format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );
    let started = std::time::Instant::now();
    loop {
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(mut lock) => {
                use std::io::Write;
                if let Err(error) = lock.write_all(token.as_bytes()) {
                    let _ = fs::remove_file(&lock_path);
                    return Err(format!("写入{label}锁失败：{error}"));
                }
                drop(lock);
                let heartbeat_running =
                    std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
                let heartbeat_flag = heartbeat_running.clone();
                let heartbeat_path = lock_path.clone();
                let heartbeat_token = token.clone();
                let heartbeat = std::thread::spawn(move || {
                    while heartbeat_flag.load(std::sync::atomic::Ordering::Relaxed) {
                        std::thread::park_timeout(std::time::Duration::from_secs(10));
                        if !heartbeat_flag.load(std::sync::atomic::Ordering::Relaxed) {
                            break;
                        }
                        let is_owner = fs::read_to_string(&heartbeat_path)
                            .is_ok_and(|owner| owner == heartbeat_token);
                        if is_owner {
                            if let Ok(file) =
                                fs::OpenOptions::new().write(true).open(&heartbeat_path)
                            {
                                let _ = file.set_modified(std::time::SystemTime::now());
                            }
                        }
                    }
                });
                let result = operation();
                heartbeat_running.store(false, std::sync::atomic::Ordering::Relaxed);
                heartbeat.thread().unpark();
                let _ = heartbeat.join();
                let owns_lock = fs::symlink_metadata(&lock_path)
                    .ok()
                    .filter(|metadata| {
                        metadata.is_file() && !super::downloads_review::is_reparse_point(metadata)
                    })
                    .and_then(|_| fs::read_to_string(&lock_path).ok())
                    .is_some_and(|owner| owner == token);
                if owns_lock {
                    let _ = fs::remove_file(&lock_path);
                }
                return result;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                let age = fs::metadata(&lock_path)
                    .and_then(|metadata| metadata.modified())
                    .ok()
                    .and_then(|modified| modified.elapsed().ok())
                    .unwrap_or_default();
                if age > STORE_LOCK_STALE {
                    let stale_path = directory.join(format!("{lock_file_name}.{token}.stale"));
                    if fs::rename(&lock_path, &stale_path).is_ok() {
                        let _ = fs::remove_file(stale_path);
                    }
                    continue;
                }
                if started.elapsed() >= STORE_LOCK_TIMEOUT {
                    return Err(format!("{label}正由另一个进程更新。"));
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(error) => return Err(format!("创建{label}锁失败：{error}")),
        }
    }
}

fn is_owned_receipt_file(name: &str) -> bool {
    if name == "receipts.json" {
        return true;
    }
    if let Some(suffix) = name.strip_prefix("receipts.json.corrupt-") {
        return !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit());
    }
    if let Some(rest) = name.strip_prefix("receipts.json.") {
        return rest
            .strip_suffix(".tmp")
            .is_some_and(app_core::kudu_history::valid_receipt_id);
    }
    if let Some(rest) = name.strip_prefix("receipts.lock.") {
        return rest.ends_with(".stale");
    }
    if let Some(rest) = name.strip_suffix(".json") {
        return app_core::kudu_history::valid_receipt_id(rest);
    }
    if let Some((id, rest)) = name.split_once(".json.") {
        return app_core::kudu_history::valid_receipt_id(id)
            && rest
                .strip_suffix(".tmp")
                .is_some_and(app_core::kudu_history::valid_receipt_id);
    }
    false
}

fn validate_receipt_export_destination(
    receipt_directory: &Path,
    destination: &Path,
) -> Result<PathBuf, String> {
    let data_dir = receipt_directory
        .parent()
        .ok_or_else(|| "清理收据数据目录无效。".to_owned())?;
    let destination = destination
        .to_str()
        .ok_or_else(|| "导出路径包含不支持的字符。".to_owned())?;
    let destination = PathBuf::from(destination);
    let parent = destination
        .parent()
        .filter(|parent| parent.is_dir())
        .ok_or_else(|| "导出目标目录不存在。".to_owned())?
        .canonicalize()
        .map_err(|error| format!("检查导出目标目录失败：{error}"))?;
    let name = destination
        .file_name()
        .ok_or_else(|| "导出文件名无效。".to_owned())?;
    let destination = parent.join(name);
    if is_kudu_data_path(data_dir, &destination)? {
        return Err("收据导出不能写入 Kudu 用户数据目录。".to_owned());
    }
    if let Ok(metadata) = fs::symlink_metadata(&destination) {
        if !metadata.is_file() || super::downloads_review::is_reparse_point(&metadata) {
            return Err("导出目标不是普通文件。".to_owned());
        }
    }
    Ok(destination)
}

fn find_history_path() -> Result<PathBuf, String> {
    Ok(find_data_directory()?.join("history.json"))
}

fn ensure_data_directory() -> Result<PathBuf, String> {
    let data_dir = find_data_directory()?;
    if !data_dir.exists() {
        let parent = data_dir
            .parent()
            .ok_or_else(|| "Kudu 用户数据目录无效。".to_owned())?;
        validate_directory(parent)?;
        fs::create_dir_all(&data_dir)
            .map_err(|error| format!("创建 Kudu 用户数据目录失败：{error}"))?;
    }
    validate_directory(&data_dir)?;
    Ok(data_dir)
}

fn clear_scan_history_file(data_dir: &std::path::Path) -> Result<(), String> {
    let history = data_dir.join("history.json");
    clear_regular_file(&history, MAX_HISTORY_BYTES, "扫描历史")?;
    fs::write(&history, b"[]").map_err(|error| format!("重置 Kudu 扫描历史失败：{error}"))
}

fn validate_directory(path: &std::path::Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("读取 Kudu 用户数据目录失败：{error}"))?;
    if !metadata.is_dir() || super::downloads_review::is_reparse_point(&metadata) {
        return Err("Kudu 用户数据路径不是普通目录。".to_owned());
    }
    Ok(())
}

fn read_bounded_file(
    path: &std::path::Path,
    limit: u64,
    label: &str,
) -> Result<Option<Vec<u8>>, String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("读取 Kudu {label}失败：{error}")),
    };
    if !metadata.is_file() || super::downloads_review::is_reparse_point(&metadata) {
        return Err(format!("Kudu {label}路径不是普通文件。"));
    }
    if metadata.len() > limit {
        return Err(format!("Kudu {label}超过 {} MiB。", limit / (1024 * 1024)));
    }
    fs::read(path)
        .map(Some)
        .map_err(|error| format!("读取 Kudu {label}失败：{error}"))
}

fn clear_regular_file(path: &std::path::Path, limit: u64, label: &str) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if !metadata.is_file() || super::downloads_review::is_reparse_point(&metadata) {
                return Err(format!("拒绝清理非普通 Kudu {label}文件。"));
            }
            if metadata.len() > limit {
                return Err(format!("Kudu {label}文件超过安全限制，未清理。"));
            }
            fs::write(path, []).map_err(|error| format!("清理 Kudu {label}失败：{error}"))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("检查 Kudu {label}失败：{error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        append_deletion_records, clear_scan_history_file, deletion_logging_enabled,
        find_directory_containing, is_kudu_data_path, is_owned_receipt_file, parse_cloud_history,
        parse_receipt_details, parse_receipt_index, persist_cleanup_receipt, read_bounded_file,
        read_deletion_records, read_deletion_records_locked, scrub_receipt_paths_when_disabled,
        with_store_lock, write_file_atomically, MAX_HISTORY_BYTES,
    };
    use app_core::kudu_history::{
        CleanupOutcome, CleanupReceipt, CleanupReceiptItem, DeletedFileRecord, DeletionOrigin,
        ScanHistoryEntry,
    };
    use std::fs;

    #[test]
    fn parses_legacy_scan_history_json_fixture() {
        let fixture = r#"[{"id":"run-1","type":"cleaner","timestamp":"2026-10-23T00:00:00.000Z","duration":1000,"totalItemsFound":4,"totalItemsCleaned":2,"totalItemsSkipped":1,"totalSpaceSaved":4096,"categories":[{"name":"Temporary files","type":"temp","itemsFound":4,"itemsCleaned":2,"spaceSaved":4096}],"errorCount":0,"scheduled":false}]"#;
        let value: serde_json::Value = serde_json::from_str(fixture).unwrap();
        let entries = value.as_array().unwrap();
        let entry: ScanHistoryEntry = serde_json::from_value(entries[0].clone()).unwrap();
        assert_eq!(entry.id, "run-1");
        assert_eq!(
            entry.entry_type,
            app_core::kudu_history::HistoryEntryType::Cleaner
        );
        assert_eq!(entry.categories[0].category_type.as_deref(), Some("temp"));
    }

    #[test]
    fn reads_cloud_history_fixture_and_skips_invalid_entries() {
        let fixture = br#"[
            {"id":"cloud-1","commandType":"clean","requestId":"req-1","timestamp":"2026-10-23T00:00:00.000Z","duration":50,"success":true,"summary":"Cleaned 4 items"},
            {"id":"","commandType":"invalid","requestId":"req-2","timestamp":"2026-10-23T00:00:01.000Z","duration":0,"success":false}
        ]"#;
        let entries = parse_cloud_history(fixture).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].command_type, "clean");
        assert_eq!(entries[0].summary.as_deref(), Some("Cleaned 4 items"));
    }

    #[test]
    fn cloud_history_directory_precedes_a_different_scan_history_directory() {
        let root = std::env::temp_dir().join(format!(
            "antidefender-kudu-cloud-path-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let packaged = root.join("Kudu");
        let development = packaged.join("Kudu-Dev");
        fs::create_dir_all(&development).unwrap();
        fs::write(packaged.join("history.json"), b"[]").unwrap();
        fs::write(development.join("cloud-history.json"), b"[]").unwrap();
        let found =
            find_directory_containing(&[packaged, development.clone()], "cloud-history.json")
                .unwrap();
        assert_eq!(found, Some(development));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bounded_reader_rejects_oversized_files() {
        let path = std::env::temp_dir().join(format!(
            "antidefender-kudu-history-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::write(&path, vec![b'x'; MAX_HISTORY_BYTES as usize + 1]).unwrap();
        assert!(read_bounded_file(&path, MAX_HISTORY_BYTES, "历史").is_err());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn reads_legacy_deletion_jsonl_and_defaults_origin() {
        let directory = std::env::temp_dir().join(format!(
            "antidefender-kudu-deletions-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&directory).unwrap();
        fs::write(
            directory.join("deleted-files.old.jsonl"),
            "{\"ts\":\"2026-10-22T00:00:00.000Z\",\"path\":\"C:\\\\old.tmp\",\"size\":12,\"category\":\"temp\"}\ninvalid\n",
        )
        .unwrap();
        fs::write(
            directory.join("deleted-files.jsonl"),
            "{\"ts\":\"2026-10-23T00:00:00.000Z\",\"path\":\"C:\\\\new.tmp\",\"origin\":\"cloud\",\"truncated\":3}\n",
        )
        .unwrap();
        let records = read_deletion_records(&directory).unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(
            records[0].origin,
            app_core::kudu_history::DeletionOrigin::Local
        );
        assert_eq!(records[0].size, 12);
        assert_eq!(
            records[1].origin,
            app_core::kudu_history::DeletionOrigin::Cloud
        );
        assert_eq!(records[1].truncated, Some(3));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn deletion_log_read_preserves_identical_valid_segments() {
        let directory = std::env::temp_dir().join(format!(
            "antidefender-kudu-deletion-identical-segments-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&directory).unwrap();
        let expected = [deleted_file_record(r"C:\Temp\duplicate-segment.tmp")];
        let mut segment = serde_json::to_vec(&expected[0]).unwrap();
        segment.push(b'\n');
        fs::write(directory.join("deleted-files.old.jsonl"), &segment).unwrap();
        fs::write(directory.join("deleted-files.jsonl"), &segment).unwrap();

        assert_eq!(
            read_deletion_records(&directory).unwrap(),
            vec![expected[0].clone(), expected[0].clone()]
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn deletion_log_read_keeps_old_segment_when_live_file_is_missing() {
        let directory = std::env::temp_dir().join(format!(
            "antidefender-kudu-deletion-missing-live-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&directory).unwrap();
        let expected = deleted_file_record(r"C:\Temp\rotation-moved.tmp");
        let mut segment = serde_json::to_vec(&expected).unwrap();
        segment.push(b'\n');
        fs::write(directory.join("deleted-files.old.jsonl"), segment).unwrap();

        assert_eq!(
            read_deletion_records_locked(&directory).unwrap(),
            vec![expected]
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn deletion_logging_setting_matches_legacy_config_path() {
        let directory = std::env::temp_dir().join(format!(
            "antidefender-kudu-config-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&directory).unwrap();
        fs::write(
            directory.join("config.json"),
            r#"{"settings":{"cleaner":{"keepDeletionLog":true}}}"#,
        )
        .unwrap();
        assert!(deletion_logging_enabled(&directory));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn export_rejects_targets_inside_kudu_data_directory() {
        let directory = std::env::temp_dir().join(format!(
            "antidefender-kudu-reserved-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&directory).unwrap();
        let destination = directory.join("CONFIG.JSON");
        assert!(is_kudu_data_path(&directory, &destination).unwrap());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn failed_export_does_not_remove_a_preexisting_temp_file() {
        let directory = std::env::temp_dir().join(format!(
            "antidefender-kudu-export-temp-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&directory).unwrap();
        let destination = directory.join("report.csv");
        let temp = directory.join(format!(".report.csv.{}.tmp", std::process::id()));
        fs::write(&temp, b"keep me").unwrap();
        assert!(write_file_atomically(&destination, b"new csv").is_err());
        assert_eq!(fs::read(&temp).unwrap(), b"keep me");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn export_replaces_existing_destination_after_temp_file_is_ready() {
        let directory = std::env::temp_dir().join(format!(
            "antidefender-kudu-export-replace-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&directory).unwrap();
        let destination = directory.join("report.json");
        fs::write(&destination, b"old content").unwrap();
        write_file_atomically(&destination, b"new content").unwrap();
        assert_eq!(fs::read(&destination).unwrap(), b"new content");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn receipt_clear_only_matches_owned_index_detail_and_temp_names() {
        assert!(is_owned_receipt_file("receipts.json"));
        assert!(is_owned_receipt_file(
            "123e4567-e89b-12d3-a456-426614174000.json"
        ));
        assert!(is_owned_receipt_file(
            "receipts.json.123e4567-e89b-12d3-a456-426614174000.tmp"
        ));
        assert!(is_owned_receipt_file("receipts.json.corrupt-123456"));
        assert!(!is_owned_receipt_file("user-notes.json"));
        assert!(!is_owned_receipt_file("receipts.lock"));
    }

    #[test]
    fn scan_history_clear_leaves_deletion_logs_untouched() {
        let directory = std::env::temp_dir().join(format!(
            "antidefender-kudu-scan-history-clear-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&directory).unwrap();
        let history = directory.join("history.json");
        let deletions = directory.join("deleted-files.jsonl");
        fs::write(&history, b"[{\"id\":\"old\"}]").unwrap();
        fs::write(&deletions, b"keep deletion audit\n").unwrap();
        clear_scan_history_file(&directory).unwrap();
        assert_eq!(fs::read(&history).unwrap(), b"[]");
        assert_eq!(fs::read(&deletions).unwrap(), b"keep deletion audit\n");
        fs::remove_dir_all(directory).unwrap();
    }

    fn receipt_fixture() -> CleanupReceipt {
        CleanupReceipt {
            version: 1,
            id: "123e4567-e89b-12d3-a456-426614174000".to_owned(),
            parent_id: None,
            started_at: "2026-10-23T00:00:00.000Z".to_owned(),
            completed_at: "2026-10-23T00:00:01.000Z".to_owned(),
            origin: DeletionOrigin::Local,
            selected: 123,
            found: Some(123),
            unselected: Some(0),
            attempted: 123,
            deleted: 123,
            skipped: 0,
            failed: 0,
            selected_bytes: 123,
            unknown_size_items: 0,
            removed_bytes: 123,
            path_logging: true,
            volume_changes: Vec::new(),
            reasons: Vec::new(),
            categories: Vec::new(),
            details: (0..123)
                .map(|index| CleanupReceiptItem {
                    id: format!("item-{index}"),
                    category: "temp".to_owned(),
                    path: Some(format!("C:\\temp\\{index}.tmp")),
                    outcome: CleanupOutcome::Deleted,
                    reason: "cleaned".to_owned(),
                    attempted: true,
                    selected_bytes: Some(1),
                    removed_bytes: 1,
                })
                .collect(),
            details_truncated: 0,
        }
    }

    #[test]
    fn persisted_receipt_redacts_paths_and_keeps_details_out_of_index() {
        let root = std::env::temp_dir().join(format!(
            "antidefender-kudu-receipt-write-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let directory = root.join("cleanup-receipts");
        let receipt = persist_cleanup_receipt(&directory, receipt_fixture()).unwrap();
        assert!(!receipt.path_logging);
        assert!(receipt.details.iter().all(|detail| detail.path.is_none()));

        let index_bytes = fs::read(directory.join("receipts.json")).unwrap();
        let index = parse_receipt_index(&index_bytes).unwrap();
        assert_eq!(index.len(), 1);
        assert_eq!(index[0].id, receipt.id);
        assert!(index[0].details.is_empty());

        let detail_bytes = fs::read(directory.join(format!("{}.json", receipt.id))).unwrap();
        let details = parse_receipt_details(&detail_bytes, &receipt.id, 0).unwrap();
        assert_eq!(details.total, receipt.details.len());
        assert!(details.items.iter().all(|detail| detail.path.is_none()));
        assert!(persist_cleanup_receipt(&directory, receipt_fixture()).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn deletion_log_append_preserves_records_and_rotates_bounded_live_file() {
        let root = std::env::temp_dir().join(format!(
            "antidefender-kudu-deletion-log-write-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let first = deleted_file_record(r"C:\Temp\first.tmp");
        let second = deleted_file_record(r"C:\Temp\second.tmp");
        append_deletion_records(&root, std::slice::from_ref(&first)).unwrap();
        append_deletion_records(&root, std::slice::from_ref(&second)).unwrap();
        let current = read_deletion_records(&root).unwrap();
        assert_eq!(current, vec![first, second]);

        let large_record = deleted_file_record(&format!("C:\\Temp\\{}", "x".repeat(30_000)));
        let mut large_line = serde_json::to_vec(&large_record).unwrap();
        large_line.push(b'\n');
        let record_count = (8 * 1024 * 1024) / large_line.len() + 1;
        let mut large = Vec::with_capacity(record_count * large_line.len());
        for _ in 0..record_count {
            large.extend_from_slice(&large_line);
        }
        let mut expected = vec![large_record; record_count];
        write_file_atomically(&root.join("deleted-files.jsonl"), &large).unwrap();
        append_deletion_records(&root, &[deleted_file_record(r"C:\Temp\after-rotation.tmp")])
            .unwrap();
        assert_eq!(
            fs::read(root.join("deleted-files.old.jsonl")).unwrap(),
            large
        );
        expected.push(deleted_file_record(r"C:\Temp\after-rotation.tmp"));
        assert_eq!(read_deletion_records(&root).unwrap(), expected);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn concurrent_deletion_log_writers_are_serialized() {
        let root = std::env::temp_dir().join(format!(
            "antidefender-kudu-deletion-log-concurrent-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let workers = (0..8)
            .map(|index| {
                let root = root.clone();
                std::thread::spawn(move || {
                    let record = deleted_file_record(&format!("C:\\Temp\\worker-{index}.tmp"));
                    with_store_lock(&root, "deleted-files.lock", "Kudu 删除明细", || {
                        append_deletion_records(&root, &[record])
                    })
                    .unwrap();
                })
            })
            .collect::<Vec<_>>();
        for worker in workers {
            worker.join().unwrap();
        }

        let records = read_deletion_records(&root).unwrap();
        assert_eq!(records.len(), 8);
        for index in 0..8 {
            assert!(records
                .iter()
                .any(|record| record.path == format!("C:\\Temp\\worker-{index}.tmp")));
        }
        fs::remove_dir_all(root).unwrap();
    }

    fn deleted_file_record(path: &str) -> DeletedFileRecord {
        DeletedFileRecord {
            ts: "2026-10-24T00:00:00.000Z".to_owned(),
            path: path.to_owned(),
            size: 42,
            category: "Recycle Bin".to_owned(),
            origin: DeletionOrigin::Local,
            truncated: None,
        }
    }

    #[test]
    fn receipt_index_skips_invalid_records_and_caps_entries() {
        let valid = receipt_fixture();
        let mut invalid = valid.clone();
        invalid.id = "bad-id".to_owned();
        let entries =
            parse_receipt_index(&serde_json::to_vec(&vec![valid, invalid]).unwrap()).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "123e4567-e89b-12d3-a456-426614174000");
        assert!(parse_receipt_index(b"{}").is_err());
    }

    #[test]
    fn receipt_detail_page_is_bounded_and_checks_expected_id() {
        let receipt = receipt_fixture();
        let bytes = serde_json::to_vec(&receipt).unwrap();
        let page =
            parse_receipt_details(&bytes, "123e4567-e89b-12d3-a456-426614174000", 1).unwrap();
        assert_eq!(page.total, 123);
        assert_eq!(page.items.len(), 50);
        assert_eq!(page.items[0].id, "item-50");
        assert!(parse_receipt_details(&bytes, "123e4567-e89b-12d3-a456-426614174001", 0).is_err());
        assert!(
            parse_receipt_details(&bytes, "123e4567-e89b-12d3-a456-426614174000", 101).is_err()
        );
    }

    #[test]
    fn receipt_export_removes_paths_when_path_logging_is_disabled() {
        let mut receipt = receipt_fixture();
        receipt.path_logging = false;
        scrub_receipt_paths_when_disabled(&mut receipt);
        assert!(receipt.details.iter().all(|detail| detail.path.is_none()));
    }
}
