use crate::operation_id::OperationId;
use std::fmt::{Display, Formatter};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppError {
    pub operation_id: Option<OperationId>,
    pub stage: Option<String>,
    pub message: String,
    pub native_code: Option<i64>,
    pub process_exit_code: Option<i32>,
}

impl AppError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            operation_id: None,
            stage: None,
            message: message.into(),
            native_code: None,
            process_exit_code: None,
        }
    }

    pub fn at_stage(mut self, stage: impl Into<String>) -> Self {
        self.stage = Some(stage.into());
        self
    }

    pub fn with_native_code(mut self, code: i64) -> Self {
        self.native_code = Some(code);
        self
    }

    pub fn with_process_exit_code(mut self, code: i32) -> Self {
        self.process_exit_code = Some(code);
        self
    }
}

impl Display for AppError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        if let Some(stage) = &self.stage {
            write!(formatter, "{stage}: {}", self.message)
        } else {
            formatter.write_str(&self.message)
        }
    }
}

impl std::error::Error for AppError {}
