use crate::cancellation::CancellationToken;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct KuduRecycleBinStats {
    pub item_count: u64,
    pub total_size_bytes: u64,
    /// Number of per-drive recycle-bin directories that could not be inspected.
    pub inaccessible_bins: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KuduRecycleBinCleanRequest {
    /// `autoApply` on the active schedule is the user's explicit unattended-clean consent.
    pub schedule_auto_apply: bool,
    /// Record successfully deleted original paths when the Kudu setting enables it.
    pub record_deletions: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduRecycleBinDeletedItem {
    pub path: String,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KuduRecycleBinCleanResult {
    pub payloads_found: u64,
    pub payloads_deleted: u64,
    pub payloads_failed: u64,
    pub orphan_metadata_deleted: u64,
    pub inaccessible_bins: u64,
    pub cancelled: bool,
    /// Explains why cleanup was refused before any mutation began.
    pub mutation_not_performed_reason: Option<String>,
    /// Original paths confirmed absent after their payload deletion.
    pub deleted_items: Vec<KuduRecycleBinDeletedItem>,
    /// Deleted payloads that could not be safely verified or described for logging.
    pub deletion_log_entries_unavailable: u64,
}

pub trait KuduRecycleBinProvider: Send + Sync {
    fn scan(&self, cancellation: &CancellationToken) -> Result<KuduRecycleBinStats, String>;

    fn empty(
        &self,
        request: &KuduRecycleBinCleanRequest,
        cancellation: &CancellationToken,
    ) -> Result<KuduRecycleBinCleanResult, String>;
}

pub fn validate_recycle_bin_clean_request(
    request: &KuduRecycleBinCleanRequest,
) -> Result<(), String> {
    if !request.schedule_auto_apply {
        return Err("计划未启用自动应用，拒绝清空回收站。".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{validate_recycle_bin_clean_request, KuduRecycleBinCleanRequest};

    #[test]
    fn empty_requires_explicit_schedule_auto_apply_authorization() {
        assert!(
            validate_recycle_bin_clean_request(&KuduRecycleBinCleanRequest {
                schedule_auto_apply: false,
                record_deletions: false,
            })
            .is_err()
        );
        assert!(
            validate_recycle_bin_clean_request(&KuduRecycleBinCleanRequest {
                schedule_auto_apply: true,
                record_deletions: false,
            })
            .is_ok()
        );
    }
}
