use app_core::kudu_config::KuduSettingsProvider;
use app_core::kudu_software_updater::SoftwarePackageManager;
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScanEngine {
    Defender,
    ClamAv,
    YaraX,
}

impl ScanEngine {
    pub const ALL: [Self; 3] = [Self::Defender, Self::ClamAv, Self::YaraX];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Defender => "defender",
            Self::ClamAv => "clamav",
            Self::YaraX => "yara-x",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Defender => "Windows Defender",
            Self::ClamAv => "ClamAV",
            Self::YaraX => "YARA-X",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "defender" => Some(Self::Defender),
            "clamav" => Some(Self::ClamAv),
            "yara-x" => Some(Self::YaraX),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EnginePreferences {
    pub scan_default: Option<ScanEngine>,
    pub software_default: Option<SoftwarePackageManager>,
}

impl Default for EnginePreferences {
    fn default() -> Self {
        Self {
            scan_default: None,
            software_default: None,
        }
    }
}

impl EnginePreferences {
    pub fn load(provider: &dyn KuduSettingsProvider) -> Result<Self, String> {
        let locale = provider.system_locale();
        let settings = app_core::kudu_config::resolve_settings_for_locale(
            provider.read_config()?,
            locale.as_deref(),
        )?;
        let defaults = settings.get("engineDefaults").and_then(Value::as_object);
        let scan_default = defaults
            .and_then(|defaults| defaults.get("scan"))
            .and_then(Value::as_str)
            .and_then(ScanEngine::parse);
        let software_default = defaults
            .and_then(|defaults| defaults.get("software"))
            .and_then(Value::as_str)
            .and_then(SoftwarePackageManager::parse)
            .filter(|manager| manager.is_windows_manager());
        Ok(Self {
            scan_default,
            software_default,
        })
    }

    pub fn save(&self, provider: &dyn KuduSettingsProvider) -> Result<(), String> {
        let software = self.software_default.map(|manager| manager.as_str());
        provider
            .update_setting(
                "engineDefaults",
                json!({
                    "scan": self.scan_default.map(ScanEngine::as_str),
                    "software": software,
                }),
            )
            .map(|_| ())
    }

    pub fn scan_order(self) -> Vec<ScanEngine> {
        self.scan_default.map_or_else(
            || ScanEngine::ALL.to_vec(),
            |engine| vec![engine],
        )
    }

    pub fn software_order(self, supported: &[SoftwarePackageManager]) -> Vec<SoftwarePackageManager> {
        match self.software_default {
            Some(manager) if supported.contains(&manager) => vec![manager],
            Some(_) => Vec::new(),
            None => supported.to_vec(),
        }
    }
}
