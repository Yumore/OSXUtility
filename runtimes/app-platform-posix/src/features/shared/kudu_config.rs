use app_core::kudu_config::KuduSettingsProvider;
use serde_json::Value;
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const MAX_CONFIG_BYTES: u64 = 1024 * 1024;
const KUDU_DATA_DIR_ARGUMENT: &str = "--kudu-data-dir=";

/// Reads the same Kudu `config.json` used by the upstream Electron application.
/// POSIX settings are currently edited only by the upstream settings UI, so this
/// provider deliberately does not create or write a second settings store.
pub struct PosixKuduSettingsStore;

impl KuduSettingsProvider for PosixKuduSettingsStore {
    fn system_locale(&self) -> Option<String> {
        None
    }

    fn read_config(&self) -> Result<Option<Value>, String> {
        read_config_at(&config_path()?)
    }

    fn write_config(&self, _config: &Value) -> Result<(), String> {
        Err("POSIX Kudu settings are read-only in the unified app.".to_owned())
    }
}

fn config_path() -> Result<PathBuf, String> {
    let user_data = user_data_directory()?;
    let data_directory = if cfg!(debug_assertions) {
        user_data.join("Kudu-Dev")
    } else {
        user_data
    };
    Ok(data_directory.join("config.json"))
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
