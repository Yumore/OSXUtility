use crate::operation_id::OperationId;
use crate::status::OperationStatus;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OperationResult {
    pub operation_id: OperationId,
    pub status: OperationStatus,
    pub summary: String,
    pub details: Vec<String>,
}

impl OperationResult {
    pub fn new(status: OperationStatus, summary: impl Into<String>) -> Self {
        Self {
            operation_id: OperationId::new(),
            status,
            summary: summary.into(),
            details: Vec::new(),
        }
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.details.push(detail.into());
        self
    }
}
