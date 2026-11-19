use crate::secret_store::PosixSecretStore;
use app_core::kudu_cloud::{validate_cloud_api_key, KuduCloudCredentials};
use app_core::kudu_config::{update_config_setting, KuduSettingsProvider};
use serde_json::Value;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use zeroize::{Zeroize, Zeroizing};

const MAX_CONFIG_BYTES: u64 = 1024 * 1024;
const KUDU_DATA_DIR_ARGUMENT: &str = "--kudu-data-dir=";
const CONFIG_UPDATE_CONFLICT: &str = "Kudu 设置在编辑期间发生变化，请重新加载后重试。";
const POSIX_SECRET_MARKERS: [&str; 2] = ["v1:os-secret:0", "v1:os-secret:1"];
const POSIX_SECRET_NAMES: [&str; 2] = ["kudu-cloud-api-key-0", "kudu-cloud-api-key-1"];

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

    fn read_cloud_credentials(&self) -> Result<KuduCloudCredentials, String> {
        read_cloud_credentials_at(&config_path()?)
    }

    fn store_cloud_api_key(&self, api_key: &str) -> Result<(), String> {
        store_cloud_api_key_at(&config_path()?, api_key)
    }

    fn clear_cloud_api_key(&self) -> Result<(), String> {
        clear_cloud_api_key_at(&config_path()?)
    }
}

fn config_update_lock() -> &'static Mutex<()> {
    static CONFIG_UPDATE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    CONFIG_UPDATE_LOCK.get_or_init(|| Mutex::new(()))
}

fn read_cloud_credentials_at(path: &Path) -> Result<KuduCloudCredentials, String> {
    let _guard = config_update_lock()
        .lock()
        .map_err(|_| "Kudu 配置更新锁已损坏。".to_owned())?;
    let mut current = read_config_at(path)?;
    let mut config = current.clone().unwrap_or_else(default_config);
    let result = (|| {
        let (machine_id, machine_id_changed) = ensure_machine_id(&mut config)?;
        let raw_key = Zeroizing::new(cloud_api_key(&config)?.to_owned());
        let marker = cloud_api_key_secret_ref(&config)?.to_owned();

        let (api_key, api_key_error, config_changed) = if raw_key.is_empty() {
            if let Some(slot) = secret_slot_from_marker(&marker)? {
                let stored = PosixSecretStore
                    .get(POSIX_SECRET_NAMES[slot])
                    .map_err(|error| format!("读取 Kudu Cloud 系统密钥失败：{error}"))?
                    .ok_or_else(|| "Kudu Cloud 系统密钥缺失，请重新关联设备。".to_owned())?;
                let api_key = std::str::from_utf8(&stored)
                    .map_err(|_| "Kudu Cloud 系统密钥不是有效 UTF-8。".to_owned())?;
                let (api_key, api_key_error) = match validate_cloud_api_key(api_key) {
                    Ok(()) => (Some(api_key.to_owned()), None),
                    Err(error) => (None, Some(error)),
                };
                (api_key, api_key_error, false)
            } else {
                (None, None, false)
            }
        } else if !marker.is_empty() {
            return Err("Kudu Cloud 系统密钥标记与 apiKey 字段冲突，拒绝读取。".to_owned());
        } else if raw_key.starts_with("v1:enc:") {
            return Err(
                "当前 POSIX 设置存储不支持解密 Electron safeStorage 云密钥，请重新关联设备。"
                    .to_owned(),
            );
        } else {
            let legacy_bytes = Zeroizing::new(raw_key.as_bytes().to_vec());
            let target_slot = 0;
            persist_cloud_secret(path, &current, &mut config, &legacy_bytes, target_slot)?;
            let (api_key, api_key_error) = match validate_cloud_api_key(&raw_key) {
                Ok(()) => (Some(raw_key.to_string()), None),
                Err(error) => (None, Some(error)),
            };
            (api_key, api_key_error, true)
        };

        if machine_id_changed && !config_changed {
            write_config_at(path, &config, Some(&current))?;
        }
        Ok(KuduCloudCredentials {
            machine_id,
            api_key,
            api_key_error,
        })
    })();
    zeroize_cloud_api_key(&mut current);
    zeroize_cloud_api_key_value(&mut config);
    result
}

