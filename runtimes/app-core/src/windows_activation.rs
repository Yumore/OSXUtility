use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WindowsLicenseChannel {
    Retail,
    Oem,
    VolumeMak,
    OrganizationManaged,
    Other(String),
    Unknown,
}

impl WindowsLicenseChannel {
    pub fn from_wmi(value: Option<&str>) -> Self {
        let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
            return Self::Unknown;
        };
        let normalized = value.to_ascii_lowercase();
        if normalized.contains("kms") || normalized.contains("gvlk") {
            Self::OrganizationManaged
        } else if normalized.contains("mak") {
            Self::VolumeMak
        } else if normalized.starts_with("oem") {
            Self::Oem
        } else if normalized.starts_with("retail") {
            Self::Retail
        } else {
            Self::Other(sanitize_display_value(value, 80))
        }
    }

    pub fn label(&self) -> &str {
        match self {
            Self::Retail => "零售许可",
            Self::Oem => "OEM 许可",
            Self::VolumeMak => "批量 MAK 许可",
            Self::OrganizationManaged => "组织管理的批量/KMS 许可",
            Self::Other(_) => "其他许可通道",
            Self::Unknown => "无法识别",
        }
    }

    pub fn detail(&self) -> Option<&str> {
        match self {
            Self::Other(value) => Some(value),
            _ => None,
        }
    }

    pub fn requires_organization_confirmation(&self) -> bool {
        matches!(self, Self::OrganizationManaged)
    }

    pub fn is_known(&self) -> bool {
        matches!(
            self,
            Self::Retail | Self::Oem | Self::VolumeMak | Self::OrganizationManaged
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WindowsLicenseState {
    Licensed,
    Unlicensed,
    OutOfBoxGrace,
    OutOfToleranceGrace,
    NonGenuineGrace,
    Notification,
    ExtendedGrace,
    Unknown(u32),
}

impl WindowsLicenseState {
    pub fn from_wmi(value: u32) -> Self {
        match value {
            0 => Self::Unlicensed,
            1 => Self::Licensed,
            2 => Self::OutOfBoxGrace,
            3 => Self::OutOfToleranceGrace,
            4 => Self::NonGenuineGrace,
            5 => Self::Notification,
            6 => Self::ExtendedGrace,
            other => Self::Unknown(other),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Licensed => "已授权",
            Self::Unlicensed => "未授权",
            Self::OutOfBoxGrace => "初始宽限期",
            Self::OutOfToleranceGrace => "宽限期",
            Self::NonGenuineGrace => "非正版宽限状态",
            Self::Notification => "通知状态",
            Self::ExtendedGrace => "延长宽限期",
            Self::Unknown(_) => "无法识别",
        }
    }

    pub fn is_known(self) -> bool {
        !matches!(self, Self::Unknown(_))
    }

    fn permits_installed_license_attempt(self) -> bool {
        !matches!(self, Self::Unlicensed | Self::Unknown(_))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowsActivationStatus {
    pub edition: String,
    pub channel: WindowsLicenseChannel,
    pub license_state: WindowsLicenseState,
    pub grace_period_minutes: Option<u32>,
    pub license_status_reason: Option<u32>,
    pub has_installed_license: bool,
    /// A KMS/GVLK channel is only a hint; it does not prove organizational ownership.
    pub organization_managed_hint: bool,
    pub diagnostic_message: Option<String>,
}

impl WindowsActivationStatus {
    /// Returns a reason code only for the Windows notification licensing state.
    pub fn license_status_reason_hex(&self) -> Option<String> {
        (self.license_state == WindowsLicenseState::Notification)
            .then_some(self.license_status_reason)
            .flatten()
            .map(|reason| format!("0x{reason:08X}"))
    }

    pub fn validate_attempt(
        &self,
        confirmation: WindowsActivationConfirmation,
    ) -> Result<(), &'static str> {
        if !confirmation.confirmed {
            return Err("尝试激活需要用户明确确认。");
        }
        if !self.has_installed_license || !self.license_state.permits_installed_license_attempt() {
            return Err("未发现可用于激活的已安装许可记录；未运行激活命令。");
        }
        if !self.channel.is_known() {
            return Err("许可通道无法识别；为避免错误操作，未运行激活命令。");
        }
        if self.channel.requires_organization_confirmation()
            && !confirmation.organization_managed_confirmed
        {
            return Err("批量/KMS 激活需要确认此设备由组织合法管理；未运行激活命令。");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{WindowsActivationStatus, WindowsLicenseChannel, WindowsLicenseState};

    fn status(license_state: WindowsLicenseState, reason: Option<u32>) -> WindowsActivationStatus {
        WindowsActivationStatus {
            edition: "Pro".to_owned(),
            channel: WindowsLicenseChannel::Retail,
            license_state,
            grace_period_minutes: None,
            license_status_reason: reason,
            has_installed_license: true,
            organization_managed_hint: false,
            diagnostic_message: None,
        }
    }

    #[test]
    fn notification_reason_preserves_full_unsigned_hex_value() {
        assert_eq!(
            status(WindowsLicenseState::Notification, Some(0xC004_F123))
                .license_status_reason_hex()
                .as_deref(),
            Some("0xC004F123")
        );
    }

    #[test]
    fn reason_is_hidden_for_other_states_or_when_missing() {
        assert_eq!(
            status(WindowsLicenseState::Licensed, Some(0xC004_F123)).license_status_reason_hex(),
            None
        );
        assert_eq!(
            status(WindowsLicenseState::Notification, None).license_status_reason_hex(),
            None
        );
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WindowsActivationConfirmation {
    pub confirmed: bool,
    pub organization_managed_confirmed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowsActivationCommand {
    pub executable: PathBuf,
    pub arguments: Vec<OsString>,
    pub timeout: Duration,
}

pub trait WindowsActivationProvider: Send + Sync {
    fn read_status(&self) -> Result<WindowsActivationStatus, String>;
    fn open_activation_settings(&self) -> Result<(), String>;
    fn prepare_activation(
        &self,
        confirmation: WindowsActivationConfirmation,
    ) -> Result<WindowsActivationCommand, String>;
}

fn sanitize_display_value(value: &str, max_chars: usize) -> String {
    value
        .chars()
        .filter(|character| !character.is_control())
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_owned()
}
