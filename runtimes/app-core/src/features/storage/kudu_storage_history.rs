use crate::cancellation::CancellationToken;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const STORAGE_HISTORY_RETENTION_DAYS: i64 = 90;
pub const STORAGE_HISTORY_MAX_SCOPES: usize = 10;
pub const STORAGE_HISTORY_MAX_SNAPSHOTS: usize = 900;
pub const STORAGE_HISTORY_MAX_ROWS: usize = 5_000;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageScope {
    pub id: String,
    pub name: String,
    pub path: String,
    pub volume_id: String,
    pub relative_root: String,
    pub daily: bool,
    pub growth_alert_bytes: Option<u64>,
    pub free_alert_percent: Option<u8>,
    pub last_attempt_at: Option<String>,
    pub last_alert_at: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageRow {
    pub path: String,
    pub bytes: u64,
    pub files: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StorageSnapshotStatus {
    Complete,
    Partial,
    Cancelled,
    Unavailable,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageSnapshot {
    pub version: u32,
    pub id: String,
    pub scope_id: String,
    pub scope_key: String,
    pub created_at: String,
    pub duration_ms: u64,
    pub status: StorageSnapshotStatus,
    pub reason: Option<String>,
    pub volume_id: String,
    pub total_bytes: u64,
    pub files: u64,
    pub skipped: u64,
    pub errors: u64,
    pub volume_size: Option<u64>,
    pub volume_free: Option<u64>,
    pub rows: Vec<StorageRow>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StorageCaptureResult {
    pub snapshot: StorageSnapshot,
    pub alert: Option<String>,
    pub alert_error: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageSnapshotSummary {
    pub version: u32,
    pub id: String,
    pub scope_id: String,
    pub scope_key: String,
    pub created_at: String,
    pub duration_ms: u64,
    pub status: StorageSnapshotStatus,
    pub reason: Option<String>,
    pub volume_id: String,
    pub total_bytes: u64,
    pub files: u64,
    pub skipped: u64,
    pub errors: u64,
    pub volume_size: Option<u64>,
    pub volume_free: Option<u64>,
    pub metadata_bytes: u64,
    pub checksum: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StorageChange {
    Added,
    Removed,
    Changed,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StorageComparisonRow {
    pub path: String,
    pub before: Option<u64>,
    pub after: Option<u64>,
    pub delta: i128,
    pub change: StorageChange,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StorageComparison {
    pub comparable: bool,
    pub reason: Option<String>,
    pub delta: Option<i128>,
    pub rows: Vec<StorageComparisonRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StorageCapacityProjection {
    pub bytes_per_day: f64,
    pub days_remaining: f64,
    pub earliest_days: f64,
    pub latest_days: f64,
    pub observations: usize,
    pub span_days: f64,
    pub r_squared: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StorageHistoryList {
    pub scopes: Vec<StorageScope>,
    pub snapshots: Vec<StorageSnapshotSummary>,
    pub total: usize,
    pub projection: Option<StorageCapacityProjection>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StorageCaptureProgress {
    pub current_path: String,
    pub entries_scanned: usize,
    pub directories_scanned: usize,
    pub files_counted: u64,
    pub bytes_counted: u64,
    pub skipped: u64,
    pub errors: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StorageComparisonPage {
    pub comparison: StorageComparison,
    pub total: usize,
}

pub trait KuduStorageHistoryProvider: Send + Sync {
    fn daily_capture_supported(&self) -> bool {
        true
    }
    fn list(&self, scope_id: &str, offset: usize) -> Result<StorageHistoryList, String>;
    fn add_scope(&self, path: &str) -> Result<Option<StorageScope>, String>;
    fn configure_scope(
        &self,
        id: &str,
        daily: bool,
        growth_alert_bytes: Option<u64>,
        free_alert_percent: Option<u8>,
    ) -> Result<(), String>;
    fn capture(
        &self,
        id: &str,
        cancellation: &CancellationToken,
        progress: &dyn Fn(StorageCaptureProgress),
    ) -> Result<StorageCaptureResult, String>;
    fn cancel_capture(&self);
    fn run_daily_capture(&self) -> Result<Option<StorageCaptureResult>, String>;
    fn delete(&self, id: &str, scope: bool) -> Result<(), String>;
    fn compare(
        &self,
        before_id: &str,
        after_id: &str,
        offset: usize,
    ) -> Result<StorageComparisonPage, String>;
    fn export(&self, snapshot_id: &str, destination: &str) -> Result<bool, String>;
    fn open(&self, snapshot_id: &str, relative_path: &str) -> Result<(), String>;
}

pub fn is_valid_storage_id(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| {
            if [8, 13, 18, 23].contains(&index) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

pub fn parse_storage_timestamp(value: &str) -> Option<i64> {
    parse_utc_millis(value)
}

pub fn validate_storage_snapshot(snapshot: &StorageSnapshot) -> Result<(), String> {
    if snapshot.version != 1
        || !is_valid_storage_id(&snapshot.id)
        || !is_valid_storage_id(&snapshot.scope_id)
        || snapshot.rows.len() > STORAGE_HISTORY_MAX_ROWS
        || snapshot
            .rows
            .iter()
            .any(|row| row.path.len() > 32_768 || row.path.contains('\0'))
    {
        return Err("存储历史快照格式无效。".to_owned());
    }
    if parse_utc_millis(&snapshot.created_at).is_none() {
        return Err("存储历史快照时间无效。".to_owned());
    }
    Ok(())
}

pub fn compare_storage_snapshots(
    before: &StorageSnapshot,
    after: &StorageSnapshot,
) -> StorageComparison {
    let not_comparable = |reason: &str| StorageComparison {
        comparable: false,
        reason: Some(reason.to_owned()),
        delta: None,
        rows: Vec::new(),
    };
    if before.status != StorageSnapshotStatus::Complete
        || after.status != StorageSnapshotStatus::Complete
    {
        return not_comparable("incomplete");
    }
    if before.scope_key.is_empty()
        || before.scope_key != after.scope_key
        || before.volume_id != after.volume_id
    {
        return not_comparable("scope");
    }
    let (Some(before_time), Some(after_time)) = (
        parse_utc_millis(&before.created_at),
        parse_utc_millis(&after.created_at),
    ) else {
        return not_comparable("order");
    };
    if after_time <= before_time {
        return not_comparable("order");
    }
    let old = before
        .rows
        .iter()
        .map(|row| (row.path.as_str(), row.bytes))
        .collect::<BTreeMap<_, _>>();
    let next = after
        .rows
        .iter()
        .map(|row| (row.path.as_str(), row.bytes))
        .collect::<BTreeMap<_, _>>();
    let paths = old
        .keys()
        .chain(next.keys())
        .copied()
        .filter(|path| !path.is_empty())
        .collect::<BTreeSet<_>>();
    let mut rows = paths
        .into_iter()
        .filter_map(|path| {
            let old_bytes = old.get(path).copied();
            let new_bytes = next.get(path).copied();
            let delta = i128::from(new_bytes.unwrap_or(0)) - i128::from(old_bytes.unwrap_or(0));
            let change = match (old_bytes, new_bytes) {
                (None, Some(_)) => StorageChange::Added,
                (Some(_), None) => StorageChange::Removed,
                _ => StorageChange::Changed,
            };
            if delta == 0 && change == StorageChange::Changed {
                None
            } else {
                Some(StorageComparisonRow {
                    path: path.to_owned(),
                    before: old_bytes,
                    after: new_bytes,
                    delta,
                    change,
                })
            }
        })
        .collect::<Vec<_>>();
    rows.sort_by_key(|row| std::cmp::Reverse(row.delta.abs()));
    StorageComparison {
        comparable: true,
        reason: None,
        delta: Some(i128::from(after.total_bytes) - i128::from(before.total_bytes)),
        rows,
    }
}

pub fn project_storage_capacity(
    snapshots: &[StorageSnapshotSummary],
) -> Option<StorageCapacityProjection> {
    let newest = snapshots
        .iter()
        .max_by_key(|snapshot| parse_utc_millis(&snapshot.created_at).unwrap_or(i64::MIN))?;
    let volume_size = newest.volume_size?;
    let _volume_free = newest.volume_free?;
    if volume_size == 0 {
        return None;
    }
    let mut points = snapshots
        .iter()
        .filter(|snapshot| {
            snapshot.scope_key == newest.scope_key
                && snapshot.volume_id == newest.volume_id
                && snapshot.volume_size == Some(volume_size)
                && snapshot.volume_free.is_some()
        })
        .filter_map(|snapshot| {
            Some((
                parse_utc_millis(&snapshot.created_at)?,
                volume_size.saturating_sub(snapshot.volume_free?),
            ))
        })
        .collect::<Vec<_>>();
    points.sort_by_key(|point| point.0);
    let mut per_day = BTreeMap::<i64, (i64, u64)>::new();
    for point in points {
        per_day.insert(point.0.div_euclid(86_400_000), point);
    }
    let days = per_day.into_values().collect::<Vec<_>>();
    if days.len() < 7 {
        return None;
    }
    let origin = days.first()?.0;
    let span_days = (days.last()?.0 - origin) as f64 / 86_400_000.0;
    if span_days < 7.0 {
        return None;
    }
    let xs = days
        .iter()
        .map(|point| (point.0 - origin) as f64 / 86_400_000.0)
        .collect::<Vec<_>>();
    let ys = days.iter().map(|point| point.1 as f64).collect::<Vec<_>>();
    let mean_x = xs.iter().sum::<f64>() / xs.len() as f64;
    let mean_y = ys.iter().sum::<f64>() / ys.len() as f64;
    let sxx = xs.iter().map(|x| (x - mean_x).powi(2)).sum::<f64>();
    if sxx <= 0.0 {
        return None;
    }
    let slope = xs
        .iter()
        .zip(&ys)
        .map(|(x, y)| (x - mean_x) * (y - mean_y))
        .sum::<f64>()
        / sxx;
    let residual = xs
        .iter()
        .zip(&ys)
        .map(|(x, y)| (y - (mean_y + slope * (x - mean_x))).powi(2))
        .sum::<f64>();
    let total = ys.iter().map(|y| (y - mean_y).powi(2)).sum::<f64>();
    let r_squared = if total > 0.0 {
        1.0 - residual / total
    } else {
        0.0
    };
    let margin = 2.0 * (residual / (xs.len() - 2) as f64 / sxx).sqrt();
    let volume_free = newest.volume_free? as f64;
    if slope <= 0.0 || slope - margin <= 0.0 || r_squared < 0.8 || volume_free / slope > 3650.0 {
        return None;
    }
    Some(StorageCapacityProjection {
        bytes_per_day: slope,
        days_remaining: volume_free / slope,
        earliest_days: volume_free / (slope + margin),
        latest_days: volume_free / (slope - margin),
        observations: days.len(),
        span_days,
        r_squared,
    })
}

fn parse_utc_millis(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    if bytes.len() < 20
        || bytes.get(4) != Some(&b'-')
        || bytes.get(7) != Some(&b'-')
        || bytes.get(10) != Some(&b'T')
        || bytes.get(13) != Some(&b':')
        || bytes.get(16) != Some(&b':')
        || bytes.last() != Some(&b'Z')
    {
        return None;
    }
    let number = |range: std::ops::Range<usize>| -> Option<i64> { value.get(range)?.parse().ok() };
    let year = number(0..4)?;
    let month = number(5..7)?;
    let day = number(8..10)?;
    let hour = number(11..13)?;
    let minute = number(14..16)?;
    let second = number(17..19)?;
    let max_day = match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return None,
    };
    if !(1..=max_day).contains(&day) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let fraction = if bytes.get(19) == Some(&b'.') {
        let end = value.len().checked_sub(1)?;
        let digits = value.get(20..end)?;
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let millis = format!("{digits:0<3}");
        millis.get(..3)?.parse::<i64>().ok()?
    } else if bytes.get(19) == Some(&b'Z') {
        0
    } else {
        return None;
    };
    let adjusted_year = year - i64::from(month <= 2);
    let era = adjusted_year.div_euclid(400);
    let year_of_era = adjusted_year - era * 400;
    let shifted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    Some((((days * 24 + hour) * 60 + minute) * 60 + second) * 1_000 + fraction)
}

#[cfg(test)]
mod tests {
    use super::{
        compare_storage_snapshots, is_valid_storage_id, project_storage_capacity,
        validate_storage_snapshot, StorageChange, StorageRow, StorageScope, StorageSnapshot,
        StorageSnapshotStatus, StorageSnapshotSummary,
    };

    const SCOPE: &str = "12345678-1234-1234-1234-123456789abc";
    const BEFORE: &str = "22345678-1234-1234-1234-123456789abc";
    const AFTER: &str = "32345678-1234-1234-1234-123456789abc";

    fn snapshot(id: &str, created_at: &str, rows: Vec<StorageRow>) -> StorageSnapshot {
        StorageSnapshot {
            version: 1,
            id: id.to_owned(),
            scope_id: SCOPE.to_owned(),
            scope_key: "scope-key".to_owned(),
            created_at: created_at.to_owned(),
            duration_ms: 100,
            status: StorageSnapshotStatus::Complete,
            reason: None,
            volume_id: "volume".to_owned(),
            total_bytes: rows.iter().map(|row| row.bytes).sum(),
            files: rows.iter().map(|row| row.files).sum(),
            skipped: 0,
            errors: 0,
            volume_size: Some(1_000_000),
            volume_free: Some(500_000),
            rows,
        }
    }

    fn summary(id: usize, day: usize, free: u64) -> StorageSnapshotSummary {
        let id = format!("{id:08x}-1234-1234-1234-123456789abc");
        let created_at = format!("2026-01-{day:02}T12:00:00.000Z");
        StorageSnapshotSummary {
            version: 1,
            id,
            scope_id: SCOPE.to_owned(),
            scope_key: "scope-key".to_owned(),
            created_at,
            duration_ms: 1,
            status: StorageSnapshotStatus::Complete,
            reason: None,
            volume_id: "volume".to_owned(),
            total_bytes: 0,
            files: 0,
            skipped: 0,
            errors: 0,
            volume_size: Some(1_000_000),
            volume_free: Some(free),
            metadata_bytes: 100,
            checksum: "a".repeat(64),
        }
    }

    #[test]
    fn ids_and_snapshot_bounds_are_validated() {
        assert!(is_valid_storage_id(SCOPE));
        assert!(!is_valid_storage_id("../snapshot"));
        assert!(
            validate_storage_snapshot(&snapshot(BEFORE, "2026-01-01T00:00:00.000Z", vec![]))
                .is_ok()
        );
        assert!(validate_storage_snapshot(&snapshot(BEFORE, "invalid", vec![])).is_err());
        assert!(
            validate_storage_snapshot(&snapshot(BEFORE, "2026-02-31T00:00:00Z", vec![])).is_err()
        );
        let bad_path = StorageRow {
            path: "bad\0path".to_owned(),
            bytes: 1,
            files: 1,
        };
        assert!(validate_storage_snapshot(&snapshot(
            BEFORE,
            "2026-01-01T00:00:00Z",
            vec![bad_path]
        ))
        .is_err());
    }

    #[test]
    fn comparison_rejects_incomplete_cross_volume_or_out_of_order_snapshots() {
        let before = snapshot(BEFORE, "2026-01-01T00:00:00.000Z", vec![]);
        let after = snapshot(AFTER, "2026-01-02T00:00:00.000Z", vec![]);
        let mut incomplete = after.clone();
        incomplete.status = StorageSnapshotStatus::Partial;
        assert_eq!(
            compare_storage_snapshots(&before, &incomplete)
                .reason
                .as_deref(),
            Some("incomplete")
        );
        let mut other_volume = after.clone();
        other_volume.volume_id = "other".to_owned();
        assert_eq!(
            compare_storage_snapshots(&before, &other_volume)
                .reason
                .as_deref(),
            Some("scope")
        );
        assert_eq!(
            compare_storage_snapshots(&after, &before).reason.as_deref(),
            Some("order")
        );
    }

    #[test]
    fn comparison_reports_added_removed_changed_rows_and_total_delta() {
        let before = snapshot(
            BEFORE,
            "2026-01-01T00:00:00.000Z",
            vec![
                StorageRow {
                    path: "changed".into(),
                    bytes: 10,
                    files: 1,
                },
                StorageRow {
                    path: "removed".into(),
                    bytes: 3,
                    files: 1,
                },
                StorageRow {
                    path: "same".into(),
                    bytes: 4,
                    files: 1,
                },
            ],
        );
        let after = snapshot(
            AFTER,
            "2026-01-02T00:00:00.000Z",
            vec![
                StorageRow {
                    path: "changed".into(),
                    bytes: 25,
                    files: 2,
                },
                StorageRow {
                    path: "added".into(),
                    bytes: 7,
                    files: 1,
                },
                StorageRow {
                    path: "same".into(),
                    bytes: 4,
                    files: 1,
                },
            ],
        );
        let result = compare_storage_snapshots(&before, &after);
        assert!(result.comparable);
        assert_eq!(result.delta, Some(19));
        assert_eq!(result.rows[0].path, "changed");
        assert_eq!(result.rows[0].delta, 15);
        assert!(result
            .rows
            .iter()
            .any(|row| row.change == StorageChange::Added));
        assert!(result
            .rows
            .iter()
            .any(|row| row.change == StorageChange::Removed));
        assert!(result.rows.iter().all(|row| row.path != "same"));
    }

    #[test]
    fn capacity_projection_requires_seven_days_of_stable_linear_growth() {
        let values = (1..=8)
            .map(|day| summary(day, day, 900_000 - day as u64 * 10_000))
            .collect::<Vec<_>>();
        let projection = project_storage_capacity(&values).expect("stable growth projection");
        assert_eq!(projection.observations, 8);
        assert!(projection.r_squared > 0.99);
        assert!((projection.bytes_per_day - 10_000.0).abs() < 1.0);
        assert!(project_storage_capacity(&values[..6]).is_none());
    }

    #[test]
    fn storage_scope_schema_round_trips_camel_case_fields() {
        let scope = StorageScope {
            id: SCOPE.to_owned(),
            name: "Tracked".to_owned(),
            path: "C:\\Tracked".to_owned(),
            volume_id: "volume".to_owned(),
            relative_root: "Tracked".to_owned(),
            daily: true,
            growth_alert_bytes: Some(1024),
            free_alert_percent: Some(10),
            last_attempt_at: None,
            last_alert_at: None,
        };
        let value = serde_json::to_value(&scope).expect("serialize scope");
        assert_eq!(value["volumeId"], "volume");
        assert_eq!(
            serde_json::from_value::<StorageScope>(value).unwrap(),
            scope
        );
    }
}
