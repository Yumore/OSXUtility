use crate::cancellation::CancellationToken;
use crate::error::AppError;
use std::collections::BTreeSet;

pub const STALE_UNINSTALL_REMOVE_CONFIRMATION: &str = "REMOVE-STALE-UNINSTALL-ENTRIES";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StaleUninstallEntry {
    pub registry_path: String,
    pub display_name: String,
    pub install_location: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct StaleUninstallAudit {
    pub entries: Vec<StaleUninstallEntry>,
    pub scan_errors: Vec<String>,
    pub cancelled: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct StaleUninstallRemovalRequest {
    pub entries: Vec<StaleUninstallEntry>,
    pub confirmation: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct StaleUninstallRemovalResult {
    pub deleted_registry_paths: Vec<String>,
    pub skipped_registry_paths: Vec<String>,
    pub failures: Vec<String>,
    pub cancelled: bool,
}

pub trait StaleUninstallScanner: Send + Sync {
    fn scan(&self) -> StaleUninstallAudit;

    fn scan_with_cancellation(&self, cancellation: &CancellationToken) -> StaleUninstallAudit {
        let mut audit = self.scan();
        if cancellation.is_cancelled() {
            audit.entries.clear();
            audit.cancelled = true;
        }
        audit
    }
}

pub trait StaleUninstallMaintainer: Send + Sync {
    fn remove_selected(
        &self,
        request: &StaleUninstallRemovalRequest,
        cancellation: &CancellationToken,
    ) -> Result<StaleUninstallRemovalResult, AppError>;
}

pub fn prepare_stale_uninstall_removal(
    request: &StaleUninstallRemovalRequest,
) -> Result<Vec<StaleUninstallEntry>, AppError> {
    if request.confirmation != STALE_UNINSTALL_REMOVE_CONFIRMATION {
        return Err(AppError::new("残留卸载项删除确认短语不匹配。"));
    }
    if request.entries.is_empty() {
        return Err(AppError::new("请至少选择一个残留卸载项。"));
    }
    let mut seen = BTreeSet::new();
    for entry in &request.entries {
        if entry.registry_path.trim().is_empty()
            || entry.install_location.trim().is_empty()
            || !seen.insert(entry.registry_path.to_lowercase())
        {
            return Err(AppError::new("残留卸载项选择无效或包含重复注册表路径。"));
        }
    }
    Ok(request.entries.clone())
}

pub fn is_stale_install_location(install_location: &str, path_exists: bool) -> bool {
    !install_location.trim().is_empty() && !path_exists
}

#[cfg(test)]
mod tests {
    use super::is_stale_install_location;

    #[test]
    fn only_nonempty_missing_install_locations_are_reported() {
        assert!(is_stale_install_location("D:\\Apps\\Missing", false));
        assert!(!is_stale_install_location("D:\\Apps\\Present", true));
        assert!(!is_stale_install_location("   ", false));
    }
}
