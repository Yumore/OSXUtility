use crate::error::AppError;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DefenderScanLevel {
    Default,
    Quick,
    Full,
    Custom,
}

impl DefenderScanLevel {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "Default" => Self::Default,
            "Quick" => Self::Quick,
            "Full" => Self::Full,
            "Custom" => Self::Custom,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Quick => "Quick",
            Self::Full => "Full",
            Self::Custom => "Custom",
        }
    }

    pub fn scan_type(self) -> &'static str {
        match self {
            Self::Default => "0",
            Self::Quick => "1",
            Self::Full => "2",
            Self::Custom => "3",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DefenderScanLevel, DefenderScanRequest};

    #[test]
    fn scan_levels_map_to_mpcmdrun_scan_types() {
        assert_eq!(DefenderScanLevel::Default.scan_type(), "0");
        assert_eq!(DefenderScanLevel::Quick.scan_type(), "1");
        assert_eq!(DefenderScanLevel::Full.scan_type(), "2");
        assert_eq!(DefenderScanLevel::Custom.scan_type(), "3");
    }

    #[test]
    fn default_scan_updates_signatures_before_quick_scan() {
        let request = DefenderScanRequest::default();
        assert_eq!(request.level, DefenderScanLevel::Quick);
        assert!(!request.skip_signature_update);
        assert_eq!(request.signature_source, "Default");
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DefenderScanRequest {
    pub level: DefenderScanLevel,
    pub custom_path: Option<String>,
    pub boot_sector_scan: bool,
    pub cpu_throttling: u8,
    pub disable_remediation: bool,
    pub return_hresult: bool,
    pub timeout_days: u8,
    pub skip_signature_update: bool,
    pub signature_source: String,
    pub unc_path: Option<String>,
}

impl Default for DefenderScanRequest {
    fn default() -> Self {
        Self {
            level: DefenderScanLevel::Quick,
            custom_path: None,
            boot_sector_scan: false,
            cpu_throttling: 0,
            disable_remediation: false,
            return_hresult: false,
            timeout_days: 0,
            skip_signature_update: false,
            signature_source: "Default".to_owned(),
            unc_path: None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DefenderScanOptions {
    pub boot_sector_scan: bool,
    pub cpu_throttling: u8,
    pub disable_remediation: bool,
    pub return_hresult: bool,
    pub timeout_days: u8,
    pub skip_signature_update: bool,
    pub signature_source: String,
    pub unc_path: Option<String>,
}

impl Default for DefenderScanOptions {
    fn default() -> Self {
        Self {
            boot_sector_scan: false,
            cpu_throttling: 0,
            disable_remediation: false,
            return_hresult: false,
            timeout_days: 0,
            skip_signature_update: false,
            signature_source: "Default".to_owned(),
            unc_path: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DefenderScanStatus {
    Success,
    Partial,
    Failure,
    Cancelled,
}

impl DefenderScanStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Success => "Success",
            Self::Partial => "Partial",
            Self::Failure => "Failure",
            Self::Cancelled => "Cancelled",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DefenderScanResult {
    pub level: DefenderScanLevel,
    pub status: DefenderScanStatus,
    pub signature_update_exit_code: Option<i32>,
    pub scan_exit_code: Option<i32>,
    pub scan_already_in_progress: bool,
    pub elapsed_milliseconds: u128,
    pub output: String,
    pub message: String,
}

pub trait DefenderScanner: Send + Sync {
    fn ensure_available(&self) -> Result<(), AppError>;

    fn scan(&self, request: &DefenderScanRequest) -> Result<DefenderScanResult, AppError>;

    fn update_signatures(
        &self,
        signature_source: &str,
        unc_path: Option<&str>,
    ) -> Result<DefenderScanResult, AppError>;

    fn cancel(&self) -> Result<DefenderScanResult, AppError>;
}
