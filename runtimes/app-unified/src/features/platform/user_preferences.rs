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

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct UserPreferences {
    pub(crate) theme: ThemeChoice,
    pub(crate) language: Language,
    pub(crate) desktop_overlay_enabled: bool,
    pub(crate) download_notifications_enabled: bool,
    pub(crate) automatic_update_checks: bool,
    pub(crate) update_channel: UpdateChannel,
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
            theme: ThemeChoice::System,
            language: Language::detect(),
            desktop_overlay_enabled: false,
            download_notifications_enabled: true,
            automatic_update_checks: true,
            update_channel: UpdateChannel::Stable,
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
    pub(crate) fn load() -> Result<Self, String> {
        let path = preferences_path()?;
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                #[cfg(target_os = "macos")]
                return Ok(import_legacy_preferences(Self::default(), true, true, true)?);
                #[cfg(not(target_os = "macos"))]
                return Ok(Self::default());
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
        #[cfg(target_os = "macos")]
        let missing_legacy_settings = (
            values.get("desktop_overlay_enabled").is_none(),
            values.get("automatic_update_checks").is_none(),
            values.get("update_channel").is_none(),
        );
        let preferences = serde_json::from_value(values)
            .map_err(|error| format!("UI preferences are invalid: {error}"))?;
        #[cfg(target_os = "macos")]
        let preferences = import_legacy_preferences(
            preferences,
            missing_legacy_settings.0,
            missing_legacy_settings.1,
            missing_legacy_settings.2,
        )?;
        Ok(preferences)
    }

    pub(crate) fn save(&self) -> Result<(), String> {
        let path = preferences_path()?;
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

#[cfg(target_os = "macos")]
fn import_legacy_preferences(
    mut preferences: UserPreferences,
    import_overlay: bool,
    import_automatic_checks: bool,
    import_channel: bool,
) -> Result<UserPreferences, String> {
    let (overlay, automatic_checks, channel) = load_legacy_preferences(
        import_overlay,
        import_automatic_checks,
        import_channel,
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
        if let Some(channel) = channel {
            preferences.update_channel = channel;
            imported = true;
        }
    }
    if imported {
        let _ = preferences.save();
    }
    Ok(preferences)
}

#[cfg(target_os = "macos")]
fn load_legacy_preferences(
    import_overlay: bool,
    import_automatic_checks: bool,
    import_channel: bool,
) -> Result<(Option<bool>, Option<bool>, Option<UpdateChannel>), String> {
    if !import_overlay && !import_automatic_checks && !import_channel {
        return Ok((None, None, None));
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
    Ok((overlay, automatic_checks, channel))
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

fn validate_directory(path: &Path) -> Result<(), String> {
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
