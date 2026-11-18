use app_core::kudu_config::{update_config_setting, KuduSettingsProvider};
use serde_json::Value;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_CONFIG_BYTES: u64 = 1024 * 1024;
const KUDU_DATA_DIR_ARGUMENT: &str = "--kudu-data-dir=";
const CONFIG_UPDATE_CONFLICT: &str = "Kudu 设置在编辑期间发生变化，请重新加载后重试。";

/// Reads and updates the same Kudu `config.json` used by the upstream Electron application.
pub struct PosixKuduSettingsStore;

impl KuduSettingsProvider for PosixKuduSettingsStore {
    fn system_locale(&self) -> Option<String> {
        None
    }

    fn read_config(&self) -> Result<Option<Value>, String> {
        read_config_at(&config_path()?)
    }

    fn write_config(&self, config: &Value) -> Result<(), String> {
        let _guard = config_update_lock()
            .lock()
            .map_err(|_| "Kudu 配置更新锁已损坏。".to_owned())?;
        write_config_at(&config_path()?, config, None)
    }

    fn update_setting(&self, dotted_path: &str, value: Value) -> Result<Value, String> {
        let _guard = config_update_lock()
            .lock()
            .map_err(|_| "Kudu 配置更新锁已损坏。".to_owned())?;
        let path = config_path()?;
        let current = read_config_at(&path)?;
        let updated = update_config_setting(
            current.clone(),
            self.system_locale().as_deref(),
            dotted_path,
            value,
        )?;
        let updated = preserve_unrelated_root_fields(current.clone(), updated)?;
        write_config_at(&path, &updated, Some(&current))?;
        Ok(updated)
    }
}

fn config_update_lock() -> &'static Mutex<()> {
    static CONFIG_UPDATE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    CONFIG_UPDATE_LOCK.get_or_init(|| Mutex::new(()))
}

fn preserve_unrelated_root_fields(current: Option<Value>, updated: Value) -> Result<Value, String> {
    let Some(mut current) = current else {
        return Ok(updated);
    };
    let updated_root = updated
        .as_object()
        .ok_or_else(|| "Kudu config 顶层必须是 JSON 对象。".to_owned())?;
    let updated_settings = updated_root
        .get("settings")
        .cloned()
        .ok_or_else(|| "Kudu 设置 JSON 缺少 settings 对象。".to_owned())?;
    let root = current
        .as_object_mut()
        .ok_or_else(|| "Kudu config 顶层必须是 JSON 对象。".to_owned())?;
    root.insert("settings".to_owned(), updated_settings);
    for key in ["machineId", "onboardingComplete", "windowState"] {
        if !root.contains_key(key) {
            if let Some(value) = updated_root.get(key) {
                root.insert(key.to_owned(), value.clone());
            }
        }
    }
    Ok(current)
}

fn config_path() -> Result<PathBuf, String> {
    Ok(kudu_data_directory()?.join("config.json"))
}

/// Return the Kudu user-data directory shared by the settings and history
/// stores, including the debug-build directory suffix.
pub(crate) fn kudu_data_directory() -> Result<PathBuf, String> {
    let user_data = user_data_directory()?;
    Ok(if cfg!(debug_assertions) {
        user_data.join("Kudu-Dev")
    } else {
        user_data
    })
}

fn user_data_directory() -> Result<PathBuf, String> {
    if let Some(path) = std::env::args_os().find_map(|argument| {
        let argument = argument.to_str()?;
        argument
            .strip_prefix(KUDU_DATA_DIR_ARGUMENT)
            .map(PathBuf::from)
    }) {
        if path.is_absolute() {
            return Ok(path);
        }
    }

    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| "无法确定 Kudu 设置所在的用户主目录。".to_owned())?;

    #[cfg(target_os = "macos")]
    {
        Ok(home.join("Library/Application Support/Kudu"))
    }
    #[cfg(target_os = "linux")]
    {
        let config_home = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| home.join(".config"));
        Ok(config_home.join("Kudu"))
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        Ok(home.join(".config/Kudu"))
    }
}

