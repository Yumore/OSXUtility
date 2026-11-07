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
}

pub trait StaleUninstallScanner: Send + Sync {
    fn scan(&self) -> StaleUninstallAudit;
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
