use crate::kudu_history::{CleanupReceipt, HistoryEntryType, ScanHistoryEntry};
use serde::Serialize;
use std::collections::BTreeMap;

const SHAREABLE_CATEGORY_TYPES: &[&str] = &[
    "system",
    "browser",
    "app",
    "gaming",
    "recycleBin",
    "uninstallLeftovers",
    "shortcut",
    "database",
    "environment",
    "privacyTraces",
];

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct CleanupShareCategory {
    pub category_type: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct CleanupShareData {
    pub bytes: u64,
    pub items: u64,
    pub cleanups: u64,
    pub categories: Vec<CleanupShareCategory>,
}

impl CleanupShareData {
    pub fn can_share(&self) -> bool {
        self.cleanups > 0 && (self.items > 0 || self.bytes > 0)
    }
}

pub fn share_history(entries: &[ScanHistoryEntry]) -> CleanupShareData {
    let mut data = CleanupShareData::default();
    let mut category_totals = BTreeMap::<String, u64>::new();

    for entry in entries.iter().filter(|entry| {
        entry.entry_type == HistoryEntryType::Cleaner
            && (entry.total_items_cleaned > 0 || entry.total_space_saved > 0)
    }) {
        data.bytes = data.bytes.saturating_add(entry.total_space_saved);
        data.items = data.items.saturating_add(entry.total_items_cleaned);
        data.cleanups = data.cleanups.saturating_add(1);

        for category in &entry.categories {
            let Some(category_type) = category.category_type.as_deref() else {
                continue;
            };
            if category.space_saved == 0 || !SHAREABLE_CATEGORY_TYPES.contains(&category_type) {
                continue;
            }
            let total = category_totals.entry(category_type.to_owned()).or_default();
            *total = total.saturating_add(category.space_saved);
        }
    }

    data.categories = category_totals
        .into_iter()
        .map(|(category_type, bytes)| CleanupShareCategory {
            category_type,
            bytes,
        })
        .collect();
    data
}

pub fn share_cleanup_activity(
    entries: &[ScanHistoryEntry],
    receipts: &[CleanupReceipt],
) -> CleanupShareData {
    let mut data = share_history(entries);
    for receipt in receipts
        .iter()
        .filter(|receipt| receipt.deleted > 0 || receipt.removed_bytes > 0)
    {
        data.bytes = data.bytes.saturating_add(receipt.removed_bytes);
        data.items = data.items.saturating_add(receipt.deleted);
        data.cleanups = data.cleanups.saturating_add(1);
    }
    data
}

#[cfg(test)]
mod tests {
    use super::share_history;
    use crate::kudu_history::{HistoryCategory, HistoryEntryType, ScanHistoryEntry};

    fn entry(
        entry_type: HistoryEntryType,
        items: u64,
        bytes: u64,
        categories: Vec<HistoryCategory>,
    ) -> ScanHistoryEntry {
        ScanHistoryEntry {
            id: "private-history-id".to_owned(),
            entry_type,
            timestamp: "2026-10-23T10:00:00.000Z".to_owned(),
            duration: 1_250,
            total_items_found: items,
            total_items_cleaned: items,
            total_items_skipped: 0,
            total_space_saved: bytes,
            categories,
            error_count: 3,
            scheduled: Some(true),
            schedule_name: Some("Private device name".to_owned()),
            cleaned_from: Some("C:\\Users\\Private".to_owned()),
            cleaned_to: Some("C:\\Users\\Private\\secret.txt".to_owned()),
        }
    }

    fn category(category_type: Option<&str>, name: &str, bytes: u64) -> HistoryCategory {
        HistoryCategory {
            name: name.to_owned(),
            category_type: category_type.map(str::to_owned),
            items_found: 1,
            items_cleaned: 1,
            space_saved: bytes,
        }
    }

    #[test]
    fn share_history_includes_only_completed_cleanup_runs_with_work() {
        let entries = [
            entry(
                HistoryEntryType::Cleaner,
                4,
                1_024,
                vec![category(Some("app"), "Private application", 1_024)],
            ),
            entry(HistoryEntryType::Registry, 8, 2_048, Vec::new()),
            entry(HistoryEntryType::Cleaner, 0, 0, Vec::new()),
            entry(
                HistoryEntryType::Cleaner,
                0,
                512,
                vec![category(Some("browser"), "Browser cache", 512)],
            ),
        ];

        assert_eq!(
            share_history(&entries),
            super::CleanupShareData {
                bytes: 1_536,
                items: 4,
                cleanups: 2,
                categories: vec![
                    super::CleanupShareCategory {
                        category_type: "app".to_owned(),
                        bytes: 1_024,
                    },
                    super::CleanupShareCategory {
                        category_type: "browser".to_owned(),
                        bytes: 512,
                    },
                ],
            }
        );
    }

    #[test]
    fn share_projection_uses_only_allowlisted_category_ids_and_aggregates_them() {
        let entry = entry(
            HistoryEntryType::Cleaner,
            2,
            100,
            vec![
                category(Some("app"), "Private app name", 50),
                category(Some("app"), "Another private name", 25),
                category(Some("C:\\Users\\Private"), "Secret path", 20),
                category(None, "Unclassified private item", 5),
                category(Some("system"), "Windows details", 0),
            ],
        );

        let share = share_history(&[entry]);
        assert_eq!(
            share.categories,
            vec![super::CleanupShareCategory {
                category_type: "app".to_owned(),
                bytes: 75,
            }]
        );
        let public_data = serde_json::to_string(&share).unwrap();
        assert!(!public_data.contains("Private"));
        assert!(!public_data.contains("Secret"));
        assert!(!public_data.contains("C:\\\\Users"));
    }

    #[test]
    fn share_totals_saturate_instead_of_wrapping() {
        let first = entry(HistoryEntryType::Cleaner, u64::MAX, u64::MAX, Vec::new());
        let second = entry(HistoryEntryType::Cleaner, 1, 1, Vec::new());
        let share = share_history(&[first, second]);
        assert_eq!(share.bytes, u64::MAX);
        assert_eq!(share.items, u64::MAX);
        assert_eq!(share.cleanups, 2);
    }

    #[test]
    fn sharing_is_disabled_without_any_cleaned_items_or_saved_space() {
        let empty = share_history(&[entry(
            HistoryEntryType::Cleaner,
            0,
            0,
            vec![category(Some("app"), "app", 0)],
        )]);
        assert!(!empty.can_share());
        assert!(share_history(&[entry(HistoryEntryType::Cleaner, 0, 10, Vec::new(),)]).can_share());
    }
}
