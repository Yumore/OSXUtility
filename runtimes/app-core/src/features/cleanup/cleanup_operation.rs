use crate::cleanup_audit::CleanupCandidate;
use crate::error::AppError;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CleanupFileResult {
    pub source_path: String,
    pub quarantine_path: Option<String>,
    pub byte_count: u64,
    pub sha256: String,
    pub restored: bool,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CleanupOperationResult {
    pub operation: String,
    pub run_id: String,
    pub manifest_path: String,
    pub moved_file_count: usize,
    pub moved_byte_count: u64,
    pub files: Vec<CleanupFileResult>,
    pub recycle_bin_status: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScheduledCleanupDispositionItem {
    pub path: String,
    pub byte_count: u64,
    pub succeeded: bool,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScheduledCleanupDispositionResult {
    pub permanent_delete: bool,
    pub items: Vec<ScheduledCleanupDispositionItem>,
}

pub trait CleanupExecutor: Send + Sync {
    fn quarantine(
        &self,
        candidates: &[CleanupCandidate],
        run_id: &str,
        empty_recycle_bin: bool,
    ) -> Result<CleanupOperationResult, AppError>;

    fn restore(&self, manifest_path: &str) -> Result<CleanupOperationResult, AppError>;
}
