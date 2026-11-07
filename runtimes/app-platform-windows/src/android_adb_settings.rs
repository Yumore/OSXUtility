use app_core::error::AppError;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const SETTINGS_SCHEMA_VERSION: u32 = 1;
const MAX_SETTINGS_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct AndroidAdbSettings {
    schema_version: u32,
    user_configured_adb_path: Option<String>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsAndroidAdbSettingsStore;

impl WindowsAndroidAdbSettingsStore {
    /// Reads the optional machine-local ADB override. The path is never uploaded or logged.
    pub fn load(&self) -> Result<Option<PathBuf>, AppError> {
        let path = settings_file()?;
        ensure_path_safe(&path)?;
        let metadata = match std::fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(AppError::new("读取本机 Android ADB 配置失败。")),
        };
        if !metadata.file_type().is_file() || metadata.len() > MAX_SETTINGS_BYTES as u64 {
            return Err(AppError::new("本机 Android ADB 配置文件无效。"));
        }
        let bytes =
            std::fs::read(&path).map_err(|_| AppError::new("读取本机 Android ADB 配置失败。"))?;
        let settings: AndroidAdbSettings = serde_json::from_slice(&bytes)
            .map_err(|_| AppError::new("本机 Android ADB 配置格式无效。"))?;
        if settings.schema_version != SETTINGS_SCHEMA_VERSION {
            return Err(AppError::new("本机 Android ADB 配置版本不受支持。"));
        }
        settings
            .user_configured_adb_path
            .map(|value| {
                let path = PathBuf::from(value);
                validate_configured_path(&path)?;
                Ok(path)
            })
            .transpose()
    }

    /// Atomically saves a validated absolute adb.exe path in the current user's LocalAppData.
    pub fn save(&self, adb_path: &Path) -> Result<(), AppError> {
        validate_configured_path(adb_path)?;
        let path = settings_file()?;
        ensure_path_safe(&path)?;
        let parent = path
            .parent()
            .ok_or_else(|| AppError::new("本机 Android ADB 配置路径无效。"))?;
        std::fs::create_dir_all(parent)
            .map_err(|_| AppError::new("创建本机 Android ADB 配置目录失败。"))?;
        ensure_path_safe(&path)?;

        let settings = AndroidAdbSettings {
            schema_version: SETTINGS_SCHEMA_VERSION,
            user_configured_adb_path: Some(adb_path.to_string_lossy().into_owned()),
        };
        let bytes = serde_json::to_vec_pretty(&settings)
            .map_err(|_| AppError::new("编码本机 Android ADB 配置失败。"))?;
        if bytes.len() > MAX_SETTINGS_BYTES {
            return Err(AppError::new("本机 Android ADB 配置超过大小限制。"));
        }

        let stage = parent.join(format!(
            ".adb-settings-{}.tmp",
            app_core::operation_id::OperationId::new()
        ));
        ensure_path_safe(&stage)?;
        write_new_file(&stage, &bytes)?;
        let result = ensure_path_safe(&path).and_then(|()| {
            std::fs::rename(&stage, &path)
                .map_err(|_| AppError::new("更新本机 Android ADB 配置失败。"))?;
            ensure_path_safe(&path)
        });
        if result.is_err() {
            let _ = std::fs::remove_file(&stage);
        }
        result
    }

    /// Removes the local override so normal candidate discovery resumes.
    pub fn clear(&self) -> Result<(), AppError> {
        let path = settings_file()?;
        ensure_path_safe(&path)?;
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(AppError::new("清除本机 Android ADB 配置失败。")),
        }
    }
}

fn settings_file() -> Result<PathBuf, AppError> {
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| AppError::new("未设置 LOCALAPPDATA，无法保存 Android ADB 配置。"))?;
    let path = PathBuf::from(local_app_data)
        .join("AntiDefender")
        .join("Android")
        .join("adb-settings.json");
    if !path.is_absolute() {
        return Err(AppError::new("Android ADB 配置路径必须是绝对路径。"));
    }
    Ok(path)
}

fn validate_configured_path(path: &Path) -> Result<(), AppError> {
    let value = path.as_os_str().to_string_lossy();
    if !path.is_absolute()
        || value.len() > 32 * 1024
        || value.chars().any(char::is_control)
        || !path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("adb.exe"))
    {
        return Err(AppError::new("ADB 配置必须是 adb.exe 的绝对路径。"));
    }
    Ok(())
}

fn write_new_file(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    use std::io::Write;
    ensure_path_safe(path)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| AppError::new("创建本机 Android ADB 配置暂存文件失败。"))?;
    let result = file
        .write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|_| AppError::new("写入本机 Android ADB 配置失败。"));
    if result.is_err() {
        drop(file);
        let _ = std::fs::remove_file(path);
    }
    result
}

fn ensure_path_safe(path: &Path) -> Result<(), AppError> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT,
        };
        let mut current = Some(path);
        while let Some(ancestor) = current {
            let wide = ancestor
                .as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>();
            let attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
            if attributes == u32::MAX {
                let error = std::io::Error::last_os_error();
                if matches!(
                    error.raw_os_error(),
                    Some(code)
                        if code == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND.0 as i32
                            || code == windows::Win32::Foundation::ERROR_PATH_NOT_FOUND.0 as i32
                ) {
                    current = ancestor.parent();
                    continue;
                }
                return Err(AppError::new("检查本机 Android ADB 配置路径失败。"));
            }
            if attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                return Err(AppError::new(
                    "本机 Android ADB 配置路径包含重解析点；为保护配置已停止操作。",
                ));
            }
            current = ancestor.parent();
        }
    }
    #[cfg(not(windows))]
    {
        let mut current = Some(path);
        while let Some(ancestor) = current {
            if let Ok(metadata) = std::fs::symlink_metadata(ancestor) {
                if metadata.file_type().is_symlink() {
                    return Err(AppError::new(
                        "本机 Android ADB 配置路径包含符号链接；为保护配置已停止操作。",
                    ));
                }
            }
            current = ancestor.parent();
        }
    }
    Ok(())
}
