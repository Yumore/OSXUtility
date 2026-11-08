#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CleanupCandidate {
    pub category: String,
    pub root_path: String,
    pub path: String,
    pub relative_path: String,
    pub byte_count: u64,
    pub last_modified_unix_seconds: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CleanupAudit {
    pub candidates: Vec<CleanupCandidate>,
    pub scan_errors: Vec<String>,
    pub configuration_error: Option<String>,
}

pub trait CleanupAuditProvider: Send + Sync {
    fn collect(&self, system_drive_root: &str) -> CleanupAudit;

    fn collect_with_config_directory(
        &self,
        system_drive_root: &str,
        _config_directory: Option<&std::path::Path>,
    ) -> CleanupAudit {
        self.collect(system_drive_root)
    }

    fn collect_with_enabled_categories(
        &self,
        system_drive_root: &str,
        _additional_categories: &[String],
    ) -> CleanupAudit {
        self.collect(system_drive_root)
    }

    fn collect_with_enabled_categories_and_config_directory(
        &self,
        system_drive_root: &str,
        additional_categories: &[String],
        _config_directory: Option<&std::path::Path>,
    ) -> CleanupAudit {
        self.collect_with_enabled_categories(system_drive_root, additional_categories)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CleanupCategorySummary {
    pub category: String,
    pub file_count: usize,
    pub byte_count: u64,
}

pub fn summarize_candidates(candidates: &[CleanupCandidate]) -> Vec<CleanupCategorySummary> {
    let mut summaries = std::collections::BTreeMap::<String, (usize, u64)>::new();
    for candidate in candidates {
        let entry = summaries.entry(candidate.category.clone()).or_default();
        entry.0 += 1;
        entry.1 = entry.1.saturating_add(candidate.byte_count);
    }
    summaries
        .into_iter()
        .map(
            |(category, (file_count, byte_count))| CleanupCategorySummary {
                category,
                file_count,
                byte_count,
            },
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{summarize_candidates, CleanupCandidate};

    #[test]
    fn summarizes_cleanup_candidates_by_category() {
        let candidates = vec![
            CleanupCandidate {
                category: "UserTemp".to_owned(),
                root_path: "C:\\Temp".to_owned(),
                path: "C:\\Temp\\a.tmp".to_owned(),
                relative_path: "a.tmp".to_owned(),
                byte_count: 12,
                last_modified_unix_seconds: 1,
            },
            CleanupCandidate {
                category: "UserTemp".to_owned(),
                root_path: "C:\\Temp".to_owned(),
                path: "C:\\Temp\\b.tmp".to_owned(),
                relative_path: "b.tmp".to_owned(),
                byte_count: 20,
                last_modified_unix_seconds: 2,
            },
        ];
        assert_eq!(
            summarize_candidates(&candidates),
            [super::CleanupCategorySummary {
                category: "UserTemp".to_owned(),
                file_count: 2,
                byte_count: 32,
            }]
        );
    }
}
