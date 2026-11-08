use app_core::kudu_disk_maintenance::{
    compute_status, KuduDiskMaintenanceProvider, TrimDriveInfo, TrimEncryptionStatus,
    TrimMediaType, TrimProgress, TrimProgressPhase, TrimRunResult, TrimStatus, TrimSupport,
};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_HISTORY_BYTES: u64 = 1024 * 1024;
const TRIM_COOLDOWN_MS: i64 = 24 * 60 * 60 * 1000;
const MAX_BATCH_DRIVES: usize = 26;
const TRIM_SOFT_TIMEOUT: Duration = Duration::from_secs(15 * 60);

#[derive(Default)]
pub struct WindowsKuduDiskMaintenance {
    running: Mutex<bool>,
}

impl KuduDiskMaintenanceProvider for WindowsKuduDiskMaintenance {
    fn list_drives(&self) -> Result<Vec<TrimDriveInfo>, String> {
        collect_disk_snapshot().map(|(drives, _)| drives)
    }

    fn run_trim_batch(
        &self,
        drive_ids: &[String],
        progress: &dyn Fn(TrimProgress),
    ) -> Result<Vec<TrimRunResult>, String> {
        if drive_ids.len() > MAX_BATCH_DRIVES {
            return Err("一次最多只能选择 26 个盘符。".to_owned());
        }
        let mut running = self
            .running
            .lock()
            .map_err(|_| "磁盘维护状态锁已损坏。".to_owned())?;
        if *running {
            return Err("另一批 TRIM 操作正在运行。".to_owned());
        }
        *running = true;
        drop(running);
        let _guard = RunningGuard(&self.running);

        let (drives, volume_paths) = collect_disk_snapshot()?;
        let mut history = read_trim_history()?;
        let mut results = Vec::new();
        for id in drive_ids {
            let start = now_ms();
            let drive_id = id.trim().to_ascii_uppercase();
            let result = match find_drive(&drives, &drive_id) {
                None => failed_result(&drive_id, start, "Unknown drive"),
                Some(_) if !is_valid_drive_id(&drive_id) => {
                    failed_result(&drive_id, start, "Invalid drive letter")
                }
                Some(drive) if drive.media_type == TrimMediaType::Hdd => {
                    failed_result(&drive_id, start, "TRIM is not applicable to HDDs.")
                }
                Some(drive) if drive.media_type == TrimMediaType::Unknown => failed_result(
                    &drive_id,
                    start,
                    "Unable to confirm the physical media type; TRIM was not run.",
                ),
                Some(drive) if !drive.is_fixed => failed_result(
                    &drive_id,
                    start,
                    "The volume is not confirmed as a fixed drive; TRIM was not run.",
                ),
                Some(drive) if drive.is_removable => {
                    failed_result(&drive_id, start, "TRIM is not run on removable drives.")
                }
                Some(drive)
                    if drive.trim_support == TrimSupport::Unsupported
                        || drive.trim_support == TrimSupport::Disabled =>
                {
                    failed_result(&drive_id, start, &drive.status_reason)
                }
                Some(_)
                    if history
                        .get(&drive_id)
                        .is_some_and(|last| now_ms() - last < TRIM_COOLDOWN_MS) =>
                {
                    TrimRunResult {
                        drive_id: drive_id.clone(),
                        success: false,
                        needs_admin: false,
                        throttled: true,
                        duration_ms: 0,
                        exit_code: None,
                        summary: "Throttled — this drive was trimmed less than 24 hours ago."
                            .to_owned(),
                        log: String::new(),
                        timestamp: now_ms(),
                    }
                }
                Some(_) if !is_admin() => TrimRunResult {
                    drive_id: drive_id.clone(),
                    success: false,
                    needs_admin: true,
                    throttled: false,
                    duration_ms: 0,
                    exit_code: None,
                    summary: "Administrator privileges are required to run TRIM.".to_owned(),
                    log: String::new(),
                    timestamp: now_ms(),
                },
                Some(drive) => {
                    let Some(letter) = drive.letter else {
                        results.push(failed_result(&drive_id, start, "Missing drive letter"));
                        continue;
                    };
                    let Some(object_path) = volume_paths.get(&letter) else {
                        results.push(failed_result(
                            &drive_id,
                            start,
                            "The volume could not be uniquely identified; ReTrim was not run.",
                        ));
                        continue;
                    };
                    progress(TrimProgress {
                        drive_id: drive_id.clone(),
                        phase: TrimProgressPhase::Starting,
                        percent: -1,
                        message: format!("Starting TRIM on {letter}:..."),
                    });
                    match run_trim(object_path, progress, &drive_id) {
                        Ok(outcome) if outcome.return_code == 0 => {
                            let timestamp = now_ms();
                            history.insert(drive_id.clone(), timestamp);
                            if let Err(error) = write_trim_history(&history) {
                                TrimRunResult {
                                    drive_id: drive_id.clone(),
                                    success: false,
                                    needs_admin: false,
                                    throttled: false,
                                    duration_ms: timestamp.saturating_sub(start) as u64,
                                    exit_code: Some(outcome.return_code as i32),
                                    summary: format!(
                                        "TRIM completed, but its run history could not be saved: {error}"
                                    ),
                                    log: outcome.log,
                                    timestamp,
                                }
                            } else {
                                TrimRunResult {
                                    drive_id: drive_id.clone(),
                                    success: true,
                                    needs_admin: false,
                                    throttled: false,
                                    duration_ms: timestamp.saturating_sub(start) as u64,
                                    exit_code: Some(outcome.return_code as i32),
                                    summary: format!(
                                        "TRIM completed successfully on {letter}: {}",
                                        outcome.summary
                                    ),
                                    log: outcome.log,
                                    timestamp,
                                }
                            }
                        }
                        Ok(outcome) => TrimRunResult {
                            drive_id: drive_id.clone(),
                            success: false,
                            needs_admin: false,
                            throttled: false,
                            duration_ms: now_ms().saturating_sub(start) as u64,
                            exit_code: Some(outcome.return_code as i32),
                            summary: format!("ReTrim failed on {letter}: {}", outcome.summary),
                            log: outcome.log,
                            timestamp: now_ms(),
                        },
                        Err(error) => failed_result(&drive_id, start, &error),
                    }
                }
            };
            let phase = if result.success {
                TrimProgressPhase::Done
            } else {
                TrimProgressPhase::Failed
            };
            progress(TrimProgress {
                drive_id: drive_id.clone(),
                phase,
                percent: if result.success { 100 } else { -1 },
                message: result.summary.clone(),
            });
            results.push(result);
        }
        Ok(results)
    }
}

