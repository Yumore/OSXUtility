use app_core::kudu_storage_history::{StorageRow, StorageSnapshotStatus};

pub(super) struct ScanOutcome {
    pub(super) rows: Vec<StorageRow>,
    pub(super) total_bytes: u64,
    pub(super) files: u64,
    pub(super) skipped: u64,
    pub(super) errors: u64,
    pub(super) status: StorageSnapshotStatus,
    pub(super) reason: Option<String>,
}
