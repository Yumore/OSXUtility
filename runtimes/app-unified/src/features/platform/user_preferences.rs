use crate::language::Language;
use crate::theme_choice::ThemeChoice;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::Builder;

const MAX_PREFERENCES_BYTES: u64 = 64 * 1024;
pub(crate) const MAX_PI_SYSTEM_PROMPT_BYTES: usize = 4 * 1024;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum UpdateChannel {
    #[default]
    Stable,
    Beta,
    Nightly,
}

impl UpdateChannel {
    pub(crate) fn sparkle_channels(self) -> &'static [&'static str] {
        match self {
            Self::Stable => &[],
            Self::Beta => &["beta"],
            Self::Nightly => &["beta", "nightly"],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum AppStoreRegion {
    #[default]
    #[serde(rename = "us")]
    UnitedStates,
    #[serde(rename = "cn")]
    MainlandChina,
    #[serde(rename = "tw")]
    Taiwan,
    #[serde(rename = "jp")]
    Japan,
    #[serde(rename = "gb")]
    UnitedKingdom,
    #[serde(rename = "ca")]
    Canada,
    #[serde(rename = "au")]
    Australia,
}

impl AppStoreRegion {
    pub(crate) const ALL: [Self; 7] = [
        Self::UnitedStates,
        Self::MainlandChina,
        Self::Taiwan,
        Self::Japan,
        Self::UnitedKingdom,
        Self::Canada,
        Self::Australia,
    ];

    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::UnitedStates => "us",
            Self::MainlandChina => "cn",
            Self::Taiwan => "tw",
            Self::Japan => "jp",
            Self::UnitedKingdom => "gb",
            Self::Canada => "ca",
            Self::Australia => "au",
        }
    }

    pub(crate) fn label_key(self) -> &'static str {
        match self {
            Self::UnitedStates => "packages_store_region_us",
            Self::MainlandChina => "packages_store_region_cn",
            Self::Taiwan => "packages_store_region_tw",
            Self::Japan => "packages_store_region_jp",
            Self::UnitedKingdom => "packages_store_region_gb",
            Self::Canada => "packages_store_region_ca",
            Self::Australia => "packages_store_region_au",
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|region| region.code() == code)
    }
}

fn deserialize_app_store_region<'de, D>(deserializer: D) -> Result<AppStoreRegion, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value
        .as_str()
        .and_then(AppStoreRegion::from_code)
        .unwrap_or_default())
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct UserPreferences {
    pub(crate) first_run_onboarding_completed: bool,
    #[cfg(windows)]
    pub(crate) kudu_autostart_migration_checked: bool,
    #[cfg(windows)]
    pub(crate) pending_legacy_kudu_autostart: Option<bool>,
    pub(crate) theme: ThemeChoice,
    pub(crate) language: Language,
    pub(crate) desktop_overlay_enabled: bool,
    pub(crate) download_notifications_enabled: bool,
    pub(crate) application_tray_enabled: bool,
    pub(crate) application_tray_start_hidden: bool,
    #[cfg(windows)]
    pub(crate) ccleaner_auto_save: bool,
    #[cfg(windows)]
    pub(crate) ccleaner_legacy_migration_acknowledged: bool,
    pub(crate) automatic_update_checks: bool,
    pub(crate) update_channel: UpdateChannel,
    #[serde(deserialize_with = "deserialize_app_store_region")]
    pub(crate) app_store_region: AppStoreRegion,
    pub(crate) last_update_check_epoch_seconds: Option<u64>,
    pub(crate) pi_markdown_theme: Option<String>,
    pub(crate) pi_request_timeout_seconds: Option<u64>,
    pub(crate) pi_no_skills: bool,
    pub(crate) pi_no_prompt_templates: bool,
    pub(crate) pi_no_context_files: bool,
    pub(crate) pi_no_themes: bool,
    pub(crate) pi_system_prompt_override: Option<String>,
    pub(crate) pi_system_prompt: Option<String>,
}

