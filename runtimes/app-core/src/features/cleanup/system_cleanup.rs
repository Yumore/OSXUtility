use crate::error::AppError;
use std::time::Instant;

pub const DELETE_OLDEST_SHADOW_CONFIRMATION: &str = "DELETE-OLDEST-SHADOW";
pub const DISABLE_HIBERNATION_CONFIRMATION: &str = "DISABLE-HIBERNATION";
pub const DELETE_WINDOWS_OLD_CONFIRMATION: &str = "DELETE-WINDOWS-OLD";
pub const RUN_CLEANMGR_CONFIRMATION: &str = "RUN-CLEANMGR";
pub const CLEANMGR_CATEGORIES: [&str; 22] = [
    "Active Setup Temp Folders",
    "BranchCache",
    "Downloaded Program Files",
    "Internet Cache Files",
    "Memory Dump Files",
    "Offline Pages Files",
    "Old ChkDsk Files",
    "Recycle Bin",
    "Service Pack Cleanup",
    "Setup Log Files",
    "System error memory dump files",
    "System error minidump files",
    "Temporary Files",
    "Temporary Setup Files",
    "Thumbnail Cache",
    "Update Cleanup",
    "Upgrade Discarded Files",
    "Windows Defender",
    "Windows Error Reporting Archive Files",
    "Windows Error Reporting Queue Files",
    "Windows ESD installation files",
    "Windows Upgrade Log Files",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SystemCleanupAction {
    DeleteOldestShadowCopy,
    DisableHibernation,
    DeleteWindowsOld,
    RunCleanMgr,
}

impl SystemCleanupAction {
    pub fn confirmation_phrase(self) -> &'static str {
        match self {
            Self::DeleteOldestShadowCopy => DELETE_OLDEST_SHADOW_CONFIRMATION,
            Self::DisableHibernation => DISABLE_HIBERNATION_CONFIRMATION,
            Self::DeleteWindowsOld => DELETE_WINDOWS_OLD_CONFIRMATION,
            Self::RunCleanMgr => RUN_CLEANMGR_CONFIRMATION,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SystemCleanupCommandResult {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub elapsed_milliseconds: u128,
    pub timed_out: bool,
}

impl SystemCleanupCommandResult {
    pub fn succeeded(&self) -> bool {
        !self.timed_out && self.exit_code == Some(0)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SystemCleanupSnapshot {
    pub system_drive: String,
    pub shadow_copy_count: Option<usize>,
    pub shadow_copy_output: String,
    pub hibernation_file_bytes: Option<u64>,
    pub windows_old_bytes: Option<u64>,
    pub windows_old_scan_error: Option<String>,
    pub cleanmgr_available: bool,
}

pub trait SystemCleanupProvider: Send + Sync {
    fn inspect(&self) -> Result<SystemCleanupSnapshot, AppError>;
    fn inspect_for_action(
        &self,
        _action: SystemCleanupAction,
    ) -> Result<SystemCleanupSnapshot, AppError> {
        self.inspect()
    }
    fn execute(&self, action: SystemCleanupAction) -> Result<SystemCleanupCommandResult, AppError>;
}

pub fn system_cleanup_authorized(
    snapshot: Option<&SystemCleanupSnapshot>,
    action: SystemCleanupAction,
    confirmed: bool,
    phrase: &str,
) -> bool {
    let Some(snapshot) = snapshot else {
        return false;
    };
    let action_is_available = match action {
        SystemCleanupAction::DeleteOldestShadowCopy => {
            snapshot.shadow_copy_count.is_some_and(|count| count > 1)
        }
        SystemCleanupAction::DisableHibernation => snapshot.hibernation_file_bytes.is_some(),
        SystemCleanupAction::DeleteWindowsOld => {
            snapshot.windows_old_bytes.is_some() && snapshot.windows_old_scan_error.is_none()
        }
        SystemCleanupAction::RunCleanMgr => snapshot.cleanmgr_available,
    };
    action_is_available && confirmed && phrase == action.confirmation_phrase()
}

pub fn run_system_cleanup_action(
    provider: &dyn SystemCleanupProvider,
    action: SystemCleanupAction,
) -> Result<SystemCleanupCommandResult, AppError> {
    let started = Instant::now();
    let latest = provider.inspect_for_action(action)?;
    let action_is_available = match action {
        SystemCleanupAction::DeleteOldestShadowCopy => {
            latest.shadow_copy_count.is_some_and(|count| count > 1)
        }
        SystemCleanupAction::DisableHibernation => latest.hibernation_file_bytes.is_some(),
        SystemCleanupAction::DeleteWindowsOld => {
            latest.windows_old_bytes.is_some() && latest.windows_old_scan_error.is_none()
        }
        SystemCleanupAction::RunCleanMgr => latest.cleanmgr_available,
    };
    if !action_is_available {
        return Err(AppError::new(
            "系统状态已变化，当前操作不再适用；请重新检查。",
        ));
    }
    let mut result = provider.execute(action)?;
    result.elapsed_milliseconds = started.elapsed().as_millis();
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::{
        run_system_cleanup_action, system_cleanup_authorized, SystemCleanupAction,
        SystemCleanupCommandResult, SystemCleanupProvider, SystemCleanupSnapshot,
        CLEANMGR_CATEGORIES, DELETE_OLDEST_SHADOW_CONFIRMATION, DELETE_WINDOWS_OLD_CONFIRMATION,
        RUN_CLEANMGR_CONFIRMATION,
    };
    use crate::error::AppError;
    use std::sync::Mutex;

    struct FakeProvider {
        snapshot: SystemCleanupSnapshot,
        actions: Mutex<Vec<SystemCleanupAction>>,
    }

    impl SystemCleanupProvider for FakeProvider {
        fn inspect(&self) -> Result<SystemCleanupSnapshot, AppError> {
            Ok(self.snapshot.clone())
        }

        fn execute(
            &self,
            action: SystemCleanupAction,
        ) -> Result<SystemCleanupCommandResult, AppError> {
            self.actions.lock().unwrap().push(action);
            Ok(SystemCleanupCommandResult {
                exit_code: Some(0),
                stdout: String::new(),
                stderr: String::new(),
                elapsed_milliseconds: 1,
                timed_out: false,
            })
        }
    }

    fn build_snapshot(
        shadow_count: Option<usize>,
        hibernation_file_bytes: Option<u64>,
    ) -> SystemCleanupSnapshot {
        SystemCleanupSnapshot {
            system_drive: "C:\\".to_owned(),
            shadow_copy_count: shadow_count,
            shadow_copy_output: String::new(),
            hibernation_file_bytes,
            windows_old_bytes: Some(4096),
            windows_old_scan_error: None,
            cleanmgr_available: true,
        }
    }

    #[test]
    fn requires_available_action_explicit_confirmation_and_exact_phrase() {
        let snapshot = build_snapshot(Some(2), Some(1024));
        assert!(!system_cleanup_authorized(
            None,
            SystemCleanupAction::DeleteOldestShadowCopy,
            true,
            DELETE_OLDEST_SHADOW_CONFIRMATION
        ));
        assert!(!system_cleanup_authorized(
            Some(&snapshot),
            SystemCleanupAction::DeleteOldestShadowCopy,
            false,
            DELETE_OLDEST_SHADOW_CONFIRMATION
        ));
        assert!(!system_cleanup_authorized(
            Some(&snapshot),
            SystemCleanupAction::DeleteOldestShadowCopy,
            true,
            "delete-oldest-shadow"
        ));
        assert!(system_cleanup_authorized(
            Some(&snapshot),
            SystemCleanupAction::DeleteOldestShadowCopy,
            true,
            DELETE_OLDEST_SHADOW_CONFIRMATION
        ));
        assert!(!system_cleanup_authorized(
            Some(&build_snapshot(Some(1), Some(1))),
            SystemCleanupAction::DeleteOldestShadowCopy,
            true,
            DELETE_OLDEST_SHADOW_CONFIRMATION
        ));
    }

    #[test]
    fn rechecks_availability_immediately_before_execution() {
        let provider = FakeProvider {
            snapshot: build_snapshot(Some(1), Some(1024)),
            actions: Mutex::new(Vec::new()),
        };
        assert!(
            run_system_cleanup_action(&provider, SystemCleanupAction::DeleteOldestShadowCopy)
                .is_err()
        );
        assert!(provider.actions.lock().unwrap().is_empty());
    }

    #[test]
    fn windows_old_delete_requires_a_complete_scan_and_exact_confirmation() {
        let mut snapshot = build_snapshot(Some(2), Some(1024));
        assert!(!system_cleanup_authorized(
            Some(&snapshot),
            SystemCleanupAction::DeleteWindowsOld,
            true,
            "delete-windows-old"
        ));
        assert!(system_cleanup_authorized(
            Some(&snapshot),
            SystemCleanupAction::DeleteWindowsOld,
            true,
            DELETE_WINDOWS_OLD_CONFIRMATION
        ));
        snapshot.windows_old_scan_error = Some("access denied".to_owned());
        assert!(!system_cleanup_authorized(
            Some(&snapshot),
            SystemCleanupAction::DeleteWindowsOld,
            true,
            DELETE_WINDOWS_OLD_CONFIRMATION
        ));
    }

    #[test]
    fn executes_an_available_action_after_rechecking_state() {
        let provider = FakeProvider {
            snapshot: build_snapshot(Some(2), Some(1024)),
            actions: Mutex::new(Vec::new()),
        };
        let result =
            run_system_cleanup_action(&provider, SystemCleanupAction::DeleteWindowsOld).unwrap();
        assert!(result.succeeded());
        assert_eq!(
            *provider.actions.lock().unwrap(),
            [SystemCleanupAction::DeleteWindowsOld]
        );
    }

    #[test]
    fn cleanmgr_requires_exact_confirmation_and_is_available_only_with_system_tool() {
        let mut snapshot = build_snapshot(Some(2), Some(1024));
        assert!(!system_cleanup_authorized(
            Some(&snapshot),
            SystemCleanupAction::RunCleanMgr,
            true,
            "run-cleanmgr"
        ));
        assert!(system_cleanup_authorized(
            Some(&snapshot),
            SystemCleanupAction::RunCleanMgr,
            true,
            RUN_CLEANMGR_CONFIRMATION
        ));
        snapshot.cleanmgr_available = false;
        assert!(!system_cleanup_authorized(
            Some(&snapshot),
            SystemCleanupAction::RunCleanMgr,
            true,
            RUN_CLEANMGR_CONFIRMATION
        ));
        assert_eq!(CLEANMGR_CATEGORIES.len(), 22);
    }
}
