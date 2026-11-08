use app_core::c_cleaner_leftovers::{UninstallLeftoverAudit, UninstallLeftoverOperationResult};
use app_core::c_cleaner_uninstall::SoftwareUninstallAudit;
use app_platform_windows::ScheduledStandardUninstallSummary;

pub(super) enum PanelMessage {
    Inventory(Result<SoftwareUninstallAudit, String>),
    Uninstall(Result<ScheduledStandardUninstallSummary, String>),
    Residues(Result<UninstallLeftoverAudit, String>),
    Quarantine(Result<UninstallLeftoverOperationResult, String>),
    Restore(Result<UninstallLeftoverOperationResult, String>),
}
