use app_core::background_task::TaskMetadata;
use app_core::status::OperationStatus;
use std::collections::VecDeque;

#[derive(Clone, Debug)]
pub(crate) struct ActivityTaskSnapshot {
    pub(crate) metadata: TaskMetadata,
    /// `None` while the operation is running; set for terminal states.
    pub(crate) status: Option<OperationStatus>,
    pub(crate) stage: String,
    pub(crate) completed: Option<u64>,
    pub(crate) total: Option<u64>,
    pub(crate) message: String,
    pub(crate) logs: VecDeque<String>,
    pub(crate) started_at_unix_millis: u128,
    pub(crate) elapsed_milliseconds: u128,
    pub(crate) summary: String,
}