fn collect_disk_snapshot() -> Result<(Vec<TrimDriveInfo>, HashMap<char, String>), String> {
    let mut inventory = super::kudu_disk_inventory::collect_storage_inventory()?;
    let volume_paths = unique_volume_object_paths(&inventory);
    let bitlocker = super::kudu_disk_bitlocker::collect_protection_statuses().unwrap_or_default();
    let events = super::kudu_disk_history::collect_recent_trim_events().unwrap_or_default();
    merge_read_only_metadata(&mut inventory, &bitlocker, &events);
    let drives = parse_windows_drives(&inventory.to_string())?;
    Ok((drives, volume_paths))
}

fn unique_volume_object_paths(inventory: &Value) -> HashMap<char, String> {
    let mut candidates = HashMap::<char, Vec<Option<String>>>::new();
    for volume in as_values(inventory.get("volumes")) {
        let letter = volume
            .get("Letter")
            .and_then(Value::as_str)
            .filter(|value| value.len() == 1 && value.as_bytes()[0].is_ascii_alphabetic())
            .and_then(|value| value.chars().next())
            .map(|letter| letter.to_ascii_uppercase());
        let Some(letter) = letter else {
            continue;
        };
        let drive_type = scalar_text(volume.get("DriveType")).to_ascii_lowercase();
        let path = if drive_type == "fixed" || drive_type == "3" {
            volume
                .get("ObjectPath")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|path| !path.is_empty())
                .map(str::to_owned)
        } else {
            None
        };
        candidates.entry(letter).or_default().push(path);
    }
    candidates
        .into_iter()
        .filter_map(|(letter, paths)| match paths.as_slice() {
            [Some(path)] => Some((letter, path.clone())),
            _ => None,
        })
        .collect()
}

struct RunningGuard<'a>(&'a Mutex<bool>);

impl Drop for RunningGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut running) = self.0.lock() {
            *running = false;
        }
    }
}