impl Default for UserPreferences {
    fn default() -> Self {
        Self {
            first_run_onboarding_completed: true,
            #[cfg(windows)]
            kudu_autostart_migration_checked: false,
            #[cfg(windows)]
            pending_legacy_kudu_autostart: None,
            theme: ThemeChoice::System,
            language: Language::System,
            desktop_overlay_enabled: false,
            download_notifications_enabled: true,
            application_tray_enabled: false,
            application_tray_start_hidden: false,
            #[cfg(windows)]
            ccleaner_auto_save: true,
            #[cfg(windows)]
            ccleaner_legacy_migration_acknowledged: false,
            automatic_update_checks: true,
            update_channel: UpdateChannel::Stable,
            app_store_region: AppStoreRegion::default(),
            last_update_check_epoch_seconds: None,
            pi_markdown_theme: None,
            pi_request_timeout_seconds: None,
            pi_no_skills: false,
            pi_no_prompt_templates: false,
            pi_no_context_files: false,
            pi_no_themes: false,
            pi_system_prompt_override: None,
            pi_system_prompt: None,
        }
    }
}

impl UserPreferences {
    pub(crate) fn load() -> Result<(Self, Option<String>), String> {
        let path = preferences_path()?;
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                #[cfg(target_os = "macos")]
                let (mut preferences, _) =
                    import_legacy_preferences(Self::default(), true, true, true, true, true)?;
                #[cfg(target_os = "macos")]
                {
                    preferences.first_run_onboarding_completed = false;
                    return Ok(preferences.finish_load(true, &path));
                }
                #[cfg(windows)]
                {
                    let mut preferences = Self::default();
                    preferences.first_run_onboarding_completed = false;
                    let legacy_acknowledged =
                        app_platform_windows::read_legacy_ccleaner_migration_acknowledged()
                            .ok()
                            .flatten()
                            .unwrap_or(false);
                    preferences.ccleaner_legacy_migration_acknowledged = legacy_acknowledged;
                    let imported = matches!(
                        crate::legacy_cleaner_preferences::import_supported(
                            &mut preferences,
                            (true, true, true, true, true, true),
                        ),
                        Ok(true)
                    );
                    let imported_kudu = import_legacy_kudu_preferences(&mut preferences);
                    let kudu_autostart_migration =
                        migrate_legacy_kudu_autostart_preference(&mut preferences);
                    return Ok(preferences.finish_load(
                        imported
                            || imported_kudu
                            || kudu_autostart_migration
                            || legacy_acknowledged,
                        &path,
                    ));
                }
                #[cfg(all(not(target_os = "macos"), not(windows)))]
                {
                    let mut preferences = Self::default();
                    preferences.first_run_onboarding_completed = false;
                    return Ok((preferences, None));
                }
            }
            Err(error) => return Err(format!("Could not inspect UI preferences: {error}")),
        };
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err("UI preferences must be stored in a regular file.".to_owned());
        }
        if metadata.len() > MAX_PREFERENCES_BYTES {
            return Err("UI preferences exceed the 64 KiB safety limit.".to_owned());
        }
        let bytes =
            fs::read(&path).map_err(|error| format!("Could not read UI preferences: {error}"))?;
        let values: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|error| format!("UI preferences are invalid: {error}"))?;
        #[cfg(windows)]
        let missing_legacy_settings = (
            values.get("theme").is_none(),
            values.get("language").is_none(),
            values.get("update_channel").is_none(),
            values.get("application_tray_enabled").is_none(),
            values.get("application_tray_start_hidden").is_none(),
            values.get("ccleaner_auto_save").is_none(),
        );
        #[cfg(windows)]
        let legacy_migration_ack_missing = values
            .get("ccleaner_legacy_migration_acknowledged")
            .is_none();
        #[cfg(target_os = "macos")]
        let missing_legacy_settings = (
            values.get("desktop_overlay_enabled").is_none(),
            values.get("automatic_update_checks").is_none(),
            values.get("update_channel").is_none(),
            values
                .get("app_store_region")
                .and_then(serde_json::Value::as_str)
                .and_then(AppStoreRegion::from_code)
                .is_none(),
            values.get("language").is_none(),
        );
        let preferences: Self = serde_json::from_value(values)
            .map_err(|error| format!("UI preferences are invalid: {error}"))?;
        #[cfg(windows)]
        let (preferences, migrated) = {
            let mut preferences = preferences;
            let imported = matches!(
                crate::legacy_cleaner_preferences::import_supported(
                    &mut preferences,
                    missing_legacy_settings,
                ),
                Ok(true)
            );
            let legacy_acknowledged = if legacy_migration_ack_missing {
                app_platform_windows::read_legacy_ccleaner_migration_acknowledged()
                    .ok()
                    .flatten()
            } else {
                None
            };
            if let Some(acknowledged) = legacy_acknowledged {
                preferences.ccleaner_legacy_migration_acknowledged = acknowledged;
            }
            let kudu_autostart_migration =
                migrate_legacy_kudu_autostart_preference(&mut preferences);
            (
                preferences,
                imported || kudu_autostart_migration || legacy_acknowledged == Some(true),
            )
        };
        #[cfg(target_os = "macos")]
        let (preferences, migrated) = import_legacy_preferences(
            preferences,
            missing_legacy_settings.0,
            missing_legacy_settings.1,
            missing_legacy_settings.2,
            missing_legacy_settings.3,
            missing_legacy_settings.4,
        )?;
        #[cfg(not(any(windows, target_os = "macos")))]
        let migrated = false;
        Ok(preferences.finish_load(migrated, &path))
    }

    fn finish_load(mut self, migrated: bool, path: &Path) -> (Self, Option<String>) {
        let language = self.language.user_selectable();
        let changed = migrated || language != self.language;
        self.language = language;
        let warning = if changed {
            self.save_to(path).err()
        } else {
            None
        };
        (self, warning)
    }

    pub(crate) fn save(&self) -> Result<(), String> {
        self.save_to(&preferences_path()?)
    }

    fn save_to(&self, path: &Path) -> Result<(), String> {
        let parent = path
            .parent()
            .ok_or_else(|| "The UI preferences directory is unavailable.".to_owned())?;
        fs::create_dir_all(parent)
            .map_err(|error| format!("Could not create UI preferences directory: {error}"))?;
        validate_directory(parent)?;
        if let Ok(metadata) = fs::symlink_metadata(&path) {
            if metadata.file_type().is_symlink() || !metadata.is_file() {
                return Err("UI preferences destination is not a regular file.".to_owned());
            }
        }
        let bytes = serde_json::to_vec(&self)
            .map_err(|error| format!("Could not encode UI preferences: {error}"))?;
        if bytes.len() as u64 > MAX_PREFERENCES_BYTES {
            return Err("UI preferences exceed the 64 KiB safety limit.".to_owned());
        }
        let mut temporary = Builder::new()
            .prefix(".ui-preferences-")
            .tempfile_in(parent)
            .map_err(|error| format!("Could not create UI preferences state: {error}"))?;
        temporary
            .write_all(&bytes)
            .and_then(|()| temporary.as_file().sync_all())
            .map_err(|error| format!("Could not write UI preferences: {error}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            temporary
                .as_file()
                .set_permissions(fs::Permissions::from_mode(0o600))
                .map_err(|error| format!("Could not secure UI preferences: {error}"))?;
        }
        temporary
            .persist(&path)
            .map_err(|error| format!("Could not replace UI preferences: {}", error.error))?;
        Ok(())
    }
}

