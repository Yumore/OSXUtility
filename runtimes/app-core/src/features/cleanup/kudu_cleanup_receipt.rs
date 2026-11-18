use crate::kudu_history::{
    CleanupOutcome, CleanupReceipt, CleanupReceiptCategory, CleanupReceiptItem,
    CleanupReceiptReason, DeletionOrigin,
};
use crate::kudu_system_cleaner::{KuduSystemCleanExecutionResult, KuduSystemCleanItem};
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static NEXT_RECEIPT_ID: AtomicU64 = AtomicU64::new(1);

pub fn new_cleanup_receipt(
    items: &[KuduSystemCleanItem],
    execution: &KuduSystemCleanExecutionResult,
    found: usize,
    parent_id: Option<String>,
    started_at: SystemTime,
) -> CleanupReceipt {
    let id = new_receipt_id();
    let started_at = format_utc_timestamp(started_at);
    let recycled = execution
        .recycled_ids
        .iter()
        .map(String::as_str)
        .collect::<HashSet<_>>();
    let failed = execution
        .failed
        .iter()
        .map(|(id, _)| id.as_str())
        .collect::<HashSet<_>>();

    let details = items
        .iter()
        .map(|item| {
            let (outcome, reason, removed_bytes) = if recycled.contains(item.id.as_str()) {
                (CleanupOutcome::Deleted, String::new(), item.size_bytes)
            } else if failed.contains(item.id.as_str()) {
                (CleanupOutcome::Failed, "unexpected-error".to_owned(), 0)
            } else {
                (CleanupOutcome::Skipped, "scan-result-expired".to_owned(), 0)
            };
            CleanupReceiptItem {
                id: item.id.clone(),
                category: item.subcategory.clone(),
                path: Some(item.path.clone()),
                outcome,
                reason,
                attempted: true,
                selected_bytes: Some(item.size_bytes),
                removed_bytes,
            }
        })
        .collect::<Vec<_>>();

    let mut categories = BTreeMap::<String, (u64, u64)>::new();
    let mut reasons = BTreeMap::<String, u64>::new();
    let mut deleted = 0_u64;
    let mut skipped = 0_u64;
    let mut failed_count = 0_u64;
    let mut selected_bytes = 0_u64;
    let mut removed_bytes = 0_u64;
    for item in &details {
        let category = categories.entry(item.category.clone()).or_default();
        category.0 = category.0.saturating_add(1);
        category.1 = category.1.saturating_add(item.removed_bytes);
        selected_bytes = selected_bytes.saturating_add(item.selected_bytes.unwrap_or_default());
        removed_bytes = removed_bytes.saturating_add(item.removed_bytes);
        match item.outcome {
            CleanupOutcome::Deleted => deleted = deleted.saturating_add(1),
            CleanupOutcome::Skipped => skipped = skipped.saturating_add(1),
            CleanupOutcome::Failed => failed_count = failed_count.saturating_add(1),
        }
        if !item.reason.is_empty() {
            let reason_count = reasons.entry(item.reason.clone()).or_default();
            *reason_count = reason_count.saturating_add(1);
        }
    }

    let details_truncated = details.len().saturating_sub(5_000) as u64;
    CleanupReceipt {
        version: 1,
        id,
        parent_id,
        started_at,
        completed_at: format_utc_timestamp(SystemTime::now()),
        origin: DeletionOrigin::Local,
        selected: items.len() as u64,
        found: Some(found as u64),
        unselected: Some((found.saturating_sub(items.len())) as u64),
        attempted: items.len() as u64,
        deleted,
        skipped,
        failed: failed_count,
        selected_bytes,
        unknown_size_items: 0,
        removed_bytes,
        path_logging: false,
        volume_changes: Vec::new(),
        reasons: reasons
            .into_iter()
            .map(|(reason, count)| CleanupReceiptReason { reason, count })
            .collect(),
        categories: categories
            .into_iter()
            .map(|(name, (selected, removed_bytes))| CleanupReceiptCategory {
                name,
                selected,
                removed_bytes,
            })
            .collect(),
        details: details.into_iter().take(5_000).collect(),
        details_truncated,
    }
}