fn parse_windows_drives(text: &str) -> Result<Vec<TrimDriveInfo>, String> {
    let value: Value = serde_json::from_str(text)
        .map_err(|error| format!("解析 Windows 磁盘维护数据失败：{error}"))?;
    let disks = as_values(value.get("disks"));
    let volumes = as_values(value.get("volumes"));
    let mut candidates = HashMap::<i64, Vec<&Value>>::new();
    for disk in disks {
        let number = disk
            .get("Number")
            .and_then(as_i64)
            .or_else(|| disk.get("DeviceId").and_then(as_i64));
        if let Some(number) = number {
            candidates.entry(number).or_default().push(disk);
        }
    }
    let by_number = candidates
        .into_iter()
        .filter_map(|(number, disks)| (disks.len() == 1).then(|| (number, disks[0])))
        .collect::<HashMap<_, _>>();

    let mut event_trim = HashMap::new();
    for event in as_values(value.get("events")) {
        let when = event
            .get("When")
            .and_then(Value::as_str)
            .and_then(parse_iso_timestamp);
        let message = event.get("Msg").and_then(Value::as_str).unwrap_or_default();
        if let (Some(letter), Some(when)) = (find_drive_letter(message), when) {
            event_trim
                .entry(letter)
                .and_modify(|last: &mut i64| *last = (*last).max(when))
                .or_insert(when);
        }
    }
    let history = read_trim_history()?;
    let now = now_ms();
    let mut drives = Vec::new();
    for volume in volumes {
        let Some(letter) = volume
            .get("Letter")
            .and_then(Value::as_str)
            .filter(|letter| letter.len() == 1 && letter.as_bytes()[0].is_ascii_alphabetic())
            .map(|letter| letter.to_ascii_uppercase().chars().next().unwrap_or('C'))
        else {
            continue;
        };
        let drive_type = scalar_text(volume.get("DriveType")).to_lowercase();
        if drive_type == "network" || drive_type == "4" {
            continue;
        }
        let fixed_drive = drive_type == "fixed" || drive_type == "3";
        let disk_number = volume.get("DiskNumber").and_then(as_i64);
        let disk = disk_number.and_then(|number| by_number.get(&number).copied());
        let bus_raw = disk
            .and_then(|disk| disk.get("BusType"))
            .map(|value| scalar_text(Some(value)));
        let bus_type = bus_raw.as_deref().and_then(map_bus_type);
        let media_type = map_media_type(
            disk.and_then(|disk| disk.get("MediaType"))
                .map(|value| scalar_text(Some(value)))
                .as_deref(),
            bus_raw.as_deref(),
        );
        let removable = drive_type == "removable"
            || drive_type == "2"
            || bus_type
                .as_deref()
                .is_some_and(|bus| bus.eq_ignore_ascii_case("USB"));
        let id = letter.to_string();
        let last_trim_at = event_trim
            .get(&letter)
            .copied()
            .or_else(|| history.get(&id).copied());
        let (status, status_reason) = if fixed_drive {
            compute_status(
                TrimSupport::Supported,
                media_type,
                removable,
                last_trim_at,
                None,
                now,
            )
        } else {
            (
                TrimStatus::NotApplicable,
                "ReTrim is available only for volumes confirmed as fixed drives.".to_owned(),
            )
        };
        let bitlocker_status =
            parse_bitlocker_status(volume.get("BitLockerStatus").and_then(Value::as_str));
        let encrypted = bitlocker_status == TrimEncryptionStatus::On;
        let label = volume
            .get("Label")
            .and_then(Value::as_str)
            .filter(|label| !label.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{letter}:"));
        drives.push(TrimDriveInfo {
            id,
            letter: Some(letter),
            label,
            total_size: volume.get("Size").and_then(as_u64).unwrap_or_default(),
            free_space: volume.get("Free").and_then(as_u64).unwrap_or_default(),
            media_type,
            bus_type,
            filesystem: volume
                .get("FS")
                .and_then(Value::as_str)
                .filter(|filesystem| !filesystem.is_empty())
                .map(str::to_owned),
            is_fixed: fixed_drive,
            is_removable: removable,
            is_encrypted: encrypted,
            bitlocker_status,
            trim_support: TrimSupport::Supported,
            status,
            status_reason,
            last_trim_at,
            estimated_discard_bytes: None,
        });
    }
    Ok(drives)
}

fn parse_bitlocker_status(value: Option<&str>) -> TrimEncryptionStatus {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) if value.eq_ignore_ascii_case("on") => TrimEncryptionStatus::On,
        Some(value) if value.eq_ignore_ascii_case("off") => TrimEncryptionStatus::Off,
        _ => TrimEncryptionStatus::Unknown,
    }
}

