use crate::error::AppError;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UserDataMigrationItem {
    pub label: String,
    pub source_path: String,
    pub target_path: String,
    pub status: UserDataMigrationStatus,
    pub byte_count: u64,
    pub message: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UserDataMigrationStatus {
    Preview,
    AlreadyOnTarget,
    Success,
    Partial,
    Skipped,
    Failure,
}

impl UserDataMigrationStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Preview => "Preview",
            Self::AlreadyOnTarget => "AlreadyOnTarget",
            Self::Success => "Success",
            Self::Partial => "Partial",
            Self::Skipped => "Skipped",
            Self::Failure => "Failure",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UserDataMigrationAudit {
    pub target_drive: String,
    pub apply_requested: bool,
    pub items: Vec<UserDataMigrationItem>,
}

pub trait UserDataMigrationProvider: Send + Sync {
    fn run(&self, target_drive: &str, apply: bool) -> Result<UserDataMigrationAudit, AppError>;
}
