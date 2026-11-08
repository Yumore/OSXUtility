use std::fmt;

/// Connection state reported by `adb devices -l`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AndroidConnectionState {
    Device,
    Unauthorized,
    Offline,
    Missing,
    #[default]
    Unknown,
}

impl AndroidConnectionState {
    pub fn from_adb(value: &str) -> Self {
        match value.trim() {
            "device" => Self::Device,
            "unauthorized" => Self::Unauthorized,
            "offline" => Self::Offline,
            "missing" => Self::Missing,
            _ => Self::Unknown,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Device => "已连接",
            Self::Unauthorized => "等待手机授权",
            Self::Offline => "设备离线",
            Self::Missing => "设备未连接",
            Self::Unknown => "连接状态未知",
        }
    }
}

/// Identifies one explicitly selected Android device. Do not write `serial` to logs or reports.
#[derive(Clone, Default, Eq, PartialEq)]
pub struct AndroidDeviceInfo {
    pub serial: String,
    pub brand: String,
    pub model: String,
    pub android_release: String,
    pub build: String,
    /// Vendor OS build, for example HyperOS or ColorOS incremental version.
    pub vendor_os_version: String,
    pub connection_state: AndroidConnectionState,
}

impl fmt::Debug for AndroidDeviceInfo {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidDeviceInfo")
            .field("serial", &"<redacted>")
            .field("brand", &self.brand)
            .field("model", &self.model)
            .field("android_release", &self.android_release)
            .field("build", &self.build)
            .field("vendor_os_version", &self.vendor_os_version)
            .field("connection_state", &self.connection_state)
            .finish()
    }
}

impl AndroidDeviceInfo {
    pub fn redacted_label(&self) -> String {
        let model = if self.model.trim().is_empty() {
            "未知型号"
        } else {
            self.model.trim()
        };
        let brand = self.brand.trim();
        if brand.is_empty() {
            model.to_owned()
        } else {
            format!("{brand} {model}")
        }
    }
}
