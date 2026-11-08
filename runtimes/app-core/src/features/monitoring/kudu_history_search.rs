use crate::kudu_history::{HistoryEntryType, ScanHistoryEntry};

pub fn filter_history_entry_indices(
    entries: &[ScanHistoryEntry],
    entry_type: Option<HistoryEntryType>,
    query: &str,
) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry_type.map_or(true, |selected| entry.entry_type == selected))
        .filter(|(_, entry)| query.is_empty() || entry_matches(entry, &query))
        .map(|(index, _)| index)
        .collect()
}

fn entry_matches(entry: &ScanHistoryEntry, query: &str) -> bool {
    let (type_token, type_label) = match entry.entry_type {
        HistoryEntryType::Cleaner => ("cleaner", "清理"),
        HistoryEntryType::Registry => ("registry", "注册表"),
        HistoryEntryType::Debloater => ("debloater", "系统精简"),
        HistoryEntryType::Network => ("network", "网络"),
        HistoryEntryType::Drivers => ("drivers", "驱动"),
        HistoryEntryType::Malware => ("malware", "恶意软件扫描"),
        HistoryEntryType::Privacy => ("privacy", "隐私"),
        HistoryEntryType::Startup => ("startup", "启动项"),
        HistoryEntryType::Services => ("services", "服务"),
        HistoryEntryType::SoftwareUpdate => ("software-update", "软件更新"),
        HistoryEntryType::CveScan => ("cve-scan", "CVE 扫描"),
    };

    [
        entry.id.as_str(),
        entry.timestamp.as_str(),
        type_token,
        type_label,
    ]
    .into_iter()
    .any(|value| contains_query(value, query))
        || entry
            .schedule_name
            .as_deref()
            .is_some_and(|value| contains_query(value, query))
        || entry
            .cleaned_from
            .as_deref()
            .is_some_and(|value| contains_query(value, query))
        || entry
            .cleaned_to
            .as_deref()
            .is_some_and(|value| contains_query(value, query))
        || entry.categories.iter().any(|category| {
            contains_query(&category.name, query)
                || category
                    .category_type
                    .as_deref()
                    .is_some_and(|value| contains_query(value, query))
        })
}

fn contains_query(value: &str, query: &str) -> bool {
    value.to_lowercase().contains(query)
}

#[cfg(test)]
mod tests {
    use super::filter_history_entry_indices;
    use crate::kudu_history::{HistoryCategory, HistoryEntryType, ScanHistoryEntry};

    fn entry(id: &str, entry_type: HistoryEntryType) -> ScanHistoryEntry {
        ScanHistoryEntry {
            id: id.to_owned(),
            entry_type,
            timestamp: "2026-10-23T10:00:00.000Z".to_owned(),
            duration: 1_250,
            total_items_found: 4,
            total_items_cleaned: 2,
            total_items_skipped: 1,
            total_space_saved: 2_048,
            categories: vec![HistoryCategory {
                name: "Temporary Files".to_owned(),
                category_type: Some("temp".to_owned()),
                items_found: 4,
                items_cleaned: 2,
                space_saved: 2_048,
            }],
            error_count: 0,
            scheduled: Some(true),
            schedule_name: Some("Weekly Cleanup".to_owned()),
            cleaned_from: Some("2026-10-23T09:00:00.000Z".to_owned()),
            cleaned_to: Some("2026-10-23T09:00:01.250Z".to_owned()),
        }
    }

    #[test]
    fn search_matches_case_insensitive_ids_dates_tasks_sources_and_categories() {
        let entries = [
            entry("cleanup-42", HistoryEntryType::Cleaner),
            entry("network-9", HistoryEntryType::Network),
        ];

        assert_eq!(
            filter_history_entry_indices(&entries, None, " CLEANUP-42 ").len(),
            1
        );
        for query in [
            "2026-10-23T10:00",
            "weekly cleanup",
            "temporary files",
            "TEMP",
            "2026-10-23T09:00",
        ] {
            assert_eq!(
                filter_history_entry_indices(&entries, None, query).len(),
                2,
                "{query}"
            );
        }
    }

    #[test]
    fn search_matches_localized_and_legacy_type_names() {
        let entries = [
            entry("cleanup-42", HistoryEntryType::Cleaner),
            entry("network-9", HistoryEntryType::Network),
        ];
        assert_eq!(
            filter_history_entry_indices(&entries, None, "清理").len(),
            1
        );
        assert_eq!(
            filter_history_entry_indices(&entries, None, "network").len(),
            1
        );
    }

    #[test]
    fn selected_type_and_text_search_are_applied_together() {
        let entries = [
            entry("cleanup-42", HistoryEntryType::Cleaner),
            entry("network-9", HistoryEntryType::Network),
        ];
        let results =
            filter_history_entry_indices(&entries, Some(HistoryEntryType::Cleaner), "temp");
        assert_eq!(results.len(), 1);
        assert_eq!(entries[results[0]].id, "cleanup-42");
        assert!(
            filter_history_entry_indices(&entries, Some(HistoryEntryType::Cleaner), "network")
                .is_empty()
        );
    }

    #[test]
    fn blank_search_preserves_existing_type_filter_behavior() {
        let entries = [
            entry("cleanup-42", HistoryEntryType::Cleaner),
            entry("network-9", HistoryEntryType::Network),
        ];
        assert_eq!(filter_history_entry_indices(&entries, None, "   ").len(), 2);
        assert_eq!(
            entries[filter_history_entry_indices(&entries, Some(HistoryEntryType::Network), "")[0]]
                .id,
            "network-9"
        );
    }
}