fn merge_read_only_metadata(
    inventory: &mut Value,
    bitlocker: &HashMap<char, String>,
    events: &[(String, String)],
) {
    if let Some(volumes) = inventory.get_mut("volumes").and_then(Value::as_array_mut) {
        for volume in volumes {
            let letter = volume
                .get("Letter")
                .and_then(Value::as_str)
                .and_then(|text| text.chars().next())
                .filter(|letter| letter.is_ascii_alphabetic())
                .map(|letter| letter.to_ascii_uppercase());
            let status = letter
                .as_ref()
                .and_then(|letter| bitlocker.get(letter))
                .map(|status| Value::String(status.clone()))
                .unwrap_or(Value::Null);
            if let Some(fields) = volume.as_object_mut() {
                fields.insert("BitLockerStatus".to_owned(), status);
            }
        }
    }
    if let Some(fields) = inventory.as_object_mut() {
        fields.insert(
            "events".to_owned(),
            Value::Array(
                events
                    .iter()
                    .map(|(when, message)| json!({ "When": when, "Msg": message }))
                    .collect(),
            ),
        );
    }
}

fn as_values(value: Option<&Value>) -> Vec<&Value> {
    match value {
        Some(Value::Array(values)) => values.iter().collect(),
        Some(Value::Object(_)) => vec![value.expect("object value was present")],
        _ => Vec::new(),
    }
}

fn as_i64(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
}

fn as_u64(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| {
            value
                .as_f64()
                .filter(|number| *number >= 0.0)
                .map(|number| number as u64)
        })
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
}

fn scalar_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

fn map_media_type(media_type: Option<&str>, bus_type: Option<&str>) -> TrimMediaType {
    let media = media_type.unwrap_or_default().to_ascii_lowercase();
    let bus = bus_type.unwrap_or_default().to_ascii_lowercase();
    if media == "scm" || media == "5" {
        TrimMediaType::Unknown
    } else if bus == "nvme" || bus == "17" {
        if media == "ssd" || media == "4" {
            TrimMediaType::Nvme
        } else {
            TrimMediaType::Unknown
        }
    } else if media == "ssd" || media == "4" {
        TrimMediaType::Ssd
    } else if media == "hdd" || media == "3" {
        TrimMediaType::Hdd
    } else {
        TrimMediaType::Unknown
    }
}

fn map_bus_type(bus: &str) -> Option<String> {
    let bus = bus.to_ascii_lowercase();
    let mapped = match bus.as_str() {
        "1" => "SCSI",
        "2" => "ATAPI",
        "3" => "ATA",
        "4" => "1394",
        "5" => "SSA",
        "6" => "Fibre",
        "7" => "USB",
        "8" => "RAID",
        "9" => "iSCSI",
        "10" => "SAS",
        "11" => "SATA",
        "12" => "SD",
        "13" => "MMC",
        "15" => "FileBackedVirtual",
        "16" => "StorageSpaces",
        "17" => "NVMe",
        "18" => "MicroSSD",
        _ if !bus.is_empty() => return Some(bus.to_ascii_uppercase()),
        _ => return None,
    };
    Some(mapped.to_owned())
}

fn find_drive_letter(message: &str) -> Option<char> {
    let lowercase = message.to_ascii_lowercase();
    for prefix in ["Volume ", "Drive "] {
        for (offset, _) in lowercase.match_indices(&prefix.to_ascii_lowercase()) {
            let tail = &message[offset + prefix.len()..];
            let mut chars = tail.chars();
            if let (Some(letter), Some(':')) = (chars.next(), chars.next()) {
                if letter.is_ascii_alphabetic() {
                    return Some(letter.to_ascii_uppercase());
                }
            }
        }
    }
    None
}

