use crate::language::Language;
use crate::theme_choice::ThemeChoice;
use crate::user_preferences::{UpdateChannel, UserPreferences};
use serde_json::Value;

pub(crate) fn import_supported(
    preferences: &mut UserPreferences,
    missing: (bool, bool, bool, bool, bool, bool),
) -> Result<bool, String> {
    let Some(settings) = load_legacy_settings()? else {
        return Ok(false);
    };
    let mut imported = false;

    if missing.0 {
        if let Some(value) = settings.get("theme_mode") {
            let mode = value
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            preferences.theme = match mode.as_str() {
                "light" => ThemeChoice::Light,
                "dark" => ThemeChoice::Dark,
                _ => ThemeChoice::System,
            };
            imported = true;
        }
    }
    if missing.1 {
        if let Some(value) = settings.get("language_mode") {
            let mode = value
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
                .replace('-', "_");
            preferences.language = match mode.as_str() {
                "zh_cn" => Language::SimplifiedChinese,
                "en_us" => Language::English,
                _ => Language::System,
            };
            imported = true;
        }
    }
    if missing.2 {
        if let Some(value) = settings.get("update_channel") {
            preferences.update_channel = match value.as_str().unwrap_or_default().trim() {
                "beta" => UpdateChannel::Beta,
                _ => UpdateChannel::Stable,
            };
            imported = true;
        }
    }
    if missing.3 {
        if let Some(value) = settings.get("tray_enabled").and_then(Value::as_bool) {
            preferences.application_tray_enabled = value;
            imported = true;
        }
    }
    if missing.4 {
        if let Some(value) = settings.get("tray_start_hidden").and_then(Value::as_bool) {
            preferences.application_tray_start_hidden = value;
            imported = true;
        }
    }
    #[cfg(windows)]
    if missing.5 {
        if let Some(value) = settings.get("auto_save").and_then(Value::as_bool) {
            preferences.ccleaner_auto_save = value;
            imported = true;
        }
    }

    Ok(imported)
}

#[cfg(windows)]
fn load_legacy_settings() -> Result<Option<Value>, String> {
    let Some(bytes) = app_platform_windows::read_legacy_ccleaner_config_file(
        app_platform_windows::LegacyCcleanerConfigFile::GlobalSettings,
    )
    .map_err(|error| error.to_string())?
    else {
        return Ok(None);
    };
    let settings: Value = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Legacy Cleaner Plus settings are invalid: {error}"))?;
    if !settings.is_object() {
        return Err("Legacy Cleaner Plus settings must be a JSON object.".to_owned());
    }
    Ok(Some(settings))
}

#[cfg(not(windows))]
fn load_legacy_settings() -> Result<Option<Value>, String> {
    Ok(None)
}