fn new_receipt_id() -> String {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let sequence = NEXT_RECEIPT_ID.fetch_add(1, Ordering::Relaxed) as u128;
    let hex = format!("{:032x}", timestamp.wrapping_add(sequence));
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

fn format_utc_timestamp(time: SystemTime) -> String {
    let elapsed = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = elapsed.as_secs();
    let days = (seconds / 86_400) as i64;
    let seconds_in_day = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = seconds_in_day / 3_600;
    let minute = (seconds_in_day % 3_600) / 60;
    let second = seconds_in_day % 60;
    format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z",
        millis = elapsed.subsec_millis()
    )
}

fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
    let shifted = days_since_epoch + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    (year + i64::from(month <= 2), month, day)
}

#[cfg(test)]
mod tests {
    use super::{format_utc_timestamp, new_cleanup_receipt};
    use crate::kudu_history::{CleanupOutcome, DeletionOrigin};
    use crate::kudu_system_cleaner::{KuduSystemCleanExecutionResult, KuduSystemCleanItem};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    fn item(id: &str, category: &str, path: &str) -> KuduSystemCleanItem {
        KuduSystemCleanItem {
            id: id.to_owned(),
            subcategory: category.to_owned(),
            path: path.to_owned(),
            size_bytes: 128,
            modified_unix_ms: 1,
            recency_cutoff_unix_ms: 0,
            bypass_recency_cutoff: false,
            selected: true,
        }
    }

    #[test]
    fn cleanup_receipt_projects_outcomes_and_hides_error_text() {
        let items = [
            item("deleted", "Browser cache", "C:\\Users\\private\\a"),
            item("failed", "Browser cache", "C:\\Users\\private\\b"),
        ];
        let execution = KuduSystemCleanExecutionResult {
            recycled_ids: vec!["deleted".to_owned()],
            failed: vec![("failed".to_owned(), "private path in error".to_owned())],
            bytes_recovered: 128,
            ..KuduSystemCleanExecutionResult::default()
        };
        let receipt = new_cleanup_receipt(&items, &execution, 5, None, SystemTime::now());
        assert!(crate::kudu_history::valid_receipt_id(&receipt.id));
        assert_eq!(receipt.origin, DeletionOrigin::Local);
        assert_eq!(receipt.found, Some(5));
        assert_eq!(receipt.unselected, Some(3));
        assert_eq!(receipt.deleted, 1);
        assert_eq!(receipt.failed, 1);
        assert_eq!(receipt.selected_bytes, 256);
        assert_eq!(receipt.removed_bytes, 128);
        assert_eq!(receipt.details[0].outcome, CleanupOutcome::Deleted);
        assert_eq!(receipt.details[1].reason, "unexpected-error");
        assert!(receipt.details.iter().all(|item| item.path.is_some()));
        assert!(!serde_json::to_string(&receipt)
            .unwrap()
            .contains("private path in error"));
    }

    #[test]
    fn cleanup_receipt_limits_details_and_tracks_truncation() {
        let items = (0..5_002)
            .map(|index| item(&format!("item-{index}"), "System cache", "C:\\Temp\\x"))
            .collect::<Vec<_>>();
        let receipt = new_cleanup_receipt(
            &items,
            &KuduSystemCleanExecutionResult::default(),
            items.len(),
            None,
            SystemTime::now(),
        );
        assert_eq!(receipt.details.len(), 5_000);
        assert_eq!(receipt.details_truncated, 2);
        assert_eq!(receipt.skipped, 5_002);
    }

    #[test]
    fn timestamps_use_utc_calendar_dates_and_milliseconds() {
        assert_eq!(
            format_utc_timestamp(UNIX_EPOCH + Duration::from_millis(1_767_225_600_007)),
            "2026-01-01T00:00:00.007Z"
        );
    }
}
