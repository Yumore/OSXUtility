use app_core::kudu_recovery::{
    decide_kudu_recovery, validate_kudu_recovery_entry, KuduRecoveryDecision, KuduRecoveryEntry,
    KuduRecoveryListing, KuduRecoveryProvider, KuduRecoveryTarget, KUDU_RECOVERY_MAX_ENTRIES,
    KUDU_RECOVERY_PAGE_SIZE,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const MAX_SEALED_BODY_CHARS: usize = 32_768;
const MAX_RECOVERY_STORE_BYTES: u64 = 192 * 1024 * 1024;
static RECOVERY_MUTATION_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsKuduRecovery;

impl KuduRecoveryProvider for WindowsKuduRecovery {
    fn list_page(&self, offset: usize) -> Result<KuduRecoveryListing, String> {
        #[cfg(windows)]
        {
            if offset > KUDU_RECOVERY_MAX_ENTRIES {
                return Err("恢复记录页码超出允许范围。".to_owned());
            }
            let path = recovery_store_path()?;
            read_recovery_page(&path, offset)
        }
        #[cfg(not(windows))]
        {
            let _ = offset;
            Err("Kudu 恢复中心仅支持 Windows。".to_owned())
        }
    }

    fn list_all(&self) -> Result<Vec<KuduRecoveryEntry>, String> {
        #[cfg(windows)]
        {
            let path = recovery_store_path()?;
            let records = read_recovery_records(&path)?;
            decode_recovery_entries(records, unprotect_legacy_body)
        }
        #[cfg(not(windows))]
        {
            Err("Kudu 恢复中心仅支持 Windows。".to_owned())
        }
    }

    fn remove_entry(&self, id: &str) -> Result<(), String> {
        #[cfg(windows)]
        {
            let _guard = RECOVERY_MUTATION_LOCK
                .lock()
                .map_err(|_| "Kudu 恢复记录操作锁已损坏。".to_owned())?;
            let path = recovery_store_path()?;
            remove_recovery_entry_at(&path, id, unprotect_legacy_body)
        }
        #[cfg(not(windows))]
        {
            let _ = id;
            Err("Kudu 恢复中心仅支持 Windows。".to_owned())
        }
    }

    fn restore_entry(&self, id: &str) -> Result<KuduRecoveryEntry, String> {
        #[cfg(windows)]
        {
            let _guard = RECOVERY_MUTATION_LOCK
                .lock()
                .map_err(|_| "Kudu 恢复记录操作锁已损坏。".to_owned())?;
            let path = recovery_store_path()?;
            restore_recovery_entry_at(
                &path,
                id,
                &mut WindowsRecoveryTargetAccess,
                unprotect_legacy_body,
                protect_legacy_body,
            )
        }
        #[cfg(not(windows))]
        {
            let _ = id;
            Err("Kudu 恢复中心仅支持 Windows。".to_owned())
        }
    }

    fn record_change(
        &self,
        source: &str,
        label: &str,
        target: KuduRecoveryTarget,
        before: serde_json::Value,
        after: serde_json::Value,
        apply: &mut dyn FnMut() -> Result<(), String>,
    ) -> Result<(), String> {
        #[cfg(windows)]
        {
            let _guard = RECOVERY_MUTATION_LOCK
                .lock()
                .map_err(|_| "Kudu 恢复记录操作锁已损坏。".to_owned())?;
            let path = recovery_store_path()?;
            record_change_at(
                &path,
                source,
                label,
                target,
                before,
                after,
                apply,
                protect_legacy_body,
            )
        }
        #[cfg(not(windows))]
        {
            let _ = (source, label, target, before, after, apply);
            Err("Kudu 恢复中心仅支持 Windows。".to_owned())
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct SealedRecoveryEntry {
    id: String,
    body: String,
    #[serde(flatten)]
    extra: std::collections::BTreeMap<String, serde_json::Value>,
}

fn run_pending_recovery_change<P, A, T>(
    entry: &mut KuduRecoveryEntry,
    mut persist: P,
    mut apply: A,
    mut timestamp: T,
) -> Result<(), String>
where
    P: FnMut(&KuduRecoveryEntry) -> Result<(), String>,
    A: FnMut() -> Result<(), String>,
    T: FnMut() -> Result<String, String>,
{
    if !validate_kudu_recovery_entry(entry) || entry.status != "pending" {
        return Err("恢复变更记录结构无效。".to_owned());
    }
    // A no-op still runs the requested operation, but needs no rollback record.
    if entry.before == entry.after {
        return apply();
    }
    persist(entry)?;
    match apply() {
        Ok(()) => {
            entry.status = "ready".to_owned();
            entry.error = None;
            entry.updated_at = timestamp().unwrap_or_else(|_| entry.updated_at.clone());
            persist(entry).map_err(|error| {
                format!("变更已执行，但无法将恢复记录标为就绪；待处理记录仍保留：{error}")
            })
        }
        Err(apply_error) => {
            entry.status = "failed".to_owned();
            entry.error = Some(truncate_recovery_error(&apply_error));
            entry.updated_at = timestamp().unwrap_or_else(|_| entry.updated_at.clone());
            match persist(entry) {
                Ok(()) => Err(apply_error),
                Err(journal_error) => Err(format!(
                    "变更失败：{apply_error}；同时无法将恢复记录标为失败：{journal_error}"
                )),
            }
        }
    }
}

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn record_change_at<P>(
    path: &Path,
    source: &str,
    label: &str,
    target: KuduRecoveryTarget,
    before: serde_json::Value,
    after: serde_json::Value,
    apply: &mut dyn FnMut() -> Result<(), String>,
    protect: P,
) -> Result<(), String>
where
    P: FnMut(&[u8]) -> Result<String, String>,
{
    if !is_supported_recovery_change(&target, &before, &after) {
        return Err("恢复日志目标或前后状态无效。".to_owned());
    }
    let created_at = current_utc_timestamp()?;
    let entry = KuduRecoveryEntry {
        version: 1,
        id: new_recovery_id()?,
        created_at: created_at.clone(),
        updated_at: created_at,
        source: source.to_owned(),
        label: String::from_utf16_lossy(&label.encode_utf16().take(512).collect::<Vec<_>>()),
        target,
        before,
        after,
        status: "pending".to_owned(),
        error: None,
    };
    if !validate_kudu_recovery_entry(&entry) {
        return Err("不支持的 DWORD 恢复目标或值。".to_owned());
    }
    let mut protect = protect;
    let mut persist =
        |entry: &KuduRecoveryEntry| persist_recovery_entry_at(path, entry, &mut protect);
    let mut entry = entry;
    run_pending_recovery_change(&mut entry, &mut persist, apply, current_utc_timestamp)
}

/// Keep the write-ahead journal boundary aligned with the core recovery
/// contract. In particular, task and service snapshots are accepted only in
/// their validated shapes; arbitrary paths and operation payloads fail closed.
fn is_supported_recovery_change(
    target: &KuduRecoveryTarget,
    before: &serde_json::Value,
    after: &serde_json::Value,
) -> bool {
    let entry = KuduRecoveryEntry {
        version: 1,
        id: "12345678-1234-1234-1234-123456789abc".to_owned(),
        created_at: "2026-10-23T12:34:56.789Z".to_owned(),
        updated_at: "2026-10-23T12:34:56.789Z".to_owned(),
        source: "privacy".to_owned(),
        label: "validation".to_owned(),
        target: target.clone(),
        before: before.clone(),
        after: after.clone(),
        status: "pending".to_owned(),
        error: None,
    };
    validate_kudu_recovery_entry(&entry)
}

#[cfg(windows)]
fn new_recovery_id() -> Result<String, String> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| format!("生成恢复记录编号失败：{error}"))?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    ))
}

