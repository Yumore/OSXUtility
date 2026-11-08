use crate::error::AppError;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlatformSnapshot {
    pub name: String,
    pub supported: bool,
    pub elevated: bool,
}

pub trait PlatformInfo: Send + Sync {
    fn snapshot(&self) -> Result<PlatformSnapshot, AppError>;
}
