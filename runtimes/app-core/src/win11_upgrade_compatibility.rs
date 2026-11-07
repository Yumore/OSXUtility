use crate::error::AppError;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Win11CompatibilityStatus {
    Preview,
    Success,
    Partial,
    Failure,
}

impl Win11CompatibilityStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Preview => "Preview",
            Self::Success => "Success",
            Self::Partial => "PartialSuccess",
            Self::Failure => "Failure",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Win11CompatibilityPreflight {
    pub is_administrator: bool,
    pub registry_path: String,
    pub value_name: String,
    pub key_exists: bool,
    pub value_exists: bool,
    pub value_kind: Option<u32>,
    pub value: Option<u32>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Win11CompatibilityOutcome {
    pub status: Win11CompatibilityStatus,
    pub run_id: Option<String>,
    pub journal_path: Option<String>,
    pub message: String,
}

pub trait Win11UpgradeCompatibilityProvider: Send + Sync {
    fn preflight(&self) -> Result<Win11CompatibilityPreflight, AppError>;
    fn apply(&self) -> Result<Win11CompatibilityOutcome, AppError>;
    fn revert(&self, run_id: &str) -> Result<Win11CompatibilityOutcome, AppError>;
}