#[cfg(windows)]
fn import_legacy_kudu_preferences(preferences: &mut UserPreferences) -> bool {
    use app_core::kudu_config::KuduSettingsProvider;

    let Ok(Some(config)) = app_platform_windows::WindowsKuduSettingsStore.read_config() else {
        return false;
    };
    let imported = true;
    preferences.first_run_onboarding_completed = config
        .get("onboardingComplete")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    preferences.kudu_autostart_migration_checked = false;
    if let Some(settings) = config.get("settings") {
        if let Some(language) = settings
            .get("language")
            .and_then(serde_json::Value::as_str)
            .and_then(|value| match value {
                "zh-CN" | "zh-Hans" => Some(Language::SimplifiedChinese),
                "zh-TW" | "zh-Hant" => Some(Language::TraditionalChinese),
                _ => Language::from_legacy_identifier(value),
            })
        {
            preferences.language = language.user_selectable();
        }
        if let Some(enabled) = settings
            .get("minimizeToTray")
            .and_then(serde_json::Value::as_bool)
        {
            preferences.application_tray_enabled = enabled;
        }
    }
    imported
}

#[cfg(windows)]
fn migrate_legacy_kudu_autostart_preference(preferences: &mut UserPreferences) -> bool {
    use app_core::kudu_config::KuduSettingsProvider;

    if preferences.kudu_autostart_migration_checked {
        return false;
    }
    let Ok(config) = app_platform_windows::WindowsKuduSettingsStore.read_config() else {
        return false;
    };

    preferences.kudu_autostart_migration_checked = true;
    if preferences.first_run_onboarding_completed
        && config
            .as_ref()
            .and_then(|config| config.get("onboardingComplete"))
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    {
        preferences.pending_legacy_kudu_autostart = config
            .as_ref()
            .and_then(|config| config.get("settings"))
            .and_then(|settings| settings.get("runAtStartup"))
            .and_then(serde_json::Value::as_bool);
    }
    true
}

