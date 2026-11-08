use crate::operation_id::OperationId;
use crate::status::OperationStatus;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TaskOrigin {
    User,
    Schedule,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TaskMetadata {
    pub id: OperationId,
    pub title: String,
    pub category: String,
    pub origin: TaskOrigin,
    pub cancellable: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TaskLogRecord {
    pub metadata: TaskMetadata,
    pub started_at_unix_millis: u128,
    pub elapsed_milliseconds: u128,
    pub status: OperationStatus,
    pub summary: String,
}

pub trait TaskLogWriter: Send + Sync {
    fn append_task_record(&self, record: &TaskLogRecord) -> Result<(), String>;
}
