use app_core::c_cleaner_leftovers::UninstallLeftoverAudit;
use app_core::c_cleaner_uninstall::SoftwareUninstallEntry;
use app_core::c_cleaner_uninstall_force::authorize_force_uninstall;
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;

use crate::scheduled_cleanup_uninstall::{
    ScheduledStandardUninstallSummary, WindowsScheduledStandardUninstaller,
};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CcleanerForceUninstallReview {
    pub uninstall_summary: ScheduledStandardUninstallSummary,
    pub leftover_audit: Option<UninstallLeftoverAudit>,
    pub leftover_scan_error: Option<String>,
}

pub fn run_ccleaner_force_uninstall_review(
    application: &SoftwareUninstallEntry,
    prefer_silent: bool,
    timeout_seconds: u64,
    risk_confirmation: &str,
    cancellation: &CancellationToken,
) -> Result<CcleanerForceUninstallReview, AppError> {
    authorize_force_uninstall(application, risk_confirmation)?;

    let uninstall_summary = WindowsScheduledStandardUninstaller.run_interactive(
        std::slice::from_ref(application),
        prefer_silent,
        timeout_seconds,
        risk_confirmation,
        cancellation,
    )?;

    if uninstall_summary.cancelled || cancellation.is_cancelled() {
        return Ok(CcleanerForceUninstallReview {
            uninstall_summary,
            leftover_audit: None,
            leftover_scan_error: None,
        });
    }

    let (leftover_audit, leftover_scan_error) =
        match crate::scan_ccleaner_uninstall_leftovers(application, cancellation) {
            Ok(audit) => (Some(audit), None),
            Err(error) => (None, Some(error.to_string())),
        };

    Ok(CcleanerForceUninstallReview {
        uninstall_summary,
        leftover_audit,
        leftover_scan_error,
    })
}
