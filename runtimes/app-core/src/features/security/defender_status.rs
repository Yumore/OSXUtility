#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DefenderStatusSnapshot {
    pub service_enabled: bool,
    pub antivirus_enabled: bool,
    pub real_time_protection_enabled: bool,
    pub quick_scan_age_days: Option<u32>,
    pub full_scan_age_days: Option<u32>,
    pub signature_version: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DefenderStatus {
    Available(DefenderStatusSnapshot),
    Unavailable { reason: String },
}

pub trait DefenderStatusProvider: Send + Sync {
    fn collect(&self) -> DefenderStatus;
}
