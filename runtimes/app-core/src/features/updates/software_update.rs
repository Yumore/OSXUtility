use crate::cancellation::CancellationToken;
use crate::error::AppError;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SoftwareUpdateEngine {
    WinGet,
    Chocolatey,
    StoreOnly,
}

impl SoftwareUpdateEngine {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WinGet => "WinGet（含 Microsoft Store）",
            Self::Chocolatey => "Chocolatey（已管理软件包）",
            Self::StoreOnly => "Microsoft Store（仅 Store 应用）",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SoftwareUpdateStatus {
    Success,
    Partial,
    Failure,
    Cancelled,
    Skipped,
}

impl SoftwareUpdateStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "Success",
            Self::Partial => "PartialSuccess",
            Self::Failure => "Failure",
            Self::Cancelled => "Cancelled",
            Self::Skipped => "Skipped",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SoftwareUpdateStage {
    pub name: String,
    pub status: SoftwareUpdateStatus,
    pub exit_code: Option<i32>,
    pub elapsed_milliseconds: u128,
    pub output: String,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SoftwareUpdateOutcome {
    pub engine: SoftwareUpdateEngine,
    pub status: SoftwareUpdateStatus,
    pub stages: Vec<SoftwareUpdateStage>,
    pub log_path: String,
    pub message: String,
}

pub trait SoftwareUpdateProvider: Send + Sync {
    fn ensure_ready(&self, _engine: SoftwareUpdateEngine) -> Result<(), AppError> {
        Ok(())
    }

    fn update(
        &self,
        engine: SoftwareUpdateEngine,
        cancellation: &CancellationToken,
    ) -> Result<SoftwareUpdateOutcome, AppError>;
}

pub fn summarize_software_update_stages(stages: &[SoftwareUpdateStage]) -> SoftwareUpdateStatus {
    if stages.is_empty() {
        return SoftwareUpdateStatus::Failure;
    }
    let succeeded = stages
        .iter()
        .filter(|stage| stage.status == SoftwareUpdateStatus::Success)
        .count();
    let failed = stages
        .iter()
        .filter(|stage| stage.status == SoftwareUpdateStatus::Failure)
        .count();
    let cancelled = stages
        .iter()
        .any(|stage| stage.status == SoftwareUpdateStatus::Cancelled);
    if cancelled {
        return if succeeded == 0 && failed > 0 {
            SoftwareUpdateStatus::Failure
        } else if succeeded == 0 && failed == 0 {
            SoftwareUpdateStatus::Cancelled
        } else {
            SoftwareUpdateStatus::Partial
        };
    }
    if failed == 0 && succeeded > 0 {
        SoftwareUpdateStatus::Success
    } else if failed > 0 && succeeded > 0 {
        SoftwareUpdateStatus::Partial
    } else if failed == 0 {
        SoftwareUpdateStatus::Skipped
    } else {
        SoftwareUpdateStatus::Failure
    }
}

#[cfg(test)]
mod tests {
    use super::{summarize_software_update_stages, SoftwareUpdateStage, SoftwareUpdateStatus};

    fn stage(status: SoftwareUpdateStatus) -> SoftwareUpdateStage {
        SoftwareUpdateStage {
            name: "fixture".to_owned(),
            status,
            exit_code: None,
            elapsed_milliseconds: 0,
            output: String::new(),
            message: String::new(),
        }
    }

    #[test]
    fn summarizes_success_partial_failure_and_cancellation_without_overstating() {
        assert_eq!(
            summarize_software_update_stages(&[]),
            SoftwareUpdateStatus::Failure
        );
        assert_eq!(
            summarize_software_update_stages(&[stage(SoftwareUpdateStatus::Success)]),
            SoftwareUpdateStatus::Success
        );
        assert_eq!(
            summarize_software_update_stages(&[
                stage(SoftwareUpdateStatus::Success),
                stage(SoftwareUpdateStatus::Failure)
            ]),
            SoftwareUpdateStatus::Partial
        );
        assert_eq!(
            summarize_software_update_stages(&[stage(SoftwareUpdateStatus::Failure)]),
            SoftwareUpdateStatus::Failure
        );
        assert_eq!(
            summarize_software_update_stages(&[
                stage(SoftwareUpdateStatus::Success),
                stage(SoftwareUpdateStatus::Skipped)
            ]),
            SoftwareUpdateStatus::Success
        );
        assert_eq!(
            summarize_software_update_stages(&[stage(SoftwareUpdateStatus::Skipped)]),
            SoftwareUpdateStatus::Skipped
        );
        assert_eq!(
            summarize_software_update_stages(&[stage(SoftwareUpdateStatus::Cancelled)]),
            SoftwareUpdateStatus::Cancelled
        );
        assert_eq!(
            summarize_software_update_stages(&[
                stage(SoftwareUpdateStatus::Success),
                stage(SoftwareUpdateStatus::Cancelled)
            ]),
            SoftwareUpdateStatus::Partial
        );
        assert_eq!(
            summarize_software_update_stages(&[
                stage(SoftwareUpdateStatus::Failure),
                stage(SoftwareUpdateStatus::Cancelled)
            ]),
            SoftwareUpdateStatus::Failure
        );
    }
}