#[cfg(windows)]
fn persist_recovery_entry_at<P>(
    path: &Path,
    entry: &KuduRecoveryEntry,
    mut protect: P,
) -> Result<(), String>
where
    P: FnMut(&[u8]) -> Result<String, String>,
{
    if !validate_kudu_recovery_entry(entry) {
        return Err("恢复记录结构无效。".to_owned());
    }
    let mut records = read_recovery_records(path)?;
    validate_sealed_records(&records)?;
    let plaintext =
        serde_json::to_vec(entry).map_err(|error| format!("序列化恢复记录失败：{error}"))?;
    let body = protect(&plaintext)?;
    if body.len() > MAX_SEALED_BODY_CHARS || !body.is_ascii() {
        return Err("加密恢复记录超过安全上限或编码无效。".to_owned());
    }
    let replacement = SealedRecoveryEntry {
        id: entry.id.clone(),
        body,
        extra: records
            .iter()
            .find(|record| record.id == entry.id)
            .map(|record| record.extra.clone())
            .unwrap_or_default(),
    };
    if let Some(existing) = records.iter_mut().find(|record| record.id == entry.id) {
        *existing = replacement;
    } else {
        if records.len() >= KUDU_RECOVERY_MAX_ENTRIES {
            return Err("Kudu 恢复记录已满，请先清理已完成记录。".to_owned());
        }
        records.insert(0, replacement);
    }
    write_recovery_records_at(path, &records)
}

#[cfg(windows)]
fn recovery_store_path() -> Result<PathBuf, String> {
    let roaming = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| "未设置 APPDATA，无法读取 Kudu 恢复记录。".to_owned())?;
    if !roaming.is_absolute() {
        return Err("APPDATA 必须是绝对路径，无法读取 Kudu 恢复记录。".to_owned());
    }
    Ok(recovery_store_path_under(&roaming, cfg!(debug_assertions)))
}

fn recovery_store_path_under(roaming: &Path, development: bool) -> PathBuf {
    let user_data = roaming.join("Kudu");
    let data_dir = if development {
        user_data.join("Kudu-Dev")
    } else {
        user_data
    };
    data_dir.join("recovery").join("changes.json")
}

#[cfg(windows)]
fn read_recovery_page(path: &Path, offset: usize) -> Result<KuduRecoveryListing, String> {
    let records = read_recovery_records(path)?;
    decode_recovery_page(records, offset, unprotect_legacy_body)
}

#[cfg(windows)]
fn read_recovery_records(path: &Path) -> Result<Vec<SealedRecoveryEntry>, String> {
    use std::io::Read;

    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("读取 Kudu 恢复记录状态失败：{error}")),
    };
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || metadata.len() > MAX_RECOVERY_STORE_BYTES
    {
        return Err("Kudu changes.json 不是受支持的普通文件或超过 192 MiB。".to_owned());
    }
    let mut file =
        std::fs::File::open(path).map_err(|error| format!("打开 Kudu 恢复记录失败：{error}"))?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    Read::by_ref(&mut file)
        .take(MAX_RECOVERY_STORE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("读取 Kudu 恢复记录失败：{error}"))?;
    if bytes.len() as u64 > MAX_RECOVERY_STORE_BYTES {
        return Err("Kudu changes.json 超过 192 MiB。".to_owned());
    }
    serde_json::from_slice(&bytes).map_err(|error| format!("Kudu 恢复记录 JSON 无效：{error}"))
}

fn decode_recovery_page<F>(
    records: Vec<SealedRecoveryEntry>,
    offset: usize,
    mut unprotect: F,
) -> Result<KuduRecoveryListing, String>
where
    F: FnMut(&str) -> Result<String, String>,
{
    validate_sealed_records(&records)?;

    let total = records.len();
    let mut listing = KuduRecoveryListing {
        total,
        ..KuduRecoveryListing::default()
    };
    let end = offset.saturating_add(KUDU_RECOVERY_PAGE_SIZE).min(total);
    for record in records
        .iter()
        .skip(offset.min(total))
        .take(end.saturating_sub(offset))
    {
        let entry = unprotect(&record.body)
            .ok()
            .and_then(|text| serde_json::from_str::<KuduRecoveryEntry>(&text).ok())
            .filter(|entry| entry.id == record.id && validate_kudu_recovery_entry(entry));
        if let Some(entry) = entry {
            listing.entries.push(entry);
        } else {
            listing.unreadable_ids.push(record.id.clone());
        }
    }
    Ok(listing)
}

fn decode_recovery_entries<F>(
    records: Vec<SealedRecoveryEntry>,
    mut unprotect: F,
) -> Result<Vec<KuduRecoveryEntry>, String>
where
    F: FnMut(&str) -> Result<String, String>,
{
    validate_sealed_records(&records)?;
    Ok(records
        .iter()
        .filter_map(|record| {
            unprotect(&record.body)
                .ok()
                .and_then(|text| serde_json::from_str::<KuduRecoveryEntry>(&text).ok())
                .filter(|entry| entry.id == record.id && validate_kudu_recovery_entry(entry))
        })
        .collect())
}

fn validate_sealed_records(records: &[SealedRecoveryEntry]) -> Result<(), String> {
    if records.len() > KUDU_RECOVERY_MAX_ENTRIES
        || records.iter().any(|record| {
            !is_legacy_id(&record.id)
                || record.body.len() > MAX_SEALED_BODY_CHARS
                || !record.body.is_ascii()
        })
        || records
            .iter()
            .map(|record| record.id.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != records.len()
    {
        return Err("Kudu 恢复记录列表无效。".to_owned());
    }
    Ok(())
}

trait RecoveryTargetAccess {
    fn read(&mut self, target: &KuduRecoveryTarget) -> Result<serde_json::Value, String>;
    fn write(
        &mut self,
        target: &KuduRecoveryTarget,
        value: &serde_json::Value,
    ) -> Result<(), String>;
}

fn restore_recovery_state<A: RecoveryTargetAccess>(
    entry: &mut KuduRecoveryEntry,
    access: &mut A,
) -> Result<(), String> {
    let current = access.read(&entry.target)?;
    match decide_kudu_recovery(&current, &entry.before, &entry.after) {
        KuduRecoveryDecision::Conflict => {
            entry.status = "conflict".to_owned();
            entry.error =
                Some("Kudu 修改后此设置又发生变化；为保留较新的状态，本次未写入。".to_owned());
            return Ok(());
        }
        KuduRecoveryDecision::AlreadyRestored => {}
        KuduRecoveryDecision::Restore => access.write(&entry.target, &entry.before)?,
    }
    let verified = access.read(&entry.target)?;
    if decide_kudu_recovery(&verified, &entry.before, &entry.after)
        != KuduRecoveryDecision::AlreadyRestored
    {
        return Err("恢复后的设置未通过验证。".to_owned());
    }
    entry.status = "restored".to_owned();
    entry.error = None;
    Ok(())
}

#[cfg(windows)]
fn restore_recovery_entry_at<A, U, P>(
    path: &Path,
    id: &str,
    access: &mut A,
    mut unprotect: U,
    mut protect: P,
) -> Result<KuduRecoveryEntry, String>
where
    A: RecoveryTargetAccess,
    U: FnMut(&str) -> Result<String, String>,
    P: FnMut(&[u8]) -> Result<String, String>,
{
    if !is_legacy_id(id) {
        return Err("无效的恢复记录编号。".to_owned());
    }
    let mut records = read_recovery_records(path)?;
    validate_sealed_records(&records)?;
    let index = records
        .iter()
        .position(|record| record.id == id)
        .ok_or_else(|| "没有找到该恢复记录。".to_owned())?;
    let mut entry = unprotect(&records[index].body)
        .and_then(|text| {
            serde_json::from_str::<KuduRecoveryEntry>(&text)
                .map_err(|error| format!("恢复记录 JSON 无效：{error}"))
        })
        .map_err(|error| format!("无法读取要恢复的记录：{error}"))?;
    if entry.id != id || !validate_kudu_recovery_entry(&entry) {
        return Err("要恢复的记录结构无效。".to_owned());
    }

    let operation = restore_recovery_state(&mut entry, access);
    if let Err(error) = &operation {
        entry.status = "failed".to_owned();
        entry.error = Some(truncate_recovery_error(error));
    }
    entry.updated_at = current_utc_timestamp()?;
    let updated =
        serde_json::to_vec(&entry).map_err(|error| format!("序列化恢复记录失败：{error}"))?;
    records[index].body = protect(&updated)?;
    write_recovery_records_at(path, &records)?;
    operation.map(|()| entry)
}

fn truncate_recovery_error(error: &str) -> String {
    String::from_utf16_lossy(&error.encode_utf16().take(500).collect::<Vec<_>>())
}

#[cfg(windows)]
fn current_utc_timestamp() -> Result<String, String> {
    use windows::Win32::System::SystemInformation::GetSystemTime;

    let now = unsafe { GetSystemTime() };
    Ok(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond, now.wMilliseconds
    ))
}