fn parse_iso_timestamp(value: &str) -> Option<i64> {
    let (date, time) = value.split_once('T')?;
    let (year, rest) = date.split_once('-')?;
    let (month, day) = rest.split_once('-')?;
    let year: i64 = year.parse().ok()?;
    let month: i64 = month.parse().ok()?;
    let day: i64 = day.parse().ok()?;
    let (clock, zone) = time
        .trim_end_matches('Z')
        .split_once('.')
        .map_or((time.trim_end_matches('Z'), ""), |(clock, fraction)| {
            (clock, fraction)
        });
    let (hour, remainder) = clock.split_once(':')?;
    let (minute, second) = remainder.split_once(':')?;
    let hour: i64 = hour.parse().ok()?;
    let minute: i64 = minute.parse().ok()?;
    let second: i64 = second.parse().ok()?;
    let millis = zone
        .trim_end_matches('Z')
        .chars()
        .take(3)
        .collect::<String>()
        .parse::<i64>()
        .unwrap_or_default();
    let days = days_from_civil(year, month, day)?;
    Some((((days * 24 + hour) * 60 + minute) * 60 + second) * 1000 + millis)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> Option<i64> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let year = year - i64::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let adjusted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * adjusted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    Some(era * 146097 + day_of_era - 719468)
}

fn run_trim(
    object_path: &str,
    progress: &dyn Fn(TrimProgress),
    drive_id: &str,
) -> Result<super::kudu_disk_trim::ReTrimOutcome, String> {
    super::kudu_disk_trim::run_retrim(object_path, TRIM_SOFT_TIMEOUT, progress, drive_id)
}

fn is_admin() -> bool {
    unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() }
}

fn find_drive<'a>(drives: &'a [TrimDriveInfo], id: &str) -> Option<&'a TrimDriveInfo> {
    drives
        .iter()
        .find(|drive| drive.id.eq_ignore_ascii_case(id))
}

fn is_valid_drive_id(id: &str) -> bool {
    id.len() == 1 && id.as_bytes()[0].is_ascii_alphabetic()
}

fn failed_result(drive_id: &str, start: i64, summary: &str) -> TrimRunResult {
    TrimRunResult {
        drive_id: drive_id.to_owned(),
        success: false,
        needs_admin: false,
        throttled: false,
        duration_ms: now_ms().saturating_sub(start) as u64,
        exit_code: None,
        summary: summary.to_owned(),
        log: String::new(),
        timestamp: now_ms(),
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(i64::MAX as u128) as i64
}

fn find_trim_history_path() -> Result<PathBuf, String> {
    let app_data = std::env::var_os("APPDATA")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .filter(|path| !path.is_empty())
                .map(PathBuf::from)
                .map(|profile| profile.join("AppData").join("Roaming"))
        })
        .ok_or_else(|| "无法定位 Kudu 用户数据目录。".to_owned())?;
    for product in ["Kudu", "Kudu-Dev"] {
        let directory = app_data.join(product);
        let path = directory.join("trim-history.json");
        if path.exists() {
            return Ok(path);
        }
    }
    Ok(app_data.join("Kudu").join("trim-history.json"))
}

fn read_trim_history() -> Result<HashMap<String, i64>, String> {
    let path = find_trim_history_path()?;
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(HashMap::new()),
        Err(error) => return Err(format!("读取 TRIM 历史状态失败：{error}")),
    };
    if !metadata.is_file() || super::downloads_review::is_reparse_point(&metadata) {
        return Err("TRIM 历史文件不是普通文件。".to_owned());
    }
    if metadata.len() > MAX_HISTORY_BYTES {
        return Err("TRIM 历史文件超过 1 MiB。".to_owned());
    }
    let bytes = fs::read(path).map_err(|error| format!("读取 TRIM 历史失败：{error}"))?;
    let value: Value = match serde_json::from_slice::<Value>(&bytes) {
        Ok(value) if value.is_object() => value,
        _ => return Ok(HashMap::new()),
    };
    Ok(value
        .as_object()
        .into_iter()
        .flat_map(Map::iter)
        .filter_map(|(id, timestamp)| {
            (is_valid_drive_id(id) && timestamp.is_number())
                .then(|| {
                    timestamp
                        .as_i64()
                        .map(|time| (id.to_ascii_uppercase(), time))
                })
                .flatten()
        })
        .collect())
}

