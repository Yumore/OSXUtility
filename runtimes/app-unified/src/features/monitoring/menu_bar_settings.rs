use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use tempfile::Builder;

const MAX_SETTINGS_BYTES: u64 = 8 * 1024;
pub(super) const METRICS: &[(&str, &str, bool)] = &[
    ("cpu", "CPU Usage", true),
    ("gpu", "GPU Usage", true),
    ("memory", "Memory Usage", true),
    ("storage", "Disk Usage", true),
    ("sensor", "Temperature Sensors", true),
    ("fan", "Fan Speed", true),
    ("network", "Network Speed", true),
];

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MenuBarSettings {
    pub(super) enabled: bool,
    pub(super) metrics: BTreeSet<String>,
}

impl Default for MenuBarSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            metrics: ["cpu", "memory", "storage", "network"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
        }
    }
}

impl MenuBarSettings {
    pub(super) fn has_supported_metric(&self) -> bool {
        METRICS
            .iter()
            .any(|(key, _, supported)| *supported && self.metrics.contains(*key))
    }

    pub(super) fn needs_accelerator_sample(&self) -> bool {
        ["gpu", "sensor", "fan"]
            .iter()
            .any(|metric| self.metrics.contains(*metric))
    }
}

pub(super) fn load() -> Result<(MenuBarSettings, Option<String>), String> {
    let path = settings_path()?;
    match fs::symlink_metadata(&path) {
        Ok(metadata) => {
            validate_file_metadata(&metadata)?;
            let bytes = fs::read(&path)
                .map_err(|error| format!("Could not read menu bar settings: {error}"))?;
            if bytes.len() as u64 > MAX_SETTINGS_BYTES {
                return Err("Menu bar settings exceed 8 KiB.".to_owned());
            }
            let settings: MenuBarSettings = serde_json::from_slice(&bytes)
                .map_err(|error| format!("Menu bar settings are invalid: {error}"))?;
            validate(&settings)?;
            Ok((settings, None))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let Some(settings) = load_legacy_preferences()? else {
                return Ok((MenuBarSettings::default(), None));
            };
            let notice = match save(&settings) {
                Ok(()) => "Imported menu bar preferences from the previous macOS app.".to_owned(),
                Err(error) => format!(
                    "Loaded previous menu bar preferences, but could not save the Rust copy: {error}"
                ),
            };
            Ok((settings, Some(notice)))
        }
        Err(error) => Err(format!("Could not inspect menu bar settings: {error}")),
    }
}

pub(super) fn save(settings: &MenuBarSettings) -> Result<(), String> {
    validate(settings)?;
    let path = settings_path()?;
    let parent = path
        .parent()
        .ok_or_else(|| "Menu bar settings directory is unavailable.".to_owned())?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create menu bar settings directory: {error}"))?;
    validate_directory(parent)?;
    let bytes = serde_json::to_vec(settings)
        .map_err(|error| format!("Could not encode menu bar settings: {error}"))?;
    if bytes.len() as u64 > MAX_SETTINGS_BYTES {
        return Err("Menu bar settings exceed 8 KiB.".to_owned());
    }
    let mut temporary = Builder::new()
        .prefix(".menu-bar-settings-")
        .tempfile_in(parent)
        .map_err(|error| format!("Could not create menu bar settings state: {error}"))?;
    temporary
        .write_all(&bytes)
        .and_then(|()| temporary.as_file().sync_all())
        .map_err(|error| format!("Could not write menu bar settings state: {error}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        temporary
            .as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|error| format!("Could not secure menu bar settings state: {error}"))?;
    }
    temporary
        .persist(&path)
        .map_err(|error| format!("Could not replace menu bar settings state: {}", error.error))?;
    #[cfg(target_os = "macos")]
    crate::operation_log::record(&format!(
        "[Settings] Menu bar monitoring {} with metrics: {}",
        if settings.enabled {
            "enabled"
        } else {
            "disabled"
        },
        settings
            .metrics
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join(", ")
    ));
    Ok(())
}

fn validate(settings: &MenuBarSettings) -> Result<(), String> {
    if settings.metrics.len() > METRICS.len()
        || settings
            .metrics
            .iter()
            .any(|metric| !METRICS.iter().any(|(key, _, _)| key == metric))
    {
        return Err("Menu bar settings contain an unknown metric.".to_owned());
    }
    Ok(())
}

fn settings_path() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or("The current user's home directory is unavailable.")?
        .canonicalize()
        .map_err(|error| format!("Could not resolve the current user's home directory: {error}"))?;
    Ok(home.join("Library/Application Support/OSXUtility/menu-bar-monitoring.json"))
}