#[cfg(windows)]
fn remove_recovery_entry_at<F>(path: &Path, id: &str, mut unprotect: F) -> Result<(), String>
where
    F: FnMut(&str) -> Result<String, String>,
{
    let mut records = read_recovery_records(path)?;
    remove_sealed_entry(&mut records, id, &mut unprotect)?;
    write_recovery_records_at(path, &records)
}

fn remove_sealed_entry<F>(
    records: &mut Vec<SealedRecoveryEntry>,
    id: &str,
    unprotect: &mut F,
) -> Result<(), String>
where
    F: FnMut(&str) -> Result<String, String>,
{
    if !is_legacy_id(id) {
        return Err("无效的恢复记录编号。".to_owned());
    }
    validate_sealed_records(records)?;
    let index = records
        .iter()
        .position(|record| record.id == id)
        .ok_or_else(|| "没有找到该恢复记录。".to_owned())?;
    let record = &records[index];
    let status = unprotect(&record.body)
        .ok()
        .and_then(|text| serde_json::from_str::<KuduRecoveryEntry>(&text).ok())
        .filter(|entry| entry.id == record.id && validate_kudu_recovery_entry(entry))
        .map(|entry| entry.status);
    if status.as_deref() == Some("pending") {
        return Err("处理中或未完成的恢复记录不能删除。".to_owned());
    }
    records.remove(index);
    Ok(())
}

#[cfg(windows)]
fn write_recovery_records_at(path: &Path, records: &[SealedRecoveryEntry]) -> Result<(), String> {
    use std::io::Write;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };

    validate_sealed_records(records)?;
    let bytes = serde_json::to_vec(records)
        .map_err(|error| format!("序列化 Kudu 恢复记录失败：{error}"))?;
    if bytes.len() as u64 > MAX_RECOVERY_STORE_BYTES {
        return Err("Kudu changes.json 超过 192 MiB。".to_owned());
    }
    if !path.is_absolute() {
        return Err("Kudu 恢复记录路径必须是绝对路径。".to_owned());
    }
    let parent = path
        .parent()
        .ok_or_else(|| "Kudu 恢复记录文件缺少父目录。".to_owned())?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("创建 Kudu 恢复记录目录失败：{error}"))?;
    let parent_metadata = std::fs::symlink_metadata(parent)
        .map_err(|error| format!("检查 Kudu 恢复记录目录失败：{error}"))?;
    if !parent_metadata.is_dir() || parent_metadata.file_type().is_symlink() {
        return Err("Kudu 恢复记录父路径不是普通目录。".to_owned());
    }
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err("Kudu changes.json 不是普通文件。".to_owned());
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("检查 Kudu 恢复记录文件失败：{error}")),
    }
    let file_name = path
        .file_name()
        .ok_or_else(|| "Kudu 恢复记录文件缺少文件名。".to_owned())?
        .to_string_lossy();
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| format!("读取系统时间失败：{error}"))?
        .as_nanos();
    let mut last_error = None;
    for attempt in 0..3 {
        let temporary = parent.join(format!(
            "{file_name}.{}.{timestamp}.{attempt}.tmp",
            std::process::id()
        ));
        let result = (|| {
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)
                .map_err(|error| format!("创建恢复记录临时文件失败：{error}"))?;
            file.write_all(&bytes)
                .and_then(|()| file.sync_all())
                .map_err(|error| format!("写入恢复记录失败：{error}"))?;
            drop(file);

            let source = temporary
                .as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>();
            let target = path
                .as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>();
            let moved = unsafe {
                MoveFileExW(
                    PCWSTR::from_raw(source.as_ptr()),
                    PCWSTR::from_raw(target.as_ptr()),
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
            };
            if moved.as_bool() {
                Ok(())
            } else {
                Err(format!(
                    "替换 Kudu 恢复记录失败：{}",
                    std::io::Error::last_os_error()
                ))
            }
        })();
        match result {
            Ok(()) => return Ok(()),
            Err(error) => {
                let _ = std::fs::remove_file(&temporary);
                last_error = Some(error);
            }
        }
    }
    Err(last_error.unwrap_or_else(|| "保存 Kudu 恢复记录失败。".to_owned()))
}

fn is_legacy_id(id: &str) -> bool {
    id.len() == 36
        && id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte) || byte == b'-')
}

#[cfg(windows)]
fn unprotect_legacy_body(body: &str) -> Result<String, String> {
    let ciphertext = decode_base64(body)?;
    let plaintext = dpapi_unprotect(&ciphertext)?;
    String::from_utf8(plaintext).map_err(|_| "恢复记录不是 UTF-8 文本。".to_owned())
}

fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    if input.is_empty() || input.len() % 4 != 0 {
        return Err("恢复记录的 Base64 数据无效。".to_owned());
    }
    let mut output = Vec::with_capacity(input.len() / 4 * 3);
    let chunks = input.as_bytes().chunks_exact(4);
    let chunk_count = input.len() / 4;
    for (index, chunk) in chunks.enumerate() {
        let last = index + 1 == chunk_count;
        let pad = if chunk[3] == b'=' {
            if chunk[2] == b'=' {
                2
            } else {
                1
            }
        } else {
            0
        };
        if (!last && pad != 0)
            || (pad == 2 && chunk[2] != b'=')
            || (pad > 0 && !last)
            || (pad == 1 && chunk[2] == b'=')
            || chunk[..4 - pad]
                .iter()
                .any(|byte| base64_value(*byte).is_none())
            || chunk[4 - pad..].iter().any(|byte| *byte != b'=')
        {
            return Err("恢复记录的 Base64 数据无效。".to_owned());
        }
        let a = base64_value(chunk[0]).ok_or("恢复记录的 Base64 数据无效。")?;
        let b = base64_value(chunk[1]).ok_or("恢复记录的 Base64 数据无效。")?;
        let c = if pad == 2 {
            0
        } else {
            base64_value(chunk[2]).unwrap_or(0)
        };
        let d = if pad > 0 {
            0
        } else {
            base64_value(chunk[3]).unwrap_or(0)
        };
        output.push((a << 2) | (b >> 4));
        if pad < 2 {
            output.push((b << 4) | (c >> 2));
        }
        if pad == 0 {
            output.push((c << 6) | d);
        }
    }
    Ok(output)
}

fn base64_value(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn encode_base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        output.push(ALPHABET[(first >> 2) as usize] as char);
        output.push(ALPHABET[(((first & 0x03) << 4) | (second >> 4)) as usize] as char);
        if chunk.len() > 1 {
            output.push(ALPHABET[(((second & 0x0f) << 2) | (third >> 6)) as usize] as char);
        } else {
            output.push('=');
        }
        if chunk.len() > 2 {
            output.push(ALPHABET[(third & 0x3f) as usize] as char);
        } else {
            output.push('=');
        }
    }
    output
}