#[cfg(target_os = "macos")]
fn import_legacy_preferences(
    mut preferences: UserPreferences,
    import_overlay: bool,
    import_automatic_checks: bool,
    import_channel: bool,
    import_store_region: bool,
    import_language: bool,
) -> Result<(UserPreferences, bool), String> {
    let (overlay, automatic_checks, update_channel, store_region, language) =
        load_legacy_preferences(
            import_overlay,
            import_automatic_checks,
            import_channel,
            import_store_region,
            import_language,
        )?;
    let mut imported = false;
    if import_overlay {
        if let Some(enabled) = overlay {
            preferences.desktop_overlay_enabled = enabled;
            imported = true;
        }
    }
    if import_automatic_checks {
        if let Some(enabled) = automatic_checks {
            preferences.automatic_update_checks = enabled;
            imported = true;
        }
    }
    if import_channel {
        if let Some(channel) = update_channel {
            preferences.update_channel = channel;
            imported = true;
        }
    }
    if import_store_region {
        if let Some(region) = store_region {
            preferences.app_store_region = region;
            imported = true;
        }
    }
    if import_language {
        if let Some(language) = language {
            preferences.language = language;
            imported = true;
        }
    }
    let supported_language = preferences.language.user_selectable();
    if supported_language != preferences.language {
        preferences.language = supported_language;
        imported = true;
    }
    Ok((preferences, imported))
}

#[cfg(target_os = "macos")]
fn load_legacy_preferences(
    import_overlay: bool,
    import_automatic_checks: bool,
    import_channel: bool,
    import_store_region: bool,
    import_language: bool,
) -> Result<
    (
        Option<bool>,
        Option<bool>,
        Option<UpdateChannel>,
        Option<AppStoreRegion>,
        Option<Language>,
    ),
    String,