fn validate_file_metadata(metadata: &fs::Metadata) -> Result<(), String> {
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || metadata.len() > MAX_SETTINGS_BYTES
    {
        return Err("Menu bar settings are not a bounded regular file.".to_owned());
    }
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    #[cfg(unix)]
    if metadata.uid() != current_uid()? {
        return Err("Menu bar settings are owned by another account.".to_owned());
    }
    Ok(())
}

fn validate_directory(path: &std::path::Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Could not inspect menu bar settings directory: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err("Menu bar settings directory is not a regular directory.".to_owned());
    }
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("Could not resolve menu bar settings directory: {error}"))?;
    let expected_parent = path
        .parent()
        .ok_or_else(|| "Menu bar settings directory has no parent.".to_owned())?
        .canonicalize()
        .map_err(|error| format!("Could not resolve application support directory: {error}"))?;
    if canonical.parent() != Some(expected_parent.as_path()) {
        return Err("Menu bar settings directory resolved unexpectedly.".to_owned());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        if metadata.uid() != current_uid()? {
            return Err("Menu bar settings directory is owned by another account.".to_owned());
        }
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("Could not secure menu bar settings directory: {error}"))?;
    }
    Ok(())
}

#[cfg(unix)]
fn current_uid() -> Result<u32, String> {
    use std::os::unix::fs::MetadataExt;
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or("The current user's home directory is unavailable.")?
        .canonicalize()
        .map_err(|error| format!("Could not resolve the current user's home directory: {error}"))?;
    fs::metadata(home)
        .map(|metadata| metadata.uid())
        .map_err(|error| format!("Could not determine the current user's ID: {error}"))
}

#[cfg(target_os = "macos")]
fn load_legacy_preferences() -> Result<Option<MenuBarSettings>, String> {
    use core_foundation::array::CFArray;
    use core_foundation::base::{CFType, TCFType, TCFTypeRef};
    use core_foundation::boolean::CFBoolean;
    use core_foundation::string::CFString;
    use core_foundation_sys::preferences::CFPreferencesAppSynchronize;

    const DOMAIN: &str = "com.yumore.OSXUtility";
    let domain = CFString::new(DOMAIN);
    unsafe {
        CFPreferencesAppSynchronize(domain.as_concrete_TypeRef());
    }

    let enabled_value = copy_legacy_value("menuBarMonitoringEnabled", &domain)?;
    let metrics_value = copy_legacy_value("menuBarMonitoringMetrics", &domain)?;
    if enabled_value.is_none() && metrics_value.is_none() {
        return Ok(None);
    }
    let mut settings = MenuBarSettings::default();
    if let Some(value) = enabled_value {
        settings.enabled = value
            .downcast::<CFBoolean>()
            .map(bool::from)
            .ok_or("Previous menu bar enabled preference is not a Boolean.")?;
    }
    if let Some(value) = metrics_value {
        let array = value
            .downcast::<CFArray>()
            .ok_or("Previous menu bar metrics preference is not an array.")?;
        if array.len() < 0 || array.len() as usize > METRICS.len() {
            return Err("Previous menu bar metrics preference is invalid.".to_owned());
        }
        settings.metrics.clear();
        for pointer in array.get_values(core_foundation::base::CFRange {
            location: 0,
            length: array.len(),
        }) {
            let value = unsafe {
                CFType::wrap_under_get_rule(core_foundation::base::CFTypeRef::from_void_ptr(
                    pointer,
                ))
            };
            let metric = value
                .downcast::<CFString>()
                .ok_or("Previous menu bar metrics contain a non-string value.")?
                .to_string();
            if METRICS.iter().any(|(key, _, _)| *key == metric) {
                settings.metrics.insert(metric);
            }
        }
    }
    validate(&settings)?;
    Ok(Some(settings))
}

#[cfg(not(target_os = "macos"))]
fn load_legacy_preferences() -> Result<Option<MenuBarSettings>, String> {
    Ok(None)
}

#[cfg(target_os = "macos")]
fn copy_legacy_value(
    key: &str,
    domain: &core_foundation::string::CFString,
) -> Result<Option<core_foundation::base::CFType>, String> {
    use core_foundation::base::{CFType, TCFType};
    use core_foundation::string::CFString;
    use core_foundation_sys::preferences::CFPreferencesCopyAppValue;

    let key = CFString::new(key);
    let value = unsafe {
        CFPreferencesCopyAppValue(key.as_concrete_TypeRef(), domain.as_concrete_TypeRef())
    };
    if value.is_null() {
        Ok(None)
    } else {
        Ok(Some(unsafe { CFType::wrap_under_create_rule(value) }))
    }
}
