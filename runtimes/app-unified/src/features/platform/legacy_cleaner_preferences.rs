use crate::language::Language;
use crate::theme_choice::ThemeChoice;
use crate::user_preferences::{UpdateChannel, UserPreferences};
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const LOCATOR_FILE_NAME: &str = "cdisk_cleaner_bootstrap.json";
const LEGACY_SETTINGS_FILE_NAME: &str = "cdisk_cleaner_global_settings.json";
const MAX_LOCATOR_BYTES: u64 = 16 * 1024;
const MAX_LEGACY_SETTINGS_BYTES: u64 = 64 * 1024;

pub(crate) fn import_supported(
    preferences: &mut UserPreferences,
    missing: (bool, bool, bool, bool, bool),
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

    Ok(imported)
}

fn load_legacy_settings() -> Result<Option<Value>, String> {
    for directory in legacy_config_directories() {
        let path = directory.join(LEGACY_SETTINGS_FILE_NAME);
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(format!(
                    "Could not inspect legacy Cleaner Plus settings: {error}"
                ));
            }
        };
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err("Legacy Cleaner Plus settings must be a regular file.".to_owned());
        }
        if metadata.len() > MAX_LEGACY_SETTINGS_BYTES {
            return Err("Legacy Cleaner Plus settings exceed the 64 KiB limit.".to_owned());
        }
        let mut bytes = Vec::new();
        fs::File::open(&path)
            .and_then(|file| {
                file.take(MAX_LEGACY_SETTINGS_BYTES + 1)
                    .read_to_end(&mut bytes)
            })
            .map_err(|error| format!("Could not read legacy Cleaner Plus settings: {error}"))?;
        if bytes.len() as u64 > MAX_LEGACY_SETTINGS_BYTES {
            return Err("Legacy Cleaner Plus settings exceed the 64 KiB limit.".to_owned());
        }
        let settings: Value = serde_json::from_slice(&bytes)
            .map_err(|error| format!("Legacy Cleaner Plus settings are invalid: {error}"))?;
        if !settings.is_object() {
            return Err("Legacy Cleaner Plus settings must be a JSON object.".to_owned());
        }
        return Ok(Some(settings));
    }
    Ok(None)
}

fn legacy_config_directories() -> Vec<PathBuf> {
    let executable_directory = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf));
    let mut directories = Vec::new();
    if let Some(executable_directory) = &executable_directory {
        if let Some(directory) = legacy_locator_directory(executable_directory) {
            directories.push(directory);
        }
        directories.push(executable_directory.join("configs"));
    }
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
    {
        directories.push(local_app_data.join("C Cleaner Plus").join("configs"));
        directories.push(local_app_data);
    }
    directories.dedup();
    directories
}

fn legacy_locator_directory(executable_directory: &Path) -> Option<PathBuf> {
    let path = executable_directory.join(LOCATOR_FILE_NAME);
    let metadata = fs::symlink_metadata(&path).ok()?;
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || metadata.len() > MAX_LOCATOR_BYTES
    {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(MAX_LOCATOR_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_LOCATOR_BYTES {
        return None;
    }
    let locator: Value = serde_json::from_slice(&bytes).ok()?;
    let configured = locator.get("config_dir")?.as_str()?.trim();
    if configured.is_empty() {
        return None;
    }
    let expanded = expand_environment_variables(configured)?;
    let path = PathBuf::from(expanded);
    Some(if path.is_absolute() {
        path
    } else {
        executable_directory.join(path)
    })
}

fn expand_environment_variables(value: &str) -> Option<String> {
    let mut expanded = String::with_capacity(value.len());
    let mut remaining = value;
    while let Some(start) = remaining.find('%') {
        expanded.push_str(&remaining[..start]);
        let after_start = &remaining[start + 1..];
        let end = after_start.find('%')?;
        let name = &after_start[..end];
        if name.is_empty() {
            return None;
        }
        expanded.push_str(&std::env::var(name).ok()?);
        remaining = &after_start[end + 1..];
    }
    expanded.push_str(remaining);
    Some(expanded)
}