fn read_config_at(path: &Path) -> Result<Option<Value>, String> {
    let before = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("读取 Kudu 设置状态失败：{error}")),
    };
    if before.file_type().is_symlink() || !before.is_file() || before.len() > MAX_CONFIG_BYTES {
        return Err("Kudu config.json 不是受支持的普通文件或超过 1 MiB。".to_owned());
    }

    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(path)
        .map_err(|error| format!("打开 Kudu 设置失败：{error}"))?;
    let opened = file
        .metadata()
        .map_err(|error| format!("检查 Kudu 设置失败：{error}"))?;
    if !opened.is_file()
        || opened.len() > MAX_CONFIG_BYTES
        || opened.dev() != before.dev()
        || opened.ino() != before.ino()
    {
        return Err("Kudu config.json 在读取期间发生变化，拒绝读取。".to_owned());
    }

    let mut bytes = Vec::with_capacity(opened.len() as usize);
    file.take(MAX_CONFIG_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("读取 Kudu 设置失败：{error}"))?;
    if bytes.len() as u64 > MAX_CONFIG_BYTES {
        return Err("Kudu config.json 超过 1 MiB。".to_owned());
    }
    let config: Value =
        serde_json::from_slice(&bytes).map_err(|error| format!("Kudu 设置 JSON 无效：{error}"))?;
    if !config.is_object() {
        return Err("Kudu 设置 JSON 顶层必须是对象。".to_owned());
    }
    Ok(Some(config))
}

fn write_config_at(
    path: &Path,
    config: &Value,
    expected_config: Option<&Option<Value>>,
) -> Result<(), String> {
    if !config.is_object() {
        return Err("Kudu 设置 JSON 顶层必须是对象。".to_owned());
    }
    let bytes = serde_json::to_vec_pretty(config)
        .map_err(|error| format!("序列化 Kudu 设置失败：{error}"))?;
    if bytes.len() as u64 > MAX_CONFIG_BYTES {
        return Err("Kudu config.json 超过 1 MiB，拒绝写入。".to_owned());
    }
    let parent = path
        .parent()
        .ok_or_else(|| "Kudu config.json 缺少父目录。".to_owned())?;
    fs::create_dir_all(parent).map_err(|error| format!("创建 Kudu 设置目录失败：{error}"))?;
    let original_metadata = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => Some(metadata),
        Ok(_) => return Err("Kudu config.json 不是受支持的普通文件。".to_owned()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("检查 Kudu 设置失败：{error}")),
    };

    for attempt in 0..3 {
        let temp_path = temporary_path(path, attempt)?;
        let mut file = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
            .open(&temp_path)
        {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && attempt < 2 => {
                continue;
            }
            Err(error) => {
                return Err(format!("创建 Kudu 设置临时文件失败：{error}"));
            }
        };

        let result = (|| {
            file.write_all(&bytes)
                .map_err(|error| format!("写入 Kudu 设置失败：{error}"))?;
            file.sync_all()
                .map_err(|error| format!("同步 Kudu 设置失败：{error}"))?;
            drop(file);

            if let Some(expected_config) = expected_config {
                if &read_config_at(path)? != expected_config {
                    return Err(CONFIG_UPDATE_CONFLICT.to_owned());
                }
            }
            ensure_destination_identity(path, original_metadata.as_ref())?;
            fs::rename(&temp_path, path).map_err(|error| format!("替换 Kudu 设置失败：{error}"))?;
            File::open(parent)
                .and_then(|directory| directory.sync_all())
                .map_err(|error| format!("同步 Kudu 设置目录失败：{error}"))
        })();

        if result.is_err() {
            let _ = fs::remove_file(&temp_path);
        }
        return result;
    }
    Err("创建 Kudu 设置临时文件失败。".to_owned())
}

fn ensure_destination_identity(
    path: &Path,
    original_metadata: Option<&fs::Metadata>,
) -> Result<(), String> {
    let current = match fs::symlink_metadata(path) {
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("检查 Kudu 设置失败：{error}")),
    };
    match (original_metadata, current.as_ref()) {
        (None, None) => Ok(()),
        (Some(original), Some(current))
            if current.is_file()
                && !current.file_type().is_symlink()
                && original.dev() == current.dev()
                && original.ino() == current.ino() =>
        {
            Ok(())
        }
        _ => Err(CONFIG_UPDATE_CONFLICT.to_owned()),
    }
}

fn temporary_path(path: &Path, attempt: usize) -> Result<PathBuf, String> {
    let parent = path
        .parent()
        .ok_or_else(|| "Kudu config.json 缺少父目录。".to_owned())?;
    let name = path
        .file_name()
        .ok_or_else(|| "Kudu config.json 缺少文件名。".to_owned())?
        .to_string_lossy();
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("读取系统时间失败：{error}"))?
        .as_nanos();
    Ok(parent.join(format!(
        "{name}.{}.{timestamp}.{attempt}.tmp",
        std::process::id()
    )))
}