fn write_trim_history(history: &HashMap<String, i64>) -> Result<(), String> {
    let path = find_trim_history_path()?;
    let parent = path
        .parent()
        .ok_or_else(|| "TRIM 历史目录无效。".to_owned())?;
    if let Ok(metadata) = fs::symlink_metadata(parent) {
        if !metadata.is_dir() || super::downloads_review::is_reparse_point(&metadata) {
            return Err("TRIM 历史目录不是普通目录。".to_owned());
        }
    }
    fs::create_dir_all(parent).map_err(|error| format!("创建 TRIM 历史目录失败：{error}"))?;
    if let Ok(metadata) = fs::symlink_metadata(&path) {
        if !metadata.is_file() || super::downloads_review::is_reparse_point(&metadata) {
            return Err("TRIM 历史文件不是普通文件。".to_owned());
        }
    }
    let bytes = serde_json::to_vec_pretty(history)
        .map_err(|error| format!("序列化 TRIM 历史失败：{error}"))?;
    if bytes.len() as u64 > MAX_HISTORY_BYTES {
        return Err("TRIM 历史文件超过 1 MiB。".to_owned());
    }
    fs::write(path, bytes).map_err(|error| format!("保存 TRIM 历史失败：{error}"))
}

#[cfg(test)]
mod tests {
    use super::{
        find_drive_letter, map_bus_type, map_media_type, parse_bitlocker_status,
        parse_iso_timestamp, parse_windows_drives,
    };
    use app_core::kudu_disk_maintenance::{TrimEncryptionStatus, TrimMediaType, TrimStatus};

    #[test]
    fn maps_windows_storage_bus_and_media_values() {
        assert_eq!(map_media_type(Some("4"), Some("17")), TrimMediaType::Nvme);
        assert_eq!(map_media_type(Some("4"), Some("11")), TrimMediaType::Ssd);
        assert_eq!(map_media_type(Some("3"), Some("11")), TrimMediaType::Hdd);
        assert_eq!(map_bus_type("7").as_deref(), Some("USB"));
        assert_eq!(map_bus_type("17").as_deref(), Some("NVMe"));
    }

    #[test]
    fn finds_last_trim_drive_and_converts_iso_time_to_epoch() {
        assert_eq!(
            find_drive_letter("Retrim completed for Volume C: "),
            Some('C')
        );
        assert_eq!(find_drive_letter("No drive information"), None);
        assert_eq!(parse_iso_timestamp("1970-01-01T00:00:01.250Z"), Some(1250));
    }

    #[test]
    fn parses_windows_drive_metadata_and_skips_network_volumes() {
        let json = r#"{
          "disks":[{"Number":0,"MediaType":4,"BusType":17}],
          "volumes":[
            {"Letter":"C","Label":"System","FS":"NTFS","Size":1000,"Free":400,"DiskNumber":0,"DriveType":"Fixed","BitLockerStatus":"On"},
            {"Letter":"Z","DriveType":"Network"}
          ],
          "events":{"When":"2020-10-20T00:00:00.000Z","Msg":"Retrim Volume C:"}
        }"#;
        let drives = parse_windows_drives(json).unwrap();
        assert_eq!(drives.len(), 1);
        assert_eq!(drives[0].media_type, TrimMediaType::Nvme);
        assert!(drives[0].is_encrypted);
        assert_eq!(drives[0].bitlocker_status, TrimEncryptionStatus::On);
        assert_eq!(drives[0].status, TrimStatus::Recommended);
        assert_eq!(drives[0].last_trim_at, Some(1_603_152_000_000));
        assert_eq!(drives[0].total_size, 1000);
    }

    #[test]
    fn parses_bitlocker_status_as_a_fail_closed_tristate() {
        assert_eq!(parse_bitlocker_status(Some("On")), TrimEncryptionStatus::On);
        assert_eq!(
            parse_bitlocker_status(Some("off")),
            TrimEncryptionStatus::Off
        );
        assert_eq!(
            parse_bitlocker_status(Some("2")),
            TrimEncryptionStatus::Unknown
        );
        assert_eq!(
            parse_bitlocker_status(Some("")),
            TrimEncryptionStatus::Unknown
        );
        assert_eq!(parse_bitlocker_status(None), TrimEncryptionStatus::Unknown);
    }
}