fn store_cloud_api_key_at(path: &Path, api_key: &str) -> Result<(), String> {
    validate_cloud_api_key(api_key)?;
    let _guard = config_update_lock()
        .lock()
        .map_err(|_| "Kudu 配置更新锁已损坏。".to_owned())?;
    let mut current = read_config_at(path)?;
    let mut config = current.clone().unwrap_or_else(default_config);
    let result = (|| {
        ensure_machine_id(&mut config)?;
        let previous_marker = cloud_api_key_secret_ref(&config)?.to_owned();
        let previous_slot = secret_slot_from_marker(&previous_marker)?;
        let target_slot = previous_slot.map_or(0, |slot| 1 - slot);
        let api_key_bytes = Zeroizing::new(api_key.as_bytes().to_vec());
        persist_cloud_secret(path, &current, &mut config, &api_key_bytes, target_slot)
    })();
    zeroize_cloud_api_key(&mut current);
    zeroize_cloud_api_key_value(&mut config);
    result
}

fn clear_cloud_api_key_at(path: &Path) -> Result<(), String> {
    let _guard = config_update_lock()
        .lock()
        .map_err(|_| "Kudu 配置更新锁已损坏。".to_owned())?;
    let mut current = read_config_at(path)?;
    let mut config = current.clone().unwrap_or_else(default_config);
    let result = (|| {
        let cloud = cloud_settings_mut(&mut config)?;
        cloud.insert("apiKey".to_owned(), Value::String(String::new()));
        cloud.remove("apiKeySecretRef");
        if let Err(error) = write_config_at(path, &config, Some(&current)) {
            if config_has_cloud_secret_clear(path)? {
                delete_posix_cloud_secrets()?;
                return Err(error);
            }
            return Err(error);
        }
        delete_posix_cloud_secrets()
    })();
    zeroize_cloud_api_key(&mut current);
    zeroize_cloud_api_key_value(&mut config);
    result
}

fn persist_cloud_secret(
    path: &Path,
    current: &Option<Value>,
    config: &mut Value,
    secret: &[u8],
    target_slot: usize,
) -> Result<(), String> {
    let marker = POSIX_SECRET_MARKERS
        .get(target_slot)
        .copied()
        .ok_or_else(|| "Kudu Cloud 系统密钥槽位无效。".to_owned())?;
    let secret_name = POSIX_SECRET_NAMES[target_slot];
    let previous_secret = PosixSecretStore
        .get(secret_name)
        .map_err(|error| format!("读取 Kudu Cloud 系统密钥失败：{error}"))?;
    let cloud = cloud_settings_mut(config)?;
    cloud.insert("apiKey".to_owned(), Value::String(String::new()));
    cloud.insert(
        "apiKeySecretRef".to_owned(),
        Value::String(marker.to_owned()),
    );
    if let Err(error) = PosixSecretStore.set(secret_name, secret) {
        if let Err(rollback_error) = restore_secret_slot(target_slot, previous_secret) {
            return Err(format!(
                "保存 Kudu Cloud 系统密钥失败：{error}，且无法回滚系统密钥：{rollback_error}"
            ));
        }
        return Err(format!("保存 Kudu Cloud 系统密钥失败：{error}"));
    }

    if let Err(write_error) = write_config_at(path, config, Some(current)) {
        match config_has_cloud_secret_marker(path, marker) {
            Ok(true) | Err(_) => {
                return Err(format!(
                    "{write_error} 磁盘上的凭据标记状态不确定，已保留系统密钥以避免丢失凭据。"
                ));
            }
            Ok(false) => {
                if let Err(rollback_error) = restore_secret_slot(target_slot, previous_secret) {
                    return Err(format!(
                        "{write_error}，且无法回滚系统密钥：{rollback_error}"
                    ));
                }
                return Err(write_error);
            }
        }
    }

    let inactive_slot = 1 - target_slot;
    let _ = PosixSecretStore.delete(POSIX_SECRET_NAMES[inactive_slot]);
    Ok(())
}

fn restore_secret_slot(
    slot: usize,
    previous_secret: Option<Zeroizing<Vec<u8>>>,
) -> Result<(), String> {
    match previous_secret {
        Some(secret) => PosixSecretStore
            .set(POSIX_SECRET_NAMES[slot], &secret)
            .map_err(|error| error.to_string()),
        None => PosixSecretStore
            .delete(POSIX_SECRET_NAMES[slot])
            .map_err(|error| error.to_string()),
    }
}

fn delete_posix_cloud_secrets() -> Result<(), String> {
    for name in POSIX_SECRET_NAMES {
        PosixSecretStore
            .delete(name)
            .map_err(|error| format!("清除 Kudu Cloud 系统密钥失败：{error}"))?;
    }
    Ok(())
}

fn config_has_cloud_secret_marker(path: &Path, expected: &str) -> Result<bool, String> {
    let Some(config) = read_config_at(path)? else {
        return Ok(false);
    };
    Ok(cloud_api_key(&config)?.is_empty() && cloud_api_key_secret_ref(&config)? == expected)
}

