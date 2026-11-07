use crate::error::AppError;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum YaraMaintenanceStatus {
    Success,
    Partial,
    Failure,
    Cancelled,
}

impl YaraMaintenanceStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "Success",
            Self::Partial => "Partial",
            Self::Failure => "Failure",
            Self::Cancelled => "Cancelled",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct YaraMaintenanceResult {
    pub component: String,
    pub status: YaraMaintenanceStatus,
    pub current_version: Option<String>,
    pub latest_version: Option<String>,
    pub detail: Option<String>,
    pub elapsed_milliseconds: u128,
    pub output: String,
    pub message: String,
}

pub trait YaraMaintainer: Send + Sync {
    fn update_runtime(&self) -> Result<YaraMaintenanceResult, AppError>;
    fn update_rules(&self) -> Result<YaraMaintenanceResult, AppError>;
    fn cancel_update(&self) -> Result<(), AppError>;
}
