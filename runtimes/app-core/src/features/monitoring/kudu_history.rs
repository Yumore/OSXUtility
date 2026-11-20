use serde::{Deserialize, Serialize};
use std::path::Path;

pub const DELETION_DEFAULT_PAGE: usize = 200;
pub const DELETION_MAX_PAGE: usize = 1000;
pub const SCAN_HISTORY_MAX_ENTRIES: usize = 200;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HistoryEntryType {
    Cleaner,
    Registry,
    Debloater,
    Network,
    Drivers,
    Malware,
    Privacy,
    Startup,
    Services,
    SoftwareUpdate,
    CveScan,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryCategory {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(rename = "type")]
    pub category_type: Option<String>,
    pub items_found: u64,
    pub items_cleaned: u64,
    pub space_saved: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanHistoryEntry {
    pub id: String,
    #[serde(rename = "type")]
    pub entry_type: HistoryEntryType,
    pub timestamp: String,
    pub duration: u64,
    pub total_items_found: u64,
    pub total_items_cleaned: u64,
    pub total_items_skipped: u64,
    pub total_space_saved: u64,
    pub categories: Vec<HistoryCategory>,
    pub error_count: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cleaned_from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cleaned_to: Option<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HistoryDaySummary {
    pub date: String,
    pub items_cleaned: u64,
    pub space_saved: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HistoryWeekSummary {
    pub week_start: String,
    pub runs: usize,
    pub items_cleaned: u64,
    pub space_saved: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HistoryCategorySummary {
    pub name: String,
    pub items_cleaned: u64,
    pub space_saved: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HistoryTypeSummary {
    pub entry_type: HistoryEntryType,
    pub runs: usize,
    pub items_cleaned: u64,
    pub space_saved: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HistoryOverview {
    pub total_runs: usize,
    pub items_cleaned: u64,
    pub space_saved: u64,
    pub error_count: u64,
    pub days: Vec<HistoryDaySummary>,
    pub weeks: Vec<HistoryWeekSummary>,
    pub types: Vec<HistoryTypeSummary>,
    pub categories: Vec<HistoryCategorySummary>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CleanupOutcome {
    Deleted,
    Skipped,
    Failed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupReceiptItem {
    pub id: String,
    pub category: String,
    #[serde(default)]
    pub path: Option<String>,
    pub outcome: CleanupOutcome,
    pub reason: String,
    pub attempted: bool,
    pub selected_bytes: Option<u64>,
    pub removed_bytes: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupReceiptReason {
    pub reason: String,
    pub count: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupReceiptCategory {
    pub name: String,
    pub selected: u64,
    pub removed_bytes: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupReceiptVolumeChange {
    pub volume: String,
    pub free_before: u64,
    pub free_after: u64,
    pub delta: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupReceipt {
    pub version: u32,
    pub id: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    pub started_at: String,
    pub completed_at: String,
    pub origin: DeletionOrigin,
    pub selected: u64,
    pub found: Option<u64>,
    pub unselected: Option<u64>,
    pub attempted: u64,
    pub deleted: u64,
    pub skipped: u64,
    pub failed: u64,
    pub selected_bytes: u64,
    pub unknown_size_items: u64,
    pub removed_bytes: u64,
    pub path_logging: bool,
    #[serde(default)]
    pub volume_changes: Vec<CleanupReceiptVolumeChange>,
    #[serde(default)]
    pub reasons: Vec<CleanupReceiptReason>,
    #[serde(default)]
    pub categories: Vec<CleanupReceiptCategory>,
    #[serde(default)]
    pub details: Vec<CleanupReceiptItem>,
    #[serde(default)]
    pub details_truncated: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupReceiptDetailsPage {
    pub items: Vec<CleanupReceiptItem>,
    pub total: usize,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudActionEntry {
    pub id: String,
    pub command_type: String,
    pub request_id: String,
    pub timestamp: String,
    pub duration: u64,
    pub success: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeletionOrigin {
    #[default]
    Local,
    Cloud,
    Cli,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletedFileRecord {
    pub ts: String,
    pub path: String,
    pub size: u64,
    pub category: String,
    #[serde(default)]
    pub origin: DeletionOrigin,
    #[serde(default)]
    pub truncated: Option<u64>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletionLogQuery {
    pub from: Option<String>,
    pub to: Option<String>,
    pub origin: Option<DeletionOrigin>,
    pub offset: Option<usize>,
    pub limit: Option<usize>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletionLogPage {
    pub records: Vec<DeletedFileRecord>,
    pub total: usize,
    pub log_path: String,
    pub enabled: bool,
}

/// The narrow scan-history contract used by scan runners that do not need the
/// broader cleanup, cloud-history, and deletion-log capabilities.
pub trait KuduScanHistoryStore: Send + Sync {
    fn load(&self) -> Result<Vec<ScanHistoryEntry>, String>;
    fn record(&self, entry: ScanHistoryEntry) -> Result<(), String>;
}

pub trait KuduHistoryProvider: Send + Sync {
    fn load(&self) -> Result<Vec<ScanHistoryEntry>, String>;
    fn record(&self, _entry: ScanHistoryEntry) -> Result<(), String> {
        Err("Kudu 历史记录写入尚未由当前平台提供。".to_owned())
    }
    fn clear(&self, confirmed: bool) -> Result<(), String>;
    fn clear_scan_history(&self, confirmed: bool) -> Result<(), String>;
    fn load_cloud(&self) -> Result<Vec<CloudActionEntry>, String>;
    fn clear_cloud(&self, confirmed: bool) -> Result<(), String>;
    fn load_cleanup_receipts(&self) -> Result<Vec<CleanupReceipt>, String>;
    fn load_cleanup_receipt_details(
        &self,
        id: &str,
        page: usize,
    ) -> Result<CleanupReceiptDetailsPage, String>;
    fn clear_cleanup_receipts(&self, confirmed: bool) -> Result<(), String>;
    fn record_cleanup_receipt(&self, _receipt: CleanupReceipt) -> Result<CleanupReceipt, String> {
        Err("Kudu 清理收据写入尚未由当前平台提供。".to_owned())
    }
    fn export_cleanup_receipt(&self, id: &str, destination: &Path) -> Result<(), String>;
    fn query_deletions(&self, query: &DeletionLogQuery) -> Result<DeletionLogPage, String>;
    fn export_deletions(
        &self,
        query: &DeletionLogQuery,
        destination: &Path,
    ) -> Result<usize, String>;
    fn record_deletions(&self, records: &[DeletedFileRecord]) -> Result<(), String> {
        if records.is_empty() {
            Ok(())
        } else {
            Err("Kudu 删除明细写入尚未由当前平台提供。".to_owned())
        }
    }
    fn reveal_deletion_log(&self) -> Result<String, String>;
}

/// Narrow persistent contract for cleanup receipts. Platforms that implement
/// the full history provider inherit this adapter; platform-specific stores
/// can implement receipt persistence without claiming cloud/deletion-log APIs.
pub trait KuduCleanupReceiptStore: Send + Sync {
    fn load_cleanup_receipts(&self) -> Result<Vec<CleanupReceipt>, String>;
    fn load_cleanup_receipt_details(
        &self,
        id: &str,
        page: usize,
    ) -> Result<CleanupReceiptDetailsPage, String>;
    fn clear_cleanup_receipts(&self, confirmed: bool) -> Result<(), String>;
    fn record_cleanup_receipt(&self, receipt: CleanupReceipt) -> Result<CleanupReceipt, String>;
    fn export_cleanup_receipt(&self, id: &str, destination: &Path) -> Result<(), String>;
}

impl<T: KuduHistoryProvider + ?Sized> KuduCleanupReceiptStore for T {
    fn load_cleanup_receipts(&self) -> Result<Vec<CleanupReceipt>, String> {
        KuduHistoryProvider::load_cleanup_receipts(self)
    }

    fn load_cleanup_receipt_details(
        &self,
        id: &str,
        page: usize,
    ) -> Result<CleanupReceiptDetailsPage, String> {
        KuduHistoryProvider::load_cleanup_receipt_details(self, id, page)
    }

    fn clear_cleanup_receipts(&self, confirmed: bool) -> Result<(), String> {
        KuduHistoryProvider::clear_cleanup_receipts(self, confirmed)
    }

    fn record_cleanup_receipt(&self, receipt: CleanupReceipt) -> Result<CleanupReceipt, String> {
        KuduHistoryProvider::record_cleanup_receipt(self, receipt)
    }

    fn export_cleanup_receipt(&self, id: &str, destination: &Path) -> Result<(), String> {
        KuduHistoryProvider::export_cleanup_receipt(self, id, destination)
    }
}

/// Existing full-featured Kudu providers also satisfy the scan-only contract.
/// This keeps platform implementations such as WindowsKuduHistory reusable by
/// scan-only callers without making those callers depend on unrelated APIs.
impl<T: KuduHistoryProvider + ?Sized> KuduScanHistoryStore for T {
    fn load(&self) -> Result<Vec<ScanHistoryEntry>, String> {
        KuduHistoryProvider::load(self)
    }

    fn record(&self, entry: ScanHistoryEntry) -> Result<(), String> {
        KuduHistoryProvider::record(self, entry)
    }
}

pub fn clear_authorized(confirmed: bool) -> bool {
    confirmed
}

pub fn validate_cloud_entry(entry: &CloudActionEntry) -> Result<(), String> {
    if entry.id.is_empty()
        || entry.id.len() > 100
        || entry.command_type.is_empty()
        || entry.command_type.len() > 100
        || entry.request_id.is_empty()
        || entry.request_id.len() > 200
        || entry.timestamp.is_empty()
        || entry.timestamp.len() > 50
        || entry
            .error
            .as_ref()
            .is_some_and(|value| value.len() > 16 * 1024)
        || entry
            .summary
            .as_ref()
            .is_some_and(|value| value.len() > 4 * 1024)
    {
        return Err("Kudu 云操作历史记录字段无效或超出安全限制。".to_owned());
    }
    Ok(())
}

pub fn validate_cleanup_receipt(
    receipt: &CleanupReceipt,
    include_details: bool,
) -> Result<(), String> {
    if receipt.version != 1
        || !valid_receipt_id(&receipt.id)
        || receipt
            .parent_id
            .as_deref()
            .is_some_and(|id| !valid_receipt_id(id))
        || receipt.started_at.len() > 50
        || receipt.completed_at.len() > 50
        || receipt.reasons.len() > 256
        || receipt.categories.len() > 256
        || receipt.volume_changes.len() > 64
        || (include_details && receipt.details.len() > 5000)
        || receipt.reasons.iter().any(|entry| entry.reason.len() > 200)
        || receipt
            .categories
            .iter()
            .any(|entry| entry.name.len() > 200)
        || receipt.details.iter().any(|entry| {
            entry.id.len() > 200
                || entry.category.len() > 200
                || entry.reason.len() > 200
                || entry
                    .path
                    .as_ref()
                    .is_some_and(|path| path.len() > 32 * 1024)
        })
    {
        return Err("Kudu 清理收据字段无效或超出安全限制。".to_owned());
    }
    Ok(())
}

pub fn valid_receipt_id(id: &str) -> bool {
    id.len() == 36
        && id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte) || byte == b'-')
}

pub fn normalized_deletion_query(
    query: &DeletionLogQuery,
) -> Result<(i64, i64, usize, usize), String> {
    if query.from.as_ref().is_some_and(|value| value.len() > 50)
        || query.to.as_ref().is_some_and(|value| value.len() > 50)
    {
        return Err("删除明细查询时间范围无效。".to_owned());
    }
    let from = query
        .from
        .as_deref()
        .map(parse_iso_millis)
        .transpose()?
        .unwrap_or(i64::MIN);
    let to = query
        .to
        .as_deref()
        .map(parse_iso_millis)
        .transpose()?
        .unwrap_or(i64::MAX);
    if from > to {
        return Err("删除明细查询起始时间晚于结束时间。".to_owned());
    }
    let offset = query.offset.unwrap_or_default();
    let limit = query
        .limit
        .unwrap_or(DELETION_DEFAULT_PAGE)
        .clamp(1, DELETION_MAX_PAGE);
    Ok((from, to, offset, limit))
}

pub fn filter_deletions(
    records: &[DeletedFileRecord],
    query: &DeletionLogQuery,
) -> Result<(Vec<DeletedFileRecord>, usize), String> {
    let (from, to, offset, limit) = normalized_deletion_query(query)?;
    let matched = filter_deletions_all(records, query, from, to)?;
    let total = matched.len();
    Ok((
        matched.into_iter().skip(offset).take(limit).collect(),
        total,
    ))
}

pub fn filter_deletions_all(
    records: &[DeletedFileRecord],
    query: &DeletionLogQuery,
    from: i64,
    to: i64,
) -> Result<Vec<DeletedFileRecord>, String> {
    let mut matched = records
        .iter()
        .filter(|record| query.origin.map_or(true, |origin| record.origin == origin))
        .filter(|record| {
            parse_iso_millis(&record.ts).is_ok_and(|timestamp| timestamp >= from && timestamp <= to)
        })
        .cloned()
        .collect::<Vec<_>>();
    matched.reverse();
    Ok(matched)
}

pub fn deletion_csv_record(record: &DeletedFileRecord) -> String {
    fn quote(value: &str) -> String {
        format!("\"{}\"", value.replace('"', "\"\""))
    }
    format!(
        "{},{},{},{}\r\n",
        quote(&record.ts),
        quote(&record.category),
        record.size,
        quote(&record.path)
    )
}

pub fn parse_iso_millis(value: &str) -> Result<i64, String> {
    if !value.is_ascii() {
        return Err("时间戳必须使用 ASCII ISO 格式。".to_owned());
    }
    let (date, time) = value
        .split_once('T')
        .ok_or_else(|| "时间戳不是有效 ISO 格式。".to_owned())?;
    let (year, rest) = date
        .split_once('-')
        .ok_or_else(|| "时间戳不是有效 ISO 格式。".to_owned())?;
    let (month, day) = rest
        .split_once('-')
        .ok_or_else(|| "时间戳不是有效 ISO 格式。".to_owned())?;
    let year = year.parse::<i64>().map_err(|_| "时间戳年份无效。")?;
    if !(1..=9999).contains(&year) {
        return Err("时间戳年份超出范围。".to_owned());
    }
    let month = month.parse::<i64>().map_err(|_| "时间戳月份无效。")?;
    let day = day.parse::<i64>().map_err(|_| "时间戳日期无效。")?;
    let (clock, zone) = split_timezone(time)?;
    let (clock, fraction) = clock.split_once('.').unwrap_or((clock, ""));
    let mut parts = clock.split(':');
    let hour = parse_component(parts.next(), "小时")?;
    let minute = parse_component(parts.next(), "分钟")?;
    let second = parse_component(parts.next(), "秒")?;
    if parts.next().is_some()
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&minute)
        || !(0..=59).contains(&second)
    {
        return Err("时间戳时间部分无效。".to_owned());
    }
    if !fraction.is_empty() && !fraction.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("时间戳毫秒部分无效。".to_owned());
    }
    let fraction = fraction.chars().take(3).collect::<String>();
    let millis = if fraction.is_empty() {
        0
    } else {
        let parsed = fraction
            .parse::<i64>()
            .map_err(|_| "时间戳毫秒部分无效。")?;
        parsed * 10_i64.pow(3 - fraction.len() as u32)
    };
    let offset = parse_timezone_offset(zone)?;
    let days = days_from_civil(year, month, day).ok_or_else(|| "时间戳日期无效。".to_owned())?;
    Ok((((days * 24 + hour) * 60 + minute) * 60 + second) * 1000 + millis - offset)
}

fn parse_component(value: Option<&str>, label: &str) -> Result<i64, String> {
    value
        .ok_or_else(|| format!("时间戳{label}缺失。"))?
        .parse::<i64>()
        .map_err(|_| format!("时间戳{label}无效。"))
}

fn split_timezone(value: &str) -> Result<(&str, &str), String> {
    if let Some(clock) = value.strip_suffix('Z') {
        return Ok((clock, "Z"));
    }
    for (index, byte) in value.bytes().enumerate().skip(8) {
        if byte == b'+' || byte == b'-' {
            return Ok((&value[..index], &value[index..]));
        }
    }
    Err("时间戳缺少时区。".to_owned())
}

fn parse_timezone_offset(value: &str) -> Result<i64, String> {
    if value == "Z" {
        return Ok(0);
    }
    let (sign, rest) = match value.as_bytes().first() {
        Some(b'+') => (1_i64, &value[1..]),
        Some(b'-') => (-1_i64, &value[1..]),
        _ => return Err("时间戳时区无效。".to_owned()),
    };
    let (hour, minute) = rest
        .split_once(':')
        .ok_or_else(|| "时间戳时区无效。".to_owned())?;
    let hour = hour.parse::<i64>().map_err(|_| "时间戳时区无效。")?;
    let minute = minute.parse::<i64>().map_err(|_| "时间戳时区无效。")?;
    if hour > 23 || minute > 59 {
        return Err("时间戳时区超出范围。".to_owned());
    }
    Ok(sign * (hour * 60 + minute) * 60 * 1000)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> Option<i64> {
    if !(1..=12).contains(&month) {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let month_days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if !(1..=month_days).contains(&day) {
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

pub fn validate_entry(entry: &ScanHistoryEntry) -> Result<(), String> {
    if entry.id.len() > 100 || entry.timestamp.len() > 50 {
        return Err("扫描记录 ID 或时间戳超出兼容范围。".to_owned());
    }
    if entry.categories.len() > 50 {
        return Err("扫描记录的分类数量超过 50 项。".to_owned());
    }
    if entry
        .schedule_name
        .as_ref()
        .is_some_and(|name| name.len() > 200)
        || entry
            .cleaned_from
            .as_ref()
            .is_some_and(|value| value.len() > 50)
        || entry
            .cleaned_to
            .as_ref()
            .is_some_and(|value| value.len() > 50)
    {
        return Err("扫描记录的可选字段超出兼容范围。".to_owned());
    }
    if entry.categories.iter().any(|category| {
        category.name.len() > 200
            || category
                .category_type
                .as_ref()
                .is_some_and(|category_type| category_type.len() > 80)
    }) {
        return Err("扫描记录中包含过长的分类信息。".to_owned());
    }
    Ok(())
}

pub fn summarize_history(entries: &[ScanHistoryEntry]) -> HistoryOverview {
    let mut overview = HistoryOverview {
        total_runs: entries.len(),
        ..HistoryOverview::default()
    };
    let mut days = std::collections::BTreeMap::<String, HistoryDaySummary>::new();
    let mut weeks = std::collections::BTreeMap::<String, HistoryWeekSummary>::new();
    let mut types = std::collections::BTreeMap::<HistoryEntryType, HistoryTypeSummary>::new();
    let mut categories = std::collections::BTreeMap::<String, HistoryCategorySummary>::new();
    for entry in entries {
        overview.items_cleaned = overview
            .items_cleaned
            .saturating_add(entry.total_items_cleaned);
        overview.space_saved = overview.space_saved.saturating_add(entry.total_space_saved);
        overview.error_count = overview.error_count.saturating_add(entry.error_count);
        let type_summary = types
            .entry(entry.entry_type)
            .or_insert_with(|| HistoryTypeSummary {
                entry_type: entry.entry_type,
                runs: 0,
                items_cleaned: 0,
                space_saved: 0,
            });
        type_summary.runs = type_summary.runs.saturating_add(1);
        type_summary.items_cleaned = type_summary
            .items_cleaned
            .saturating_add(entry.total_items_cleaned);
        type_summary.space_saved = type_summary
            .space_saved
            .saturating_add(entry.total_space_saved);
        if entry.timestamp.len() >= 10 {
            if let Ok(timestamp) = parse_iso_millis(&entry.timestamp) {
                if let Some(date) = entry.timestamp.get(..10).map(str::to_owned) {
                    let day = days
                        .entry(date.clone())
                        .or_insert_with(|| HistoryDaySummary {
                            date,
                            ..HistoryDaySummary::default()
                        });
                    day.items_cleaned = day.items_cleaned.saturating_add(entry.total_items_cleaned);
                    day.space_saved = day.space_saved.saturating_add(entry.total_space_saved);
                }
                let week_start = sunday_week_start(timestamp);
                let week = weeks
                    .entry(week_start.clone())
                    .or_insert_with(|| HistoryWeekSummary {
                        week_start,
                        ..HistoryWeekSummary::default()
                    });
                week.runs = week.runs.saturating_add(1);
                week.items_cleaned = week.items_cleaned.saturating_add(entry.total_items_cleaned);
                week.space_saved = week.space_saved.saturating_add(entry.total_space_saved);
            }
        }
        for category in &entry.categories {
            let summary =
                categories
                    .entry(category.name.clone())
                    .or_insert_with(|| HistoryCategorySummary {
                        name: category.name.clone(),
                        ..HistoryCategorySummary::default()
                    });
            summary.items_cleaned = summary.items_cleaned.saturating_add(category.items_cleaned);
            summary.space_saved = summary.space_saved.saturating_add(category.space_saved);
        }
    }
    overview.days = days.into_values().rev().take(14).collect();
    overview.days.reverse();
    overview.weeks = weeks.into_values().rev().take(12).collect();
    overview.weeks.reverse();
    overview.types = types.into_values().collect();
    overview.types.sort_by(|left, right| {
        right
            .space_saved
            .cmp(&left.space_saved)
            .then_with(|| right.runs.cmp(&left.runs))
            .then_with(|| left.entry_type.cmp(&right.entry_type))
    });
    overview.categories = categories.into_values().collect();
    overview.categories.sort_by(|left, right| {
        right
            .space_saved
            .cmp(&left.space_saved)
            .then_with(|| right.items_cleaned.cmp(&left.items_cleaned))
            .then_with(|| left.name.cmp(&right.name))
    });
    overview.categories.truncate(8);
    overview
}

fn sunday_week_start(timestamp_millis: i64) -> String {
    let day = timestamp_millis.div_euclid(86_400_000);
    let sunday_day = day - (day + 4).rem_euclid(7);
    let z = sunday_day + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day_of_month = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day_of_month:02}")
}

#[cfg(test)]
mod tests {
    use super::{
        deletion_csv_record, filter_deletions, validate_entry, CleanupOutcome, CleanupReceipt,
        CleanupReceiptItem, CloudActionEntry, DeletedFileRecord, DeletionLogQuery, DeletionOrigin,
        HistoryCategory, HistoryEntryType, ScanHistoryEntry,
    };

    fn entry() -> ScanHistoryEntry {
        ScanHistoryEntry {
            id: "run-1".to_owned(),
            entry_type: HistoryEntryType::Cleaner,
            timestamp: "2026-10-23T00:00:00.000Z".to_owned(),
            duration: 1000,
            total_items_found: 4,
            total_items_cleaned: 2,
            total_items_skipped: 1,
            total_space_saved: 4096,
            categories: vec![HistoryCategory {
                name: "Temporary files".to_owned(),
                category_type: Some("temp".to_owned()),
                items_found: 4,
                items_cleaned: 2,
                space_saved: 4096,
            }],
            error_count: 0,
            scheduled: Some(false),
            schedule_name: None,
            cleaned_from: Some("2026-10-23T00:00:00.000Z".to_owned()),
            cleaned_to: Some("2026-10-23T00:00:01.000Z".to_owned()),
        }
    }

    #[test]
    fn reads_and_writes_the_legacy_kebab_case_type_tag() {
        let value = serde_json::to_value(entry()).unwrap();
        assert_eq!(value["type"], "cleaner");
        assert_eq!(value["categories"][0]["type"], "temp");
        assert_eq!(
            serde_json::from_value::<ScanHistoryEntry>(value).unwrap(),
            entry()
        );
    }

    #[test]
    fn entry_validation_enforces_legacy_collection_and_field_limits() {
        assert!(validate_entry(&entry()).is_ok());
        let mut malformed = entry();
        malformed.id = "x".repeat(101);
        assert!(validate_entry(&malformed).is_err());
        let mut malformed = entry();
        malformed.categories = vec![HistoryCategory::default(); 51];
        assert!(validate_entry(&malformed).is_err());
    }

    #[test]
    fn history_overview_limits_days_and_ranks_cleaning_categories() {
        let entries = (1..=15)
            .map(|day| {
                let mut entry = entry();
                entry.timestamp = format!("2026-10-{day:02}T00:00:00.000Z");
                entry
            })
            .collect::<Vec<_>>();
        let overview = super::summarize_history(&entries);
        assert_eq!(overview.total_runs, 15);
        assert_eq!(overview.items_cleaned, 30);
        assert_eq!(overview.space_saved, 61_440);
        assert_eq!(overview.days.len(), 14);
        assert_eq!(overview.days[0].date, "2026-10-02");
        assert_eq!(overview.days[13].date, "2026-10-15");
        assert_eq!(overview.types[0].entry_type, HistoryEntryType::Cleaner);
        assert_eq!(overview.types[0].runs, 15);
        assert_eq!(overview.categories[0].name, "Temporary files");
        assert_eq!(overview.categories[0].space_saved, 61_440);
    }

    #[test]
    fn history_overview_groups_weekly_activity_by_utc_sunday() {
        let entries = [
            ("2026-10-04T00:00:00.000Z", 2, 100),
            ("2026-10-10T23:59:00.000Z", 3, 200),
            ("2026-10-11T00:00:00.000Z", 5, 300),
        ]
        .into_iter()
        .map(|(timestamp, items, bytes)| {
            let mut entry = entry();
            entry.timestamp = timestamp.to_owned();
            entry.total_items_cleaned = items;
            entry.total_space_saved = bytes;
            entry
        })
        .collect::<Vec<_>>();
        let overview = super::summarize_history(&entries);
        assert_eq!(overview.weeks.len(), 2);
        assert_eq!(overview.weeks[0].week_start, "2026-10-04");
        assert_eq!(overview.weeks[0].runs, 2);
        assert_eq!(overview.weeks[0].items_cleaned, 5);
        assert_eq!(overview.weeks[0].space_saved, 300);
        assert_eq!(overview.weeks[1].week_start, "2026-10-11");
        assert_eq!(overview.weeks[1].items_cleaned, 5);
    }

    #[test]
    fn history_overview_tolerates_non_ascii_timestamps_without_losing_totals() {
        let mut entry = entry();
        entry.timestamp = "💣-10-23T00:00:00.000Z".to_owned();
        let overview = super::summarize_history(&[entry]);
        assert_eq!(overview.items_cleaned, 2);
        assert!(overview.days.is_empty());
    }

    #[test]
    fn clearing_history_requires_explicit_confirmation() {
        assert!(!super::clear_authorized(false));
        assert!(super::clear_authorized(true));
    }

    #[test]
    fn deletion_queries_filter_time_and_origin_then_page_newest_first() {
        let records = vec![
            deleted("2026-10-20T00:00:00.000Z", DeletionOrigin::Local),
            deleted("2026-10-21T00:00:00.000Z", DeletionOrigin::Cloud),
            deleted("2026-10-22T00:00:00.000Z", DeletionOrigin::Local),
        ];
        let query = DeletionLogQuery {
            from: Some("2026-10-20T00:00:00.000Z".to_owned()),
            to: Some("2026-10-22T00:00:00.000Z".to_owned()),
            origin: Some(DeletionOrigin::Local),
            offset: Some(0),
            limit: Some(1),
        };
        let (page, total) = filter_deletions(&records, &query).unwrap();
        assert_eq!(total, 2);
        assert_eq!(page[0].ts, "2026-10-22T00:00:00.000Z");
        let (page, _) = filter_deletions(
            &records,
            &DeletionLogQuery {
                origin: Some(DeletionOrigin::Local),
                offset: Some(1),
                limit: Some(1),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(page[0].ts, "2026-10-20T00:00:00.000Z");
    }

    #[test]
    fn validates_cloud_history_fields_and_optional_details() {
        let entry = CloudActionEntry {
            id: "cloud-1".to_owned(),
            command_type: "scan".to_owned(),
            request_id: "request-1".to_owned(),
            timestamp: "2026-10-23T00:00:00.000Z".to_owned(),
            duration: 123,
            success: false,
            error: Some("failed".to_owned()),
            summary: Some("Scanned 1,204 files".to_owned()),
        };
        assert!(super::validate_cloud_entry(&entry).is_ok());
        let mut invalid = entry;
        invalid.command_type = String::new();
        assert!(super::validate_cloud_entry(&invalid).is_err());
    }

    #[test]
    fn cleanup_receipt_validation_rejects_unsafe_ids_and_overlong_paths() {
        let mut receipt = CleanupReceipt {
            version: 1,
            id: "123e4567-e89b-12d3-a456-426614174000".to_owned(),
            parent_id: None,
            started_at: "2026-10-23T00:00:00.000Z".to_owned(),
            completed_at: "2026-10-23T00:00:01.000Z".to_owned(),
            origin: DeletionOrigin::Local,
            selected: 1,
            found: Some(1),
            unselected: Some(0),
            attempted: 1,
            deleted: 1,
            skipped: 0,
            failed: 0,
            selected_bytes: 10,
            unknown_size_items: 0,
            removed_bytes: 10,
            path_logging: true,
            volume_changes: Vec::new(),
            reasons: Vec::new(),
            categories: Vec::new(),
            details: Vec::new(),
            details_truncated: 0,
        };
        assert!(super::validate_cleanup_receipt(&receipt, true).is_ok());
        receipt.id = "../outside".to_owned();
        assert!(super::validate_cleanup_receipt(&receipt, true).is_err());
        receipt.id = "123e4567-e89b-12d3-a456-426614174000".to_owned();
        receipt.details.push(CleanupReceiptItem {
            id: "item-1".to_owned(),
            category: "temp".to_owned(),
            path: Some("x".repeat(32 * 1024 + 1)),
            outcome: CleanupOutcome::Deleted,
            reason: String::new(),
            attempted: true,
            selected_bytes: Some(10),
            removed_bytes: 10,
        });
        assert!(super::validate_cleanup_receipt(&receipt, true).is_err());
    }

    #[test]
    fn deletion_csv_quotes_comma_quotes_and_newlines() {
        let mut record = deleted("2026-10-20T00:00:00.000Z", DeletionOrigin::Local);
        record.category = "a,\"b".to_owned();
        record.path = "C:\\line\n\"file\".txt".to_owned();
        let csv = deletion_csv_record(&record);
        assert!(csv.contains("\"a,\"\"b\""));
        assert!(csv.contains("\"C:\\line\n\"\"file\"\".txt\""));
    }

    #[test]
    fn deletion_query_rejects_invalid_calendar_dates() {
        let query = DeletionLogQuery {
            from: Some("2026-02-30T00:00:00.000Z".to_owned()),
            ..Default::default()
        };
        assert!(filter_deletions(&[], &query).is_err());
        let query = DeletionLogQuery {
            from: Some("99999999999999999999-01-01T00:00:00.000Z".to_owned()),
            ..Default::default()
        };
        assert!(filter_deletions(&[], &query).is_err());
    }

    fn deleted(ts: &str, origin: DeletionOrigin) -> DeletedFileRecord {
        DeletedFileRecord {
            ts: ts.to_owned(),
            path: "C:\\temp\\a.tmp".to_owned(),
            size: 42,
            category: "temp".to_owned(),
            origin,
            truncated: None,
        }
    }
}