> {
    if !import_overlay
        && !import_automatic_checks
        && !import_channel
        && !import_store_region
        && !import_language
    {
        return Ok((None, None, None, None, None));
    }
    use core_foundation::base::TCFType;
    use core_foundation::boolean::CFBoolean;
    use core_foundation::string::CFString;
    use core_foundation_sys::preferences::CFPreferencesAppSynchronize;

    const DOMAIN: &str = "com.yumore.OSXUtility";
    let domain = CFString::new(DOMAIN);
    unsafe {
        CFPreferencesAppSynchronize(domain.as_concrete_TypeRef());
    }
    let overlay = if import_overlay {
        copy_legacy_value("BeagleX.desktopOverlayEnabled", &domain)
            .map(|value| {
                value
                    .downcast::<CFBoolean>()
                    .map(bool::from)
                    .ok_or("Previous desktop overlay preference is not a Boolean.")
            })
            .transpose()?
    } else {
        None
    };
    let automatic_checks = if import_automatic_checks {
        copy_legacy_value("SUEnableAutomaticChecks", &domain)
            .and_then(|value| value.downcast::<CFBoolean>())
            .map(bool::from)
    } else {
        None
    };
    let channel = if import_channel {
        copy_legacy_value("OSXUtility.updateChannel", &domain)
            .and_then(|value| value.downcast::<CFString>())
            .and_then(|value| match value.to_string().as_str() {
                "stable" => Some(UpdateChannel::Stable),
                "beta" => Some(UpdateChannel::Beta),
                "nightly" => Some(UpdateChannel::Nightly),
                _ => None,
            })
    } else {
        None
    };
    let store_region = if import_store_region {
        copy_legacy_value("applicationUpdateStoreRegion", &domain)
            .and_then(|value| value.downcast::<CFString>())
            .and_then(|value| AppStoreRegion::from_code(&value.to_string()))
    } else {
        None
    };
    let language = if import_language {
        copy_legacy_value("applicationLanguage", &domain)
            .and_then(|value| value.downcast::<CFString>())
            .and_then(|value| Language::from_legacy_identifier(&value.to_string()))
    } else {
        None
    };
    Ok((overlay, automatic_checks, channel, store_region, language))
}

#[cfg(target_os = "macos")]
fn copy_legacy_value(
    key: &str,
    domain: &core_foundation::string::CFString,
) -> Option<core_foundation::base::CFType> {
    use core_foundation::base::{CFType, TCFType};
    use core_foundation::string::CFString;
    use core_foundation_sys::preferences::CFPreferencesCopyAppValue;

    let key = CFString::new(key);
    let value = unsafe {
        CFPreferencesCopyAppValue(key.as_concrete_TypeRef(), domain.as_concrete_TypeRef())
    };
    (!value.is_null()).then(|| unsafe { CFType::wrap_under_create_rule(value) })
}

pub(super) fn preferences_path() -> Result<PathBuf, String> {
    #[cfg(target_os = "macos")]
    {
        return Ok(
            home_directory()?.join("Library/Application Support/OSXUtility/ui-preferences.json")
        );
    }
    #[cfg(target_os = "windows")]
    {
        let root = std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("LOCALAPPDATA"))
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or("The user config directory is unavailable.")?;
        return Ok(root.join("OSXUtility/ui-preferences.json"));
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(path) = std::env::var_os("XDG_CONFIG_HOME") {
            let path = PathBuf::from(path);
            if path.is_absolute() {
                return Ok(path.join("osxutility/ui-preferences.json"));
            }
        }
        return Ok(home_directory()?.join(".config/osxutility/ui-preferences.json"));
    }
    #[allow(unreachable_code)]
    Err("UI preferences are unavailable on this platform.".to_owned())
}

fn home_directory() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| "The current user's home directory is unavailable.".to_owned())
}

pub(crate) fn validate_directory(path: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Could not inspect UI preferences directory: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err("UI preferences directory is not a regular directory.".to_owned());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("Could not secure UI preferences directory: {error}"))?;
    }
    Ok(())
}

#[test]
fn failed_migration_keeps_values_and_can_be_retried() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.json");
    std::fs::create_dir(&path).unwrap();
    let original = UserPreferences {
        update_channel: UpdateChannel::Beta,
        ..Default::default()
    };
    let (loaded, warning) = original.clone().finish_load(true, &path);
    assert!(warning.is_some());
    assert_eq!(loaded.update_channel, original.update_channel);
    std::fs::remove_dir(&path).unwrap();
    loaded.save_to(&path).unwrap();
    let saved: UserPreferences = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(saved, loaded);
}