#[cfg(windows)]
fn dpapi_unprotect(ciphertext: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    use windows::Win32::System::Memory::LocalFree;

    let input = CRYPT_INTEGER_BLOB {
        cbData: ciphertext
            .len()
            .try_into()
            .map_err(|_| "加密恢复记录过大。")?,
        pbData: ciphertext.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    let succeeded = unsafe {
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if !succeeded.as_bool() {
        return Err(format!(
            "无法解密 Kudu 恢复记录：{}",
            windows::core::Error::from_win32()
        ));
    }
    let plaintext =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    let _ = unsafe { LocalFree(windows::Win32::Foundation::HLOCAL(output.pbData as isize)) };
    Ok(plaintext)
}

#[cfg(not(windows))]
fn unprotect_legacy_body(_body: &str) -> Result<String, String> {
    Err("Kudu 恢复记录仅支持 Windows DPAPI。".to_owned())
}

#[cfg(windows)]
fn protect_legacy_body(plaintext: &[u8]) -> Result<String, String> {
    let ciphertext = dpapi_protect(plaintext)?;
    Ok(encode_base64(&ciphertext))
}

#[cfg(not(windows))]
fn protect_legacy_body(_plaintext: &[u8]) -> Result<String, String> {
    Err("Kudu 恢复记录仅支持 Windows DPAPI。".to_owned())
}

#[cfg(windows)]
fn dpapi_protect(plaintext: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    use windows::Win32::System::Memory::LocalFree;

    let input = CRYPT_INTEGER_BLOB {
        cbData: plaintext.len().try_into().map_err(|_| "恢复记录过大。")?,
        pbData: plaintext.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    let succeeded = unsafe {
        CryptProtectData(
            &input,
            windows::core::PCWSTR::null(),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if !succeeded.as_bool() {
        return Err(format!(
            "无法保护 Kudu 恢复记录：{}",
            windows::core::Error::from_win32()
        ));
    }
    let ciphertext =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    let _ = unsafe { LocalFree(windows::Win32::Foundation::HLOCAL(output.pbData as isize)) };
    Ok(ciphertext)
}

#[cfg(windows)]
struct WindowsRecoveryTargetAccess;

#[cfg(windows)]
impl RecoveryTargetAccess for WindowsRecoveryTargetAccess {
    fn read(&mut self, target: &KuduRecoveryTarget) -> Result<serde_json::Value, String> {
        match target {
            KuduRecoveryTarget::RegistryDword { key, name } => read_registry_dword(key, name),
            KuduRecoveryTarget::RegistryString { key, name } => read_registry_string(key, name),
            KuduRecoveryTarget::TaskEnabled { name } => read_task_enabled(name),
            KuduRecoveryTarget::ServiceStart { name } => read_service_target(name),
        }
    }

    fn write(
        &mut self,
        target: &KuduRecoveryTarget,
        value: &serde_json::Value,
    ) -> Result<(), String> {
        match target {
            KuduRecoveryTarget::RegistryDword { key, name } => {
                write_registry_dword(key, name, value)
            }
            KuduRecoveryTarget::RegistryString { key, name } => {
                write_registry_string(key, name, value)
            }
            KuduRecoveryTarget::TaskEnabled { name } => write_task_enabled(name, value),
            KuduRecoveryTarget::ServiceStart { name } => write_service_target(name, value),
        }
    }
}

#[cfg(windows)]
fn read_task_enabled(name: &str) -> Result<serde_json::Value, String> {
    super::kudu_task_scheduler::read_task_enabled(name).map(serde_json::Value::Bool)
}

#[cfg(not(windows))]
fn read_task_enabled(_name: &str) -> Result<serde_json::Value, String> {
    Err("Kudu 恢复记录仅支持 Windows。".to_owned())
}

#[cfg(windows)]
fn write_task_enabled(name: &str, value: &serde_json::Value) -> Result<(), String> {
    let enabled = value
        .as_bool()
        .ok_or_else(|| "恢复目标计划任务状态无效。".to_owned())?;
    super::kudu_task_scheduler::set_task_enabled(name, enabled)
}

#[cfg(not(windows))]
fn write_task_enabled(_name: &str, _value: &serde_json::Value) -> Result<(), String> {
    Err("Kudu 恢复记录仅支持 Windows。".to_owned())
}

#[cfg(windows)]
struct RecoveryServiceHandle(windows::Win32::Security::SC_HANDLE);

#[cfg(windows)]
impl Drop for RecoveryServiceHandle {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Services::CloseServiceHandle(self.0) };
    }
}

#[cfg(windows)]
fn open_recovery_service(name: &str, desired_access: u32) -> Result<RecoveryServiceHandle, String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Services::{OpenSCManagerW, OpenServiceW, SC_MANAGER_CONNECT};

    let manager = RecoveryServiceHandle(
        unsafe { OpenSCManagerW(None, None, SC_MANAGER_CONNECT) }
            .map_err(|error| format!("打开服务管理器失败：{error}"))?,
    );
    let wide_name = name.encode_utf16().chain([0]).collect::<Vec<_>>();
    unsafe { OpenServiceW(manager.0, PCWSTR(wide_name.as_ptr()), desired_access) }
        .map(RecoveryServiceHandle)
        .map_err(|error| format!("打开恢复目标服务失败：{error}"))
}

#[cfg(windows)]
fn query_recovery_service_status(service: &RecoveryServiceHandle) -> Result<u32, String> {
    use windows::Win32::System::Services::{
        QueryServiceStatusEx, SC_STATUS_PROCESS_INFO, SERVICE_STATUS_PROCESS,
    };

    let mut buffer = [0u8; std::mem::size_of::<SERVICE_STATUS_PROCESS>()];
    let mut needed = 0;
    if !unsafe {
        QueryServiceStatusEx(
            service.0,
            SC_STATUS_PROCESS_INFO,
            Some(&mut buffer),
            &mut needed,
        )
    }
    .as_bool()
    {
        return Err(format!(
            "读取恢复目标服务状态失败：{}",
            windows::core::Error::from_win32()
        ));
    }
    let status =
        unsafe { std::ptr::read_unaligned(buffer.as_ptr().cast::<SERVICE_STATUS_PROCESS>()) };
    Ok(status.dwCurrentState.0)
}

#[cfg(windows)]
fn read_service_target(name: &str) -> Result<serde_json::Value, String> {
    use windows::Win32::System::Services::{
        SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_STOPPED,
    };

    let key = format!("HKLM\\SYSTEM\\CurrentControlSet\\Services\\{name}");
    let start = read_registry_dword(&key, "Start")?;
    let start = start
        .as_u64()
        .filter(|value| *value <= 4)
        .ok_or_else(|| "恢复目标服务启动类型不可读取。".to_owned())?;
    let delayed = read_registry_dword(&key, "DelayedAutoStart")?;
    if !delayed.is_null() && !delayed.as_u64().is_some_and(|value| value <= 1) {
        return Err("恢复目标服务延迟启动标志无效。".to_owned());
    }
    let service = open_recovery_service(name, SERVICE_QUERY_STATUS)?;
    let status = query_recovery_service_status(&service)?;
    let running = if status == SERVICE_RUNNING.0 {
        true
    } else if status == SERVICE_STOPPED.0 {
        false
    } else {
        return Err("恢复目标服务处于启动或停止过渡状态。".to_owned());
    };
    Ok(serde_json::json!({"start": start, "delayed": delayed, "running": running}))
}

#[cfg(not(windows))]
fn read_service_target(_name: &str) -> Result<serde_json::Value, String> {
    Err("Kudu 恢复记录仅支持 Windows。".to_owned())
}

#[cfg(windows)]
fn write_service_target(name: &str, value: &serde_json::Value) -> Result<(), String> {
    let object = value
        .as_object()
        .ok_or_else(|| "恢复目标服务状态无效。".to_owned())?;
    let start = object
        .get("start")
        .and_then(serde_json::Value::as_u64)
        .filter(|value| *value <= 4)
        .ok_or_else(|| "恢复目标服务启动类型无效。".to_owned())? as u32;
    let delayed = object
        .get("delayed")
        .ok_or_else(|| "恢复目标服务延迟启动标志无效。".to_owned())?;
    if !delayed.is_null() && !delayed.as_u64().is_some_and(|value| value <= 1) {
        return Err("恢复目标服务延迟启动标志无效。".to_owned());
    }
    let running = object
        .get("running")
        .and_then(serde_json::Value::as_bool)
        .ok_or_else(|| "恢复目标服务运行状态无效。".to_owned())?;

    let mut failures = Vec::new();
    if let Err(error) = set_service_start_type(name, start) {
        failures.push(error);
    }
    if let Err(error) = set_service_delayed_start(name, delayed) {
        failures.push(error);
    }
    if let Some(error) = failures.into_iter().next() {
        return Err(error);
    }
    set_service_running(name, running)
}

#[cfg(not(windows))]
fn write_service_target(_name: &str, _value: &serde_json::Value) -> Result<(), String> {
    Err("Kudu 恢复记录仅支持 Windows。".to_owned())
}

#[cfg(windows)]
fn set_service_start_type(name: &str, start: u32) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Services::{
        ChangeServiceConfigW, SERVICE_AUTO_START, SERVICE_BOOT_START, SERVICE_CHANGE_CONFIG,
        SERVICE_DEMAND_START, SERVICE_DISABLED, SERVICE_ERROR, SERVICE_NO_CHANGE,
        SERVICE_SYSTEM_START,
    };

    let start_type = match start {
        0 => SERVICE_BOOT_START,
        1 => SERVICE_SYSTEM_START,
        2 => SERVICE_AUTO_START,
        3 => SERVICE_DEMAND_START,
        4 => SERVICE_DISABLED,
        _ => return Err("恢复目标服务启动类型无效。".to_owned()),
    };
    let service = open_recovery_service(name, SERVICE_CHANGE_CONFIG)?;
    let null = PCWSTR::null();
    if unsafe {
        ChangeServiceConfigW(
            service.0,
            SERVICE_NO_CHANGE,
            start_type,
            SERVICE_ERROR(SERVICE_NO_CHANGE),
            null,
            null,
            None,
            null,
            null,
            null,
            null,
        )
    }
    .as_bool()
    {
        Ok(())
    } else {
        Err(format!(
            "设置恢复目标服务启动类型失败：{}",
            windows::core::Error::from_win32()
        ))
    }
}

#[cfg(windows)]
fn set_service_delayed_start(name: &str, value: &serde_json::Value) -> Result<(), String> {
    let key = format!("HKLM\\SYSTEM\\CurrentControlSet\\Services\\{name}");
    write_existing_registry_dword(&key, "DelayedAutoStart", value)
}

#[cfg(windows)]
fn set_service_running(name: &str, running: bool) -> Result<(), String> {
    use windows::Win32::System::Services::{
        ControlService, StartServiceW, SERVICE_CONTROL_STOP, SERVICE_QUERY_STATUS, SERVICE_RUNNING,
        SERVICE_START, SERVICE_STATUS, SERVICE_STOP, SERVICE_STOPPED,
    };

    let access = SERVICE_QUERY_STATUS | if running { SERVICE_START } else { SERVICE_STOP };
    let service = open_recovery_service(name, access)?;
    let current = query_recovery_service_status(&service)?;
    if current
        == if running {
            SERVICE_RUNNING.0
        } else {
            SERVICE_STOPPED.0
        }
    {
        return Ok(());
    }
    if running {
        if !unsafe { StartServiceW(service.0, None) }.as_bool() {
            let error = windows::core::Error::from_win32();
            if query_recovery_service_status(&service)? == SERVICE_RUNNING.0 {
                return Ok(());
            }
            return Err(format!("启动恢复目标服务失败：{error}"));
        }
    } else {
        let mut status = SERVICE_STATUS::default();
        if !unsafe { ControlService(service.0, SERVICE_CONTROL_STOP, &mut status) }.as_bool() {
            let error = windows::core::Error::from_win32();
            if query_recovery_service_status(&service)? == SERVICE_STOPPED.0 {
                return Ok(());
            }
            return Err(format!("停止恢复目标服务失败：{error}"));
        }
    }
    for _ in 0..100 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        let current = query_recovery_service_status(&service)?;
        if current
            == if running {
                SERVICE_RUNNING.0
            } else {
                SERVICE_STOPPED.0
            }
        {
            return Ok(());
        }
    }
    Err(if running {
        "恢复目标服务启动超时。".to_owned()
    } else {
        "恢复目标服务停止超时。".to_owned()
    })
}

