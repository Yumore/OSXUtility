use app_core::kudu_storage_history::{StorageScope, StorageSnapshotSummary};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct StorageIndex {
    pub(super) version: u32,
    pub(super) scopes: Vec<StorageScope>,
    pub(super) snapshots: Vec<StorageSnapshotSummary>,
}

impl StorageIndex {
    pub(super) fn empty() -> Self {
        Self {
            version: 1,
            scopes: Vec::new(),
            snapshots: Vec::new(),
        }
    }
}
