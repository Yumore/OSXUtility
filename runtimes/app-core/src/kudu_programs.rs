#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduInstalledProgram {
    pub id: String,
    pub display_name: String,
    pub publisher: String,
    pub display_version: String,
    pub install_date: String,
    pub estimated_size: u64,
    pub install_location: String,
    pub uninstall_string: String,
    pub quiet_uninstall_string: String,
    pub display_icon: String,
    pub registry_key: String,
    pub is_system_component: bool,
    pub is_windows_installer: bool,
    /// Unix timestamp in milliseconds; -1 means that Prefetch data was unavailable.
    pub last_used: i64,
}

pub trait KuduProgramsProvider: Send + Sync {
    fn list_installed_programs(&self) -> Result<Vec<KuduInstalledProgram>, String>;
}