#[cfg(windows)]
struct RecoveryRegistryKey(windows::Win32::System::Registry::HKEY);

#[cfg(windows)]
impl Drop for RecoveryRegistryKey {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Registry::RegCloseKey(self.0) };
    }
}

#[cfg(windows)]
fn recovery_registry_root(
    key: &str,
) -> Result<(windows::Win32::System::Registry::HKEY, &str), String> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

    if let Some(subkey) = key.strip_prefix("HKCU\\") {
        Ok((HKEY_CURRENT_USER, subkey))
    } else if let Some(subkey) = key.strip_prefix("HKLM\\") {
        Ok((HKEY_LOCAL_MACHINE, subkey))
    } else {
        Err("恢复记录中的注册表根键不受支持。".to_owned())
    }
}

#[cfg(windows)]
fn read_registry_dword(key: &str, name: &str) -> Result<serde_json::Value, String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegOpenKeyExW, RegQueryValueExW, HKEY, KEY_QUERY_VALUE, REG_DWORD, REG_VALUE_TYPE,
    };

    let (root, subkey) = recovery_registry_root(key)?;
    let subkey = subkey.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let mut opened = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR::from_raw(subkey.as_ptr()),
            0,
            KEY_QUERY_VALUE,
            &mut opened,
        )
    };
    if status.0 == 2 || status.0 == 3 {
        return Ok(serde_json::Value::Null);
    }
    if status.0 != 0 {
        return Err(format!("打开恢复目标注册表项失败：Win32 {}。", status.0));
    }
    let _opened = RecoveryRegistryKey(opened);
    let name = name.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let mut value_type = REG_VALUE_TYPE::default();
    let mut length = 0u32;
    let status = unsafe {
        RegQueryValueExW(
            opened,
            PCWSTR::from_raw(name.as_ptr()),
            None,
            Some(&mut value_type),
            None,
            Some(&mut length),
        )
    };
    if status.0 == 2 {
        return Ok(serde_json::Value::Null);
    }
    if status.0 != 0 {
        return Err(format!("读取恢复目标注册表值失败：Win32 {}。", status.0));
    }
    if value_type != REG_DWORD || length != std::mem::size_of::<u32>() as u32 {
        return Err("恢复目标注册表值不是 DWORD。".to_owned());
    }
    let mut value = 0u32;
    let bytes = unsafe {
        std::slice::from_raw_parts_mut(
            (&mut value as *mut u32).cast::<u8>(),
            std::mem::size_of::<u32>(),
        )
    };
    let status = unsafe {
        RegQueryValueExW(
            opened,
            PCWSTR::from_raw(name.as_ptr()),
            None,
            Some(&mut value_type),
            Some(bytes.as_mut_ptr()),
            Some(&mut length),
        )
    };
    if status.0 != 0 || length != std::mem::size_of::<u32>() as u32 || value_type != REG_DWORD {
        return Err(format!(
            "重新读取恢复目标注册表值失败：Win32 {}。",
            status.0
        ));
    }
    Ok(serde_json::json!(value))
}

#[cfg(windows)]
fn write_registry_dword(key: &str, name: &str, value: &serde_json::Value) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, KEY_SET_VALUE,
        REG_DWORD, REG_OPTION_NON_VOLATILE,
    };

    let (root, subkey) = recovery_registry_root(key)?;
    let subkey = subkey.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let name = name.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    if value.is_null() {
        let mut opened = HKEY::default();
        let status = unsafe {
            RegOpenKeyExW(
                root,
                PCWSTR::from_raw(subkey.as_ptr()),
                0,
                KEY_SET_VALUE,
                &mut opened,
            )
        };
        if status.0 == 2 || status.0 == 3 {
            return Ok(());
        }
        if status.0 != 0 {
            return Err(format!("打开恢复目标注册表项失败：Win32 {}。", status.0));
        }
        let _opened = RecoveryRegistryKey(opened);
        let status = unsafe { RegDeleteValueW(opened, PCWSTR::from_raw(name.as_ptr())) };
        if status.0 == 0 || status.0 == 2 {
            return Ok(());
        }
        return Err(format!("删除恢复目标注册表值失败：Win32 {}。", status.0));
    }

    let value = value
        .as_u64()
        .filter(|value| *value <= u32::MAX as u64)
        .ok_or_else(|| "恢复目标 DWORD 值超出范围。".to_owned())? as u32;
    let mut opened = HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            root,
            PCWSTR::from_raw(subkey.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut opened,
            None,
        )
    };
    if status.0 != 0 {
        return Err(format!("打开恢复目标注册表项失败：Win32 {}。", status.0));
    }
    let _opened = RecoveryRegistryKey(opened);
    let bytes = value.to_le_bytes();
    let status = unsafe {
        RegSetValueExW(
            opened,
            PCWSTR::from_raw(name.as_ptr()),
            0,
            REG_DWORD,
            Some(&bytes),
        )
    };
    if status.0 == 0 {
        Ok(())
    } else {
        Err(format!("写入恢复目标注册表值失败：Win32 {}。", status.0))
    }
}

