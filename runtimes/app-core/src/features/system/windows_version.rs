#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowsVersionInfo {
    pub product_name: String,
    pub version_label: String,
    pub display_version: Option<String>,
    pub release_id: Option<String>,
    pub build_number: u32,
    pub update_build_revision: Option<u32>,
    pub is_server: bool,
    pub is_windows_10_or_later: bool,
    pub is_windows_11_or_later: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WindowsVersionStatus {
    Available(WindowsVersionInfo),
    Unavailable { reason: String },
}

pub trait WindowsVersionProvider: Send + Sync {
    fn collect(&self) -> WindowsVersionStatus;
}
