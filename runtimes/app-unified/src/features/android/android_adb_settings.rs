use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

const SETTINGS_SCHEMA_VERSION: u32 = 1;
const MAX_SETTINGS_BYTES: usize = 64 * 1024;
const MAX_ADB_PATH_BYTES: usize = 32 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct AndroidAdbSettings {
    schema_version: u32,
    user_configured_adb_path: Option<String>,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct AndroidAdbSettingsStore;

impl AndroidAdbSettingsStore {
    pub(crate) fn load(&self) -> Result<Option<PathBuf>, String> {
        let path = settings_file()?;
        ensure_path_safe(&path)?;
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err("android_error_adb_settings_read".to_owned()),
        };
        if !metadata.file_type().is_file() || metadata.len() > MAX_SETTINGS_BYTES as u64 {
            return Err("android_error_adb_settings_invalid".to_owned());
        }
        let bytes =
            std::fs::read(&path).map_err(|_| "android_error_adb_settings_read".to_owned())?;
        let settings: AndroidAdbSettings = serde_json::from_slice(&bytes)
            .map_err(|_| "android_error_adb_settings_invalid".to_owned())?;
        if settings.schema_version != SETTINGS_SCHEMA_VERSION {
            return Err("android_error_adb_settings_version".to_owned());
        }
        settings
            .user_configured_adb_path
            .map(|value| {
                let path = PathBuf::from(value);
                validate_adb_path_shape(&path)?;
                Ok(path)
            })
            .transpose()
    }

    pub(crate) fn save(&self, adb_path: &Path) -> Result<(), String> {
        validate_adb_path_shape(adb_path)?;
        let path = settings_file()?;
        ensure_path_safe(&path)?;
        let parent = path
            .parent()
            .ok_or_else(|| "android_error_adb_settings_path".to_owned())?;
        std::fs::create_dir_all(parent)
            .map_err(|_| "android_error_adb_settings_write".to_owned())?;
        set_private_directory(parent)?;
        ensure_path_safe(&path)?;

        let settings = AndroidAdbSettings {
            schema_version: SETTINGS_SCHEMA_VERSION,
            user_configured_adb_path: Some(adb_path.to_string_lossy().into_owned()),
        };
        let bytes = serde_json::to_vec_pretty(&settings)
            .map_err(|_| "android_error_adb_settings_write".to_owned())?;
        if bytes.len() > MAX_SETTINGS_BYTES {
            return Err("android_error_adb_settings_invalid".to_owned());
        }
        let stage = parent.join(format!(
            ".adb-settings-{}.tmp",
            app_core::operation_id::OperationId::new()
        ));
        ensure_path_safe(&stage)?;
        write_new_file(&stage, &bytes)?;
        let result = ensure_path_safe(&path).and_then(|()| {
            std::fs::rename(&stage, &path)
                .map_err(|_| "android_error_adb_settings_write".to_owned())?;
            ensure_path_safe(&path)
        });
        if result.is_err() {
            let _ = std::fs::remove_file(&stage);
        }
        result
    }

    pub(crate) fn clear(&self) -> Result<(), String> {
        let path = settings_file()?;
        ensure_path_safe(&path)?;
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err("android_error_adb_settings_write".to_owned()),
        }
    }
}

fn settings_file() -> Result<PathBuf, String> {
    #[cfg(target_os = "macos")]
    let base = home_directory()?
        .join("Library")
        .join("Application Support")
        .join("OSXUtility");
    #[cfg(target_os = "linux")]
    let base = match std::env::var_os("XDG_CONFIG_HOME").filter(|value| !value.is_empty()) {
        Some(value) => PathBuf::from(value),
        None => home_directory()?.join(".config"),
    }
    .join("OSXUtility");
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    return Err("android_error_adb_settings_path".to_owned());

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let path = base.join("Android").join("adb-settings.json");
        if !path.is_absolute()
            || path
                .components()
                .any(|component| matches!(component, Component::CurDir | Component::ParentDir))
        {
            return Err("android_error_adb_settings_path".to_owned());
        }
        Ok(path)
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn home_directory() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "android_error_adb_settings_path".to_owned())?;
    if !home.is_absolute()
        || home
            .components()
            .any(|component| matches!(component, Component::CurDir | Component::ParentDir))
    {
        return Err("android_error_adb_settings_path".to_owned());
    }
    Ok(home)
}

fn validate_adb_path_shape(path: &Path) -> Result<(), String> {
    let value = path.as_os_str().to_string_lossy();
    if !path.is_absolute()
        || value.len() > MAX_ADB_PATH_BYTES
        || value.chars().any(char::is_control)
        || !path.file_name().is_some_and(|name| name == "adb")
    {
        return Err("android_error_adb_settings_invalid".to_owned());
    }
    Ok(())
}

fn ensure_path_safe(path: &Path) -> Result<(), String> {
    let mut current = Some(path);
    while let Some(ancestor) = current {
        match std::fs::symlink_metadata(ancestor) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err("android_error_adb_settings_path".to_owned());
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err("android_error_adb_settings_path".to_owned()),
        }
        current = ancestor.parent();
    }
    Ok(())
}

fn set_private_directory(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
            .map_err(|_| "android_error_adb_settings_write".to_owned())?;
    }
    Ok(())
}

fn write_new_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    ensure_path_safe(path)?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|_| "android_error_adb_settings_write".to_owned())?;
    let result = file
        .write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|_| "android_error_adb_settings_write".to_owned());
    if result.is_err() {
        drop(file);
        let _ = std::fs::remove_file(path);
    }
    result
}