#[cfg(windows)]
fn read_registry_string(key: &str, name: &str) -> Result<serde_json::Value, String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegOpenKeyExW, RegQueryValueExW, HKEY, KEY_QUERY_VALUE, REG_SZ, REG_VALUE_TYPE,
    };

    let (root, subkey) = recovery_registry_root(key)?;
    let subkey = subkey.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let mut opened = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR::from_raw(subkey.as_ptr()),
            0,
            KEY_QUERY_VALUE,
            &mut opened,
        )
    };
    if status.0 == 2 || status.0 == 3 {
        return Ok(serde_json::Value::Null);
    }
    if status.0 != 0 {
        return Err(format!("打开恢复目标注册表项失败：Win32 {}。", status.0));
    }
    let _opened = RecoveryRegistryKey(opened);
    let name = name.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let mut value_type = REG_VALUE_TYPE::default();
    let mut length = 0u32;
    let status = unsafe {
        RegQueryValueExW(
            opened,
            PCWSTR::from_raw(name.as_ptr()),
            None,
            Some(&mut value_type),
            None,
            Some(&mut length),
        )
    };
    if status.0 == 2 {
        return Ok(serde_json::Value::Null);
    }
    if status.0 != 0 {
        return Err(format!("读取恢复目标注册表值失败：Win32 {}。", status.0));
    }
    if value_type != REG_SZ || length < 2 || length > 8_194 || length % 2 != 0 {
        return Err("恢复目标注册表值不是有效且有界的 REG_SZ。".to_owned());
    }
    let mut bytes = vec![0u8; length as usize];
    let status = unsafe {
        RegQueryValueExW(
            opened,
            PCWSTR::from_raw(name.as_ptr()),
            None,
            Some(&mut value_type),
            Some(bytes.as_mut_ptr()),
            Some(&mut length),
        )
    };
    if status.0 != 0 || value_type != REG_SZ || length as usize != bytes.len() {
        return Err(format!(
            "重新读取恢复目标 REG_SZ 失败：Win32 {}。",
            status.0
        ));
    }
    let mut units = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect::<Vec<_>>();
    if units.pop() != Some(0) || units.contains(&0) {
        return Err("恢复目标 REG_SZ 不是单一空终止字符串。".to_owned());
    }
    let value =
        String::from_utf16(&units).map_err(|_| "恢复目标 REG_SZ 含无效 UTF-16。".to_owned())?;
    Ok(serde_json::json!(value))
}

#[cfg(windows)]
fn write_registry_string(key: &str, name: &str, value: &serde_json::Value) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, KEY_SET_VALUE,
        REG_OPTION_NON_VOLATILE, REG_SZ,
    };

    let (root, subkey) = recovery_registry_root(key)?;
    let subkey = subkey.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let name = name.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    if value.is_null() {
        let mut opened = HKEY::default();
        let status = unsafe {
            RegOpenKeyExW(
                root,
                PCWSTR::from_raw(subkey.as_ptr()),
                0,
                KEY_SET_VALUE,
                &mut opened,
            )
        };
        if status.0 == 2 || status.0 == 3 {
            return Ok(());
        }
        if status.0 != 0 {
            return Err(format!("打开恢复目标注册表项失败：Win32 {}。", status.0));
        }
        let _opened = RecoveryRegistryKey(opened);
        let status = unsafe { RegDeleteValueW(opened, PCWSTR::from_raw(name.as_ptr())) };
        return if status.0 == 0 || status.0 == 2 {
            Ok(())
        } else {
            Err(format!("删除恢复目标注册表值失败：Win32 {}。", status.0))
        };
    }

    let value = value
        .as_str()
        .filter(|value| value.encode_utf16().count() <= 4_096 && !value.contains('\0'))
        .ok_or_else(|| "恢复目标 REG_SZ 值超出范围或含空字符。".to_owned())?;
    let mut units = value.encode_utf16().collect::<Vec<_>>();
    units.push(0);
    let bytes = units
        .iter()
        .flat_map(|unit| unit.to_le_bytes())
        .collect::<Vec<_>>();
    let mut opened = HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            root,
            PCWSTR::from_raw(subkey.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut opened,
            None,
        )
    };
    if status.0 != 0 {
        return Err(format!("打开恢复目标注册表项失败：Win32 {}。", status.0));
    }
    let _opened = RecoveryRegistryKey(opened);
    let status = unsafe {
        RegSetValueExW(
            opened,
            PCWSTR::from_raw(name.as_ptr()),
            0,
            REG_SZ,
            Some(&bytes),
        )
    };
    if status.0 == 0 {
        Ok(())
    } else {
        Err(format!("写入恢复目标 REG_SZ 失败：Win32 {}。", status.0))
    }
}