fn config_has_cloud_secret_clear(path: &Path) -> Result<bool, String> {
    let Some(config) = read_config_at(path)? else {
        return Ok(false);
    };
    Ok(cloud_api_key(&config)?.is_empty() && cloud_api_key_secret_ref(&config)?.is_empty())
}

fn cloud_settings(config: &Value) -> Result<Option<&serde_json::Map<String, Value>>, String> {
    let Some(settings) = config.get("settings") else {
        return Ok(None);
    };
    let settings = settings
        .as_object()
        .ok_or_else(|| "Kudu config 的 settings 字段必须是 JSON 对象。".to_owned())?;
    let Some(cloud) = settings.get("cloud") else {
        return Ok(None);
    };
    let cloud = cloud
        .as_object()
        .ok_or_else(|| "Kudu config 的 settings.cloud 字段必须是 JSON 对象。".to_owned())?;
    Ok(Some(cloud))
}

fn cloud_api_key(config: &Value) -> Result<&str, String> {
    match cloud_settings(config)?.and_then(|cloud| cloud.get("apiKey")) {
        None => Ok(""),
        Some(Value::String(api_key)) => Ok(api_key),
        Some(_) => Err("Kudu Cloud apiKey 字段类型无效，请重新关联设备。".to_owned()),
    }
}

fn cloud_api_key_secret_ref(config: &Value) -> Result<&str, String> {
    match cloud_settings(config)?.and_then(|cloud| cloud.get("apiKeySecretRef")) {
        None => Ok(""),
        Some(Value::String(marker)) => Ok(marker),
        Some(_) => Err("Kudu Cloud 系统密钥标记类型无效，请重新关联设备。".to_owned()),
    }
}

fn secret_slot_from_marker(marker: &str) -> Result<Option<usize>, String> {
    match marker {
        "v1:os-secret:0" => Ok(Some(0)),
        "v1:os-secret:1" => Ok(Some(1)),
        "" => Ok(None),
        _ => Err("Kudu Cloud 系统密钥标记无效，请重新关联设备。".to_owned()),
    }
}

fn default_config() -> Value {
    serde_json::json!({
        "machineId": "",
        "onboardingComplete": false,
        "windowState": null
    })
}

fn ensure_machine_id(config: &mut Value) -> Result<(String, bool), String> {
    let root = config
        .as_object_mut()
        .ok_or_else(|| "Kudu config 顶层必须是 JSON 对象。".to_owned())?;
    if let Some(machine_id) = root.get("machineId").and_then(Value::as_str) {
        if !machine_id.is_empty() {
            if machine_id.encode_utf16().count() > 200 || machine_id.chars().any(char::is_control) {
                return Err(
                    "Kudu machineId 长度无效或包含控制字符，拒绝用于 Cloud 请求。".to_owned(),
                );
            }
            return Ok((machine_id.to_owned(), false));
        }
    }
    let machine_id = new_machine_id()?;
    root.insert("machineId".to_owned(), Value::String(machine_id.clone()));
    root.entry("onboardingComplete".to_owned())
        .or_insert(Value::Bool(false));
    root.entry("windowState".to_owned()).or_insert(Value::Null);
    Ok((machine_id, true))
}

fn new_machine_id() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    File::open("/dev/urandom")
        .and_then(|mut random| random.read_exact(&mut bytes))
        .map_err(|error| format!("生成 Kudu Cloud 设备标识失败：{error}"))?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Ok(format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7], bytes[8],
        bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    ))
}

fn cloud_settings_mut(root: &mut Value) -> Result<&mut serde_json::Map<String, Value>, String> {
    let root = root
        .as_object_mut()
        .ok_or_else(|| "Kudu config 顶层必须是 JSON 对象。".to_owned())?;
    let settings = root
        .entry("settings".to_owned())
        .or_insert_with(|| serde_json::json!({}));
    let settings = settings
        .as_object_mut()
        .ok_or_else(|| "Kudu config 的 settings 字段必须是 JSON 对象。".to_owned())?;
    let cloud = settings
        .entry("cloud".to_owned())
        .or_insert_with(|| serde_json::json!({}));
    cloud
        .as_object_mut()
        .ok_or_else(|| "Kudu config 的 settings.cloud 字段必须是 JSON 对象。".to_owned())
}

fn zeroize_cloud_api_key(config: &mut Option<Value>) {
    if let Some(config) = config.as_mut() {
        zeroize_cloud_api_key_value(config);
    }
}

fn zeroize_cloud_api_key_value(config: &mut Value) {
    if let Some(Value::String(api_key)) = config.pointer_mut("/settings/cloud/apiKey") {
        api_key.zeroize();
    }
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

/// Return the Kudu user-data directory for platform consumers.
pub fn kudu_user_data_directory() -> Result<PathBuf, String> {
    kudu_data_directory()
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
