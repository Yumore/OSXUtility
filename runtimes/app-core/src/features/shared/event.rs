use crate::background_task::TaskMetadata;
use crate::error::AppError;
use crate::operation_id::OperationId;
use crate::result::OperationResult;
use crate::status::Severity;
use std::path::PathBuf;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProgressUpdate {
    pub operation_id: OperationId,
    pub stage: String,
    pub completed: u64,
    pub total: Option<u64>,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfirmationRequest {
    pub operation_id: OperationId,
    pub title: String,
    pub explanation: String,
    pub confirmation_phrase: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TaskEvent {
    Started {
        metadata: TaskMetadata,
        started_at_unix_millis: u128,
    },
    Log {
        operation_id: OperationId,
        severity: Severity,
        message: String,
    },
    Progress(ProgressUpdate),
    ConfirmationRequired(ConfirmationRequest),
    ReportReady {
        operation_id: OperationId,
        path: PathBuf,
    },
    Completed(OperationResult),
    Failed(AppError),
}