#[cfg(windows)]
fn write_existing_registry_dword(
    key: &str,
    name: &str,
    value: &serde_json::Value,
) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, KEY_SET_VALUE, REG_DWORD,
    };

    let (root, subkey) = recovery_registry_root(key)?;
    let subkey = subkey.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let name = name.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
    let mut opened = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR::from_raw(subkey.as_ptr()),
            0,
            KEY_SET_VALUE,
            &mut opened,
        )
    };
    if status.0 != 0 {
        return Err(format!(
            "打开既有恢复目标注册表项失败：Win32 {}。",
            status.0
        ));
    }
    let _opened = RecoveryRegistryKey(opened);
    if value.is_null() {
        let status = unsafe { RegDeleteValueW(opened, PCWSTR::from_raw(name.as_ptr())) };
        if status.0 == 0 || status.0 == 2 {
            return Ok(());
        }
        return Err(format!("删除恢复目标注册表值失败：Win32 {}。", status.0));
    }

    let value = value
        .as_u64()
        .filter(|value| *value <= u32::MAX as u64)
        .ok_or_else(|| "恢复目标 DWORD 值超出范围。".to_owned())? as u32;
    let bytes = value.to_le_bytes();
    let status = unsafe {
        RegSetValueExW(
            opened,
            PCWSTR::from_raw(name.as_ptr()),
            0,
            REG_DWORD,
            Some(&bytes),
        )
    };
    if status.0 == 0 {
        Ok(())
    } else {
        Err(format!("写入恢复目标注册表值失败：Win32 {}。", status.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn write_ahead_journal_accepts_only_valid_registry_task_and_service_snapshots() {
        assert!(is_supported_recovery_change(
            &KuduRecoveryTarget::TaskEnabled {
                name: "\\Microsoft\\Windows\\Maps\\MapsUpdateTask".to_owned(),
            },
            &json!(true),
            &json!(false),
        ));
        assert!(is_supported_recovery_change(
            &KuduRecoveryTarget::ServiceStart {
                name: "DiagTrack".to_owned(),
            },
            &json!({"start": 2, "delayed": null, "running": true}),
            &json!({"start": 4, "delayed": 0, "running": true}),
        ));
        assert!(is_supported_recovery_change(
            &KuduRecoveryTarget::RegistryDword {
                key: "HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\DataCollection".to_owned(),
                name: "AllowTelemetry".to_owned(),
            },
            &json!(null),
            &json!(0),
        ));

        assert!(!is_supported_recovery_change(
            &KuduRecoveryTarget::TaskEnabled {
                name: "\\Microsoft\\Windows\\Maps\\MapsUpdateTask:OtherTask".to_owned(),
            },
            &json!(true),
            &json!(false),
        ));
        assert!(!is_supported_recovery_change(
            &KuduRecoveryTarget::ServiceStart {
                name: "DiagTrack".to_owned(),
            },
            &json!({"start": 2, "delayed": null, "running": true}),
            &json!("disable-service"),
        ));
        assert!(!is_supported_recovery_change(
            &KuduRecoveryTarget::RegistryDword {
                key: "HKLM\\SOFTWARE\\Example\\bad$key".to_owned(),
                name: "Enabled".to_owned(),
            },
            &json!(1),
            &json!(0),
        ));
    }

    fn id(suffix: char) -> String {
        format!("12345678-1234-1234-1234-123456789ab{suffix}")
    }

    #[test]
    fn resolves_packaged_and_development_recovery_locations() {
        let roaming = Path::new("C:\\Users\\Example\\AppData\\Roaming");
        assert_eq!(
            recovery_store_path_under(roaming, false),
            roaming.join("Kudu").join("recovery").join("changes.json")
        );
        assert_eq!(
            recovery_store_path_under(roaming, true),
            roaming
                .join("Kudu")
                .join("Kudu-Dev")
                .join("recovery")
                .join("changes.json")
        );
    }

    fn sealed(id: &str, body: &str) -> SealedRecoveryEntry {
        SealedRecoveryEntry {
            id: id.to_owned(),
            body: body.to_owned(),
            extra: std::collections::BTreeMap::new(),
        }
    }

    fn valid_entry(id: &str) -> String {
        json!({
            "version": 1,
            "id": id,
            "createdAt": "2026-10-23T12:34:56.789Z",
            "updatedAt": "2026-10-23T12:34:56.789Z",
            "source": "privacy",
            "label": "Camera access",
            "target": { "kind": "registry-dword", "key": "HKCU\\Software\\Example", "name": "Enabled" },
            "before": 1,
            "after": null,
            "status": "ready"
        })
        .to_string()
    }

    #[derive(Default)]
    struct FakeRecoveryTargets {
        current: serde_json::Value,
        writes: Vec<serde_json::Value>,
        apply_writes: bool,
    }

    impl RecoveryTargetAccess for FakeRecoveryTargets {
        fn read(&mut self, _target: &KuduRecoveryTarget) -> Result<serde_json::Value, String> {
            Ok(self.current.clone())
        }

        fn write(
            &mut self,
            _target: &KuduRecoveryTarget,
            value: &serde_json::Value,
        ) -> Result<(), String> {
            self.writes.push(value.clone());
            if self.apply_writes {
                self.current = value.clone();
            }
            Ok(())
        }
    }

    #[test]
    fn list_page_decrypts_only_requested_entries_and_keeps_order() {
        let first = id('a');
        let second = id('b');
        let records = vec![sealed(&first, "first"), sealed(&second, "second")];
        let listing = decode_recovery_page(records, 1, |body| match body {
            "second" => Ok(valid_entry(&second)),
            _ => Err("unexpected decrypt".to_owned()),
        })
        .expect("decode recovery page");

        assert_eq!(listing.total, 2);
        assert_eq!(listing.entries.len(), 1);
        assert_eq!(listing.entries[0].id, second);
        assert!(listing.unreadable_ids.is_empty());
    }

    #[test]
    fn unreadable_entry_is_reported_by_id_without_failing_other_rows() {
        let first = id('a');
        let second = id('b');
        let listing = decode_recovery_page(
            vec![sealed(&first, "broken"), sealed(&second, "good")],
            0,
            |body| {
                if body == "good" {
                    Ok(valid_entry(&second))
                } else {
                    Err("decryption failed".to_owned())
                }
            },
        )
        .expect("decode recovery page");
        assert_eq!(listing.entries.len(), 1);
        assert_eq!(listing.unreadable_ids, vec![first]);
    }

    #[test]
    fn export_skips_unreadable_entries_and_preserves_valid_entry_order() {
        let first = id('a');
        let unreadable = id('b');
        let last = id('c');
        let entries = decode_recovery_entries(
            vec![
                sealed(&first, "first"),
                sealed(&unreadable, "unreadable"),
                sealed(&last, "last"),
            ],
            |body| match body {
                "first" => Ok(valid_entry(&first)),
                "last" => Ok(valid_entry(&last)),
                _ => Err("无法解密".to_owned()),
            },
        )
        .expect("decode export entries");

        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.id.as_str())
                .collect::<Vec<_>>(),
            vec![first.as_str(), last.as_str()]
        );
    }

    #[test]
    fn removal_preserves_pending_entries_and_allows_completed_or_unreadable_entries() {
        let ready = id('a');
        let pending = id('b');
        let unreadable = id('c');
        let mut pending_entry: serde_json::Value =
            serde_json::from_str(&valid_entry(&pending)).expect("parse test recovery entry");
        pending_entry["status"] = json!("pending");
        let pending_body = pending_entry.to_string();
        let mut records = vec![
            sealed(&ready, "ready"),
            sealed(&pending, &pending_body),
            sealed(&unreadable, "unreadable"),
        ];
        let mut unprotect = |body: &str| match body {
            "ready" => Ok(valid_entry(&ready)),
            value if value == pending_body => Ok(value.to_owned()),
            _ => Err("无法解密".to_owned()),
        };

        remove_sealed_entry(&mut records, &ready, &mut unprotect).expect("remove completed entry");
        assert!(remove_sealed_entry(&mut records, &pending, &mut unprotect).is_err());
        assert!(remove_sealed_entry(&mut records, &unreadable, &mut unprotect).is_ok());
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].id, pending);
    }

    #[test]
    fn restore_state_preserves_conflicts_and_verifies_safe_restores() {
        let mut entry: KuduRecoveryEntry =
            serde_json::from_str(&valid_entry(&id('a'))).expect("parse recovery entry");
        entry.before = json!(3);
        entry.after = json!(1);
        let mut conflict = FakeRecoveryTargets {
            current: json!(2),
            ..FakeRecoveryTargets::default()
        };
        restore_recovery_state(&mut entry, &mut conflict).expect("keep conflicting state");
        assert_eq!(entry.status, "conflict");
        assert!(conflict.writes.is_empty());

        entry.status = "ready".to_owned();
        entry.error = None;
        let mut already_restored = FakeRecoveryTargets {
            current: json!(3),
            ..FakeRecoveryTargets::default()
        };
        restore_recovery_state(&mut entry, &mut already_restored)
            .expect("verify already-restored state");
        assert_eq!(entry.status, "restored");
        assert!(already_restored.writes.is_empty());

        entry.status = "ready".to_owned();
        let mut restore = FakeRecoveryTargets {
            current: json!(1),
            apply_writes: true,
            ..FakeRecoveryTargets::default()
        };
        restore_recovery_state(&mut entry, &mut restore).expect("restore original value");
        assert_eq!(entry.status, "restored");
        assert_eq!(restore.writes, vec![json!(3)]);
    }

    #[test]
    fn restore_state_reports_failed_verification() {
        let mut entry: KuduRecoveryEntry =
            serde_json::from_str(&valid_entry(&id('a'))).expect("parse recovery entry");
        entry.before = json!(3);
        entry.after = json!(1);
        let mut access = FakeRecoveryTargets {
            current: json!(1),
            apply_writes: false,
            ..FakeRecoveryTargets::default()
        };

        assert!(restore_recovery_state(&mut entry, &mut access).is_err());
        assert_eq!(access.writes, vec![json!(3)]);
    }

    #[cfg(windows)]
    #[test]
    fn removes_a_record_with_atomic_file_replacement() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static NEXT_TEMP_DIR: AtomicUsize = AtomicUsize::new(0);

        let suffix = NEXT_TEMP_DIR.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "antidefender-kudu-recovery-remove-{}-{suffix}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).expect("create recovery test directory");
        let path = directory.join("changes.json");
        let ready = id('a');
        let keep = id('b');
        let mut survivor = sealed(&keep, "keep");
        survivor
            .extra
            .insert("futureField".to_owned(), json!({"kept": true}));
        let records = vec![sealed(&ready, "ready"), survivor];
        std::fs::write(&path, serde_json::to_vec(&records).unwrap())
            .expect("write isolated recovery store");

        remove_recovery_entry_at(&path, &ready, |body| match body {
            "ready" => Ok(valid_entry(&ready)),
            _ => Err("unexpected record".to_owned()),
        })
        .expect("remove recovery record");

        let remaining: Vec<SealedRecoveryEntry> =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, keep);
        assert_eq!(
            remaining[0].extra.get("futureField"),
            Some(&json!({"kept": true}))
        );
        assert_eq!(std::fs::read_dir(&directory).unwrap().count(), 1);
        std::fs::remove_dir_all(directory).expect("remove recovery test directory");
    }

    #[cfg(windows)]
    #[test]
    fn restores_only_matching_registry_values_and_persists_verified_status() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static NEXT_TEMP_DIR: AtomicUsize = AtomicUsize::new(0);

        let suffix = NEXT_TEMP_DIR.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "antidefender-kudu-recovery-restore-{}-{suffix}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).expect("create recovery test directory");
        let path = directory.join("changes.json");
        let entry_id = id('a');
        let mut entry: KuduRecoveryEntry =
            serde_json::from_str(&valid_entry(&entry_id)).expect("parse recovery test entry");
        entry.before = json!(3);
        entry.after = json!(1);
        let body = encode_base64(&serde_json::to_vec(&entry).unwrap());
        let records = vec![sealed(&entry_id, &body)];
        std::fs::write(&path, serde_json::to_vec(&records).unwrap())
            .expect("write isolated recovery store");

        let mut access = FakeRecoveryTargets {
            current: json!(1),
            apply_writes: true,
            ..FakeRecoveryTargets::default()
        };
        let unprotect = |body: &str| {
            String::from_utf8(decode_base64(body).map_err(|error| error.to_owned())?)
                .map_err(|error| error.to_string())
        };
        let protect = |plaintext: &[u8]| Ok(encode_base64(plaintext));
        let restored = restore_recovery_entry_at(&path, &entry_id, &mut access, unprotect, protect)
            .expect("restore isolated registry entry");
        assert_eq!(restored.status, "restored");
        assert_eq!(access.writes, vec![json!(3)]);

        let records = read_recovery_records(&path).expect("read updated store");
        let persisted: KuduRecoveryEntry =
            serde_json::from_str(&unprotect(&records[0].body).expect("unprotect updated entry"))
                .expect("parse updated entry");
        assert_eq!(persisted.status, "restored");
        assert!(persisted.error.is_none());
        assert!(app_core::kudu_recovery::validate_kudu_recovery_entry(
            &persisted
        ));
        std::fs::remove_dir_all(directory).expect("remove recovery test directory");
    }

    #[cfg(windows)]
    #[test]
    fn failed_restore_persists_failure_status() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        static NEXT_TEMP_DIR: AtomicUsize = AtomicUsize::new(0);

        let suffix = NEXT_TEMP_DIR.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "antidefender-kudu-recovery-failure-{}-{suffix}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).expect("create recovery test directory");
        let path = directory.join("changes.json");
        let entry_id = id('a');
        let mut entry: KuduRecoveryEntry =
            serde_json::from_str(&valid_entry(&entry_id)).expect("parse recovery test entry");
        entry.before = json!(3);
        entry.after = json!(1);
        let body = encode_base64(&serde_json::to_vec(&entry).unwrap());
        std::fs::write(
            &path,
            serde_json::to_vec(&vec![sealed(&entry_id, &body)]).unwrap(),
        )
        .expect("write isolated recovery store");

        let mut access = FakeRecoveryTargets {
            current: json!(1),
            apply_writes: false,
            ..FakeRecoveryTargets::default()
        };
        let unprotect = |body: &str| {
            String::from_utf8(decode_base64(body).map_err(|error| error.to_owned())?)
                .map_err(|error| error.to_string())
        };
        let protect = |plaintext: &[u8]| Ok(encode_base64(plaintext));
        assert!(
            restore_recovery_entry_at(&path, &entry_id, &mut access, unprotect, protect).is_err()
        );

        let records = read_recovery_records(&path).expect("read failed recovery store");
        let persisted: KuduRecoveryEntry =
            serde_json::from_slice(&decode_base64(&records[0].body).expect("decode failed entry"))
                .expect("parse failed recovery entry");
        assert_eq!(persisted.status, "failed");
        assert!(persisted.error.is_some());
        assert!(app_core::kudu_recovery::validate_kudu_recovery_entry(
            &persisted
        ));
        std::fs::remove_dir_all(directory).expect("remove recovery test directory");
    }

    #[test]
    fn malformed_store_metadata_rejects_the_whole_listing() {
        let records = vec![sealed("invalid", "body")];
        assert!(decode_recovery_page(records, 0, |_| Ok(String::new())).is_err());
    }

    #[test]
    fn decodes_base64_with_valid_padding_and_rejects_bad_padding() {
        assert_eq!(decode_base64("eyJ4IjoxfQ==").unwrap(), br#"{"x":1}"#);
        assert_eq!(decode_base64("YWJj").unwrap(), b"abc");
        assert!(decode_base64("YW=J").is_err());
        assert!(decode_base64("YWJ=").is_ok());
    }

    #[test]
    fn caps_record_count_and_individual_payload_size() {
        let too_large = sealed(&id('a'), &"a".repeat(MAX_SEALED_BODY_CHARS + 1));
        assert!(decode_recovery_page(vec![too_large], 0, |_| Ok(String::new())).is_err());
    }

    #[test]
    fn journaled_change_persists_pending_before_apply_and_ready_afterward() {
        use super::run_pending_recovery_change;
        use std::cell::RefCell;

        let cases = [
            (
                KuduRecoveryTarget::RegistryDword {
                    key: "HKCU\\Software\\Example".to_owned(),
                    name: "Enabled".to_owned(),
                },
                json!(1),
                serde_json::Value::Null,
            ),
            (
                KuduRecoveryTarget::TaskEnabled {
                    name: "\\Microsoft\\Windows\\Maps\\MapsUpdateTask".to_owned(),
                },
                json!(true),
                json!(false),
            ),
            (
                KuduRecoveryTarget::ServiceStart {
                    name: "DiagTrack".to_owned(),
                },
                json!({"start": 2, "delayed": null, "running": true}),
                json!({"start": 4, "delayed": 0, "running": true}),
            ),
        ];
        for (index, (target, before, after)) in cases.into_iter().enumerate() {
            let entry_id = id(char::from(b'd' + index as u8));
            let mut entry: KuduRecoveryEntry =
                serde_json::from_str(&valid_entry(&entry_id)).expect("parse pending entry");
            entry.target = target;
            entry.before = before;
            entry.after = after;
            entry.status = "pending".to_owned();
            let events = RefCell::new(Vec::new());
            run_pending_recovery_change(
                &mut entry,
                |entry| {
                    events
                        .borrow_mut()
                        .push(format!("persist:{}", entry.status));
                    Ok(())
                },
                || {
                    events.borrow_mut().push("apply".to_owned());
                    Ok(())
                },
                || Ok("2026-10-24T12:00:00.000Z".to_owned()),
            )
            .expect("journal and apply change");

            assert_eq!(
                events.into_inner(),
                vec!["persist:pending", "apply", "persist:ready"]
            );
            assert_eq!(entry.status, "ready");
            assert!(validate_kudu_recovery_entry(&entry));
        }
    }

    #[test]
    fn failed_pending_persistence_prevents_the_mutation() {
        use super::run_pending_recovery_change;
        use std::cell::Cell;

        let entry_id = id('e');
        let mut entry: KuduRecoveryEntry =
            serde_json::from_str(&valid_entry(&entry_id)).expect("parse pending entry");
        entry.before = json!(1);
        entry.after = serde_json::Value::Null;
        entry.status = "pending".to_owned();
        let applied = Cell::new(false);
        let result = run_pending_recovery_change(
            &mut entry,
            |_| Err("store unavailable".to_owned()),
            || {
                applied.set(true);
                Ok(())
            },
            || Ok("2026-10-24T12:00:00.000Z".to_owned()),
        );

        assert!(result.is_err());
        assert!(!applied.get());
    }

    #[test]
    fn failed_mutation_persists_failed_status() {
        use super::run_pending_recovery_change;
        use std::cell::RefCell;

        let entry_id = id('f');
        let mut entry: KuduRecoveryEntry =
            serde_json::from_str(&valid_entry(&entry_id)).expect("parse pending entry");
        entry.before = json!(1);
        entry.after = serde_json::Value::Null;
        entry.status = "pending".to_owned();
        let persisted = RefCell::new(Vec::new());
        let result = run_pending_recovery_change(
            &mut entry,
            |entry| {
                persisted.borrow_mut().push(entry.status.clone());
                Ok(())
            },
            || Err("injected apply failure".to_owned()),
            || Ok("2026-10-24T12:00:00.000Z".to_owned()),
        );

        assert_eq!(result, Err("injected apply failure".to_owned()));
        assert_eq!(persisted.into_inner(), vec!["pending", "failed"]);
        assert_eq!(entry.status, "failed");
        assert!(entry.error.is_some());
    }

    #[cfg(windows)]
    #[test]
    fn decrypts_current_user_dpapi_payloads() {
        use windows::Win32::Security::Cryptography::{
            CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        };
        use windows::Win32::System::Memory::LocalFree;

        let plaintext = br#"{"compatibility":"dpapi"}"#;
        let input = CRYPT_INTEGER_BLOB {
            cbData: plaintext.len() as u32,
            pbData: plaintext.as_ptr() as *mut u8,
        };
        let mut encrypted = CRYPT_INTEGER_BLOB::default();
        let protected = unsafe {
            CryptProtectData(
                &input,
                windows::core::PCWSTR::null(),
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut encrypted,
            )
        };
        assert!(protected.as_bool());
        let ciphertext = unsafe {
            std::slice::from_raw_parts(encrypted.pbData, encrypted.cbData as usize).to_vec()
        };
        let _ = unsafe {
            LocalFree(windows::Win32::Foundation::HLOCAL(
                encrypted.pbData as isize,
            ))
        };

        assert_eq!(dpapi_unprotect(&ciphertext).unwrap(), plaintext);
    }
}
