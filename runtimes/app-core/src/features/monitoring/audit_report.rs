use crate::error::AppError;
use crate::system_audit::SystemAuditResult;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuditReportPaths {
    pub json_path: String,
    pub markdown_path: String,
    pub applications_csv_path: String,
}

pub trait AuditReportWriter: Send + Sync {
    fn write(&self, audit: &SystemAuditResult) -> Result<AuditReportPaths, AppError>;
}
