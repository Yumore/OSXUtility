use app_core::kudu_cloud::{validate_cloud_api_key, KuduCloudCredentials};
use app_core::kudu_config::{update_config_setting, KuduSettingsProvider};
use serde_json::Value;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_CONFIG_BYTES: u64 = 1024 * 1024;

pub struct WindowsKuduSettingsStore;

impl WindowsKuduSettingsStore {
    /// Encrypts a bounded UTF-8 session payload using Kudu's Electron safeStorage key.
    pub fn encrypt_session_payload(&self, plaintext: &str) -> Result<String, String> {
        super::electron_safe_storage::encrypt_session_payload(
            plaintext,
            &electron_user_data_directory()?,
        )
    }

    /// Decrypts a bounded UTF-8 session payload stored in the v1:enc: format.
    pub fn decrypt_session_payload(&self, stored: &str) -> Result<String, String> {
        super::electron_safe_storage::decrypt_session_payload(
            stored,
            &electron_user_data_directory()?,
        )
    }

    pub fn system_locale(&self) -> Option<String> {
        let mut buffer = [0u16; 85];
        let written =
            unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut buffer) };
        if written <= 0 {
            return None;
        }
        let length = buffer
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(written as usize)
            .min(buffer.len());
        String::from_utf16(&buffer[..length]).ok()
    }

    /// Reads already-persisted Cloud credentials without creating a device ID or modifying config.
    pub fn read_cloud_credentials_readonly(&self) -> Result<KuduCloudCredentials, String> {
        read_cloud_credentials_readonly_at(&config_path()?, &electron_user_data_directory()?)
    }
}

impl KuduSettingsProvider for WindowsKuduSettingsStore {
    fn system_locale(&self) -> Option<String> {
        WindowsKuduSettingsStore::system_locale(self)
    }

    fn read_config(&self) -> Result<Option<Value>, String> {
        read_config_at(&config_path()?)
    }

    fn write_config(&self, config: &Value) -> Result<(), String> {
        write_config_at(&config_path()?, config)
    }

    fn update_setting(&self, dotted_path: &str, value: Value) -> Result<Value, String> {
        update_config_at(
            &config_path()?,
            self.system_locale().as_deref(),
            dotted_path,
            value,
        )
    }

    fn read_cloud_credentials(&self) -> Result<KuduCloudCredentials, String> {
        read_cloud_credentials_at(&config_path()?, &electron_user_data_directory()?)
    }

    fn store_cloud_api_key(&self, api_key: &str) -> Result<(), String> {
        validate_cloud_api_key(api_key)?;
        let encrypted = super::electron_safe_storage::encrypt_api_key(
            api_key,
            &electron_user_data_directory()?,
        )?;
        update_cloud_config_at(&config_path()?, |root| {
            ensure_machine_id(root)?;
            let cloud = cloud_settings_mut(root)?;
            cloud.insert("apiKey".to_owned(), Value::String(encrypted));
            Ok(())
        })?;
        Ok(())
    }

    fn clear_cloud_api_key(&self) -> Result<(), String> {
        update_cloud_config_at(&config_path()?, |root| {
            let cloud = cloud_settings_mut(root)?;
            cloud.insert("apiKey".to_owned(), Value::String(String::new()));
            Ok(())
        })?;
        Ok(())
    }
}

fn config_update_lock() -> &'static Mutex<()> {
    static CONFIG_UPDATE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    CONFIG_UPDATE_LOCK.get_or_init(|| Mutex::new(()))
}

fn update_config_at(
    path: &Path,
    system_locale: Option<&str>,
    dotted_path: &str,
    value: Value,
) -> Result<Value, String> {
    let _guard = config_update_lock()
        .lock()
        .map_err(|_| "Kudu 配置更新锁已损坏。".to_owned())?;
    let current = read_config_at(path)?;
    let updated = update_config_setting(current, system_locale, dotted_path, value)?;
    write_config_at(path, &updated)?;
    Ok(updated)
}

pub fn kudu_user_data_directory() -> Result<PathBuf, String> {
    let roaming = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| "未设置 APPDATA，无法读取 Kudu 设置。".to_owned())?;
    if !roaming.is_absolute() {
        return Err("APPDATA 必须是绝对路径，无法读取 Kudu 设置。".to_owned());
    }
    Ok(kudu_user_data_directory_under(
        &roaming,
        cfg!(debug_assertions),
    ))
}

fn config_path() -> Result<PathBuf, String> {
    Ok(kudu_user_data_directory()?.join("config.json"))
}

fn electron_user_data_directory() -> Result<PathBuf, String> {
    let settings_directory = kudu_user_data_directory()?;
    if cfg!(debug_assertions) {
        return settings_directory
            .parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| "Kudu Electron userData 路径缺少父目录。".to_owned());
    }
    Ok(settings_directory)
}

fn read_cloud_credentials_at(
    path: &Path,
    electron_user_data: &Path,
) -> Result<KuduCloudCredentials, String> {
    let _guard = config_update_lock()
        .lock()
        .map_err(|_| "Kudu 配置更新锁已损坏。".to_owned())?;
    let mut config = read_config_at(path)?.unwrap_or_else(|| serde_json::json!({}));
    let machine_id = ensure_machine_id(&mut config)?;
    let raw_key = config
        .pointer("/settings/cloud/apiKey")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if machine_id.1 {
        write_config_at(path, &config)?;
    }
    let api_key = super::electron_safe_storage::decrypt_api_key(raw_key, electron_user_data)?;
    let (api_key, api_key_error) = if api_key.is_empty() {
        (None, None)
    } else {
        match validate_cloud_api_key(&api_key) {
            Ok(()) => (Some(api_key), None),
            Err(error) => (None, Some(error)),
        }
    };
    Ok(KuduCloudCredentials {
        machine_id: machine_id.0,
        api_key,
        api_key_error,
    })
}

fn read_cloud_credentials_readonly_at(
    path: &Path,
    electron_user_data: &Path,
) -> Result<KuduCloudCredentials, String> {
    let _guard = config_update_lock()
        .lock()
        .map_err(|_| "Kudu 配置更新锁已损坏。".to_owned())?;
    let config = read_config_at(path)?.unwrap_or_else(|| serde_json::json!({}));
    let machine_id = config
        .get("machineId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if machine_id.encode_utf16().count() > 200 || machine_id.chars().any(char::is_control) {
        return Err("Kudu machineId 长度无效或包含控制字符，拒绝用于 Cloud 请求。".to_owned());
    }
    let raw_key = config
        .pointer("/settings/cloud/apiKey")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let api_key = super::electron_safe_storage::decrypt_api_key(raw_key, electron_user_data)?;
    let (api_key, api_key_error) = if api_key.is_empty() {
        (None, None)
    } else {
        match validate_cloud_api_key(&api_key) {
            Ok(()) => (Some(api_key), None),
            Err(error) => (None, Some(error)),
        }
    };
    Ok(KuduCloudCredentials {
        machine_id,
        api_key,
        api_key_error,
    })
}

fn update_cloud_config_at(
    path: &Path,
    update: impl FnOnce(&mut Value) -> Result<(), String>,
) -> Result<Value, String> {
    let _guard = config_update_lock()
        .lock()
        .map_err(|_| "Kudu 配置更新锁已损坏。".to_owned())?;
    let mut config = read_config_at(path)?.unwrap_or_else(|| {
        serde_json::json!({
            "machineId": "",
            "onboardingComplete": false,
            "windowState": null
        })
    });
    update(&mut config)?;
    write_config_at(path, &config)?;
    Ok(config)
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
    let id = new_machine_id()?;
    root.insert("machineId".to_owned(), Value::String(id.clone()));
    root.entry("onboardingComplete")
        .or_insert(Value::Bool(false));
    root.entry("windowState").or_insert(Value::Null);
    Ok((id, true))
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

fn new_machine_id() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|error| format!("生成 Kudu Cloud 设备标识失败：{error}"))?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Ok(format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15]
    ))
}

#[cfg(test)]
fn config_path_under(roaming: &Path, development: bool) -> PathBuf {
    kudu_user_data_directory_under(roaming, development).join("config.json")
}

fn kudu_user_data_directory_under(roaming: &Path, development: bool) -> PathBuf {
    let user_data = roaming.join("Kudu");
    if development {
        user_data.join("Kudu-Dev")
    } else {
        user_data
    }
}

fn read_config_at(path: &Path) -> Result<Option<Value>, String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("读取 Kudu 设置状态失败：{error}")),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > MAX_CONFIG_BYTES
    {
        return Err("Kudu config.json 不是受支持的普通文件或超过 1 MiB。".to_owned());
    }
    let mut file = File::open(path).map_err(|error| format!("打开 Kudu 设置失败：{error}"))?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    Read::by_ref(&mut file)
        .take(MAX_CONFIG_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("读取 Kudu 设置失败：{error}"))?;
    if bytes.len() as u64 > MAX_CONFIG_BYTES {
        return Err("Kudu config.json 超过 1 MiB。".to_owned());
    }
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|error| format!("Kudu 设置 JSON 无效：{error}"))?;
    if !value.is_object() {
        return Err("Kudu 设置 JSON 顶层必须是对象。".to_owned());
    }
    Ok(Some(value))
}

fn write_config_at(path: &Path, config: &Value) -> Result<(), String> {
    if !config.is_object() {
        return Err("Kudu 设置 JSON 顶层必须是对象。".to_owned());
    }
    let bytes = serde_json::to_vec_pretty(config)
        .map_err(|error| format!("序列化 Kudu 设置失败：{error}"))?;
    if bytes.len() as u64 > MAX_CONFIG_BYTES {
        return Err("Kudu config.json 超过 1 MiB，拒绝写入。".to_owned());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("创建 Kudu 设置目录失败：{error}"))?;
    }
    if let Ok(metadata) = fs::symlink_metadata(path) {
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err("Kudu config.json 不是受支持的普通文件。".to_owned());
        }
    }

    let mut last_error = None;
    for attempt in 0..3 {
        let temp_path = temporary_path(path, attempt)?;
        let result = (|| {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp_path)
                .map_err(|error| format!("创建 Kudu 设置临时文件失败：{error}"))?;
            file.write_all(&bytes)
                .map_err(|error| format!("写入 Kudu 设置失败：{error}"))?;
            file.sync_all()
                .map_err(|error| format!("同步 Kudu 设置失败：{error}"))?;
            drop(file);
            fs::rename(&temp_path, path).map_err(|error| format!("替换 Kudu 设置失败：{error}"))
        })();
        match result {
            Ok(()) => return Ok(()),
            Err(error) => {
                let _ = fs::remove_file(&temp_path);
                last_error = Some(error);
                if attempt < 2 {
                    thread::sleep(Duration::from_millis(40));
                }
            }
        }
    }
    Err(last_error.unwrap_or_else(|| "写入 Kudu 设置失败。".to_owned()))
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

#[cfg(test)]
mod tests {
    use super::{
        cloud_settings_mut, config_path_under, read_cloud_credentials_at, read_config_at,
        update_cloud_config_at, update_config_at, write_config_at, MAX_CONFIG_BYTES,
    };
    use serde_json::json;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Barrier};

    static NEXT_TEMP_DIR: AtomicUsize = AtomicUsize::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let suffix = NEXT_TEMP_DIR.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "antidefender-kudu-config-{}-{suffix}",
                std::process::id()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn config_path_matches_electron_user_data_and_development_subdirectory() {
        let roaming = PathBuf::from(r"C:\Users\Test\AppData\Roaming");
        assert_eq!(
            config_path_under(&roaming, false),
            roaming.join("Kudu").join("config.json")
        );
        assert_eq!(
            config_path_under(&roaming, true),
            roaming.join("Kudu").join("Kudu-Dev").join("config.json")
        );
    }

    #[test]
    fn reads_missing_and_valid_config_files() {
        let temp = TempDir::new();
        let path = temp.0.join("config.json");
        assert_eq!(read_config_at(&path).unwrap(), None);
        fs::write(&path, br#"{"settings":{"language":"zh-CN"}}"#).unwrap();
        assert_eq!(
            read_config_at(&path).unwrap(),
            Some(json!({"settings":{"language":"zh-CN"}}))
        );
    }

    #[test]
    fn rejects_invalid_shape_oversized_files_and_directories() {
        let temp = TempDir::new();
        let path = temp.0.join("config.json");
        fs::write(&path, b"[]").unwrap();
        assert!(read_config_at(&path)
            .unwrap_err()
            .contains("顶层必须是对象"));
        fs::write(&path, vec![b' '; (MAX_CONFIG_BYTES + 1) as usize]).unwrap();
        assert!(read_config_at(&path).unwrap_err().contains("超过 1 MiB"));
        assert!(read_config_at(&temp.0).unwrap_err().contains("普通文件"));
    }

    #[test]
    fn atomically_replaces_existing_config_and_keeps_it_parseable() {
        let temp = TempDir::new();
        let path = temp.0.join("config.json");
        fs::write(&path, br#"{"settings":{"language":"en"}}"#).unwrap();
        write_config_at(&path, &json!({"settings":{"language":"zh-CN"}})).unwrap();
        assert_eq!(
            read_config_at(&path).unwrap(),
            Some(json!({"settings":{"language":"zh-CN"}}))
        );
        assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 1);
    }

    #[test]
    fn refuses_oversized_or_non_object_config_writes() {
        let temp = TempDir::new();
        let path = temp.0.join("config.json");
        assert!(write_config_at(&path, &json!([])).is_err());
        assert!(
            write_config_at(&path, &json!({"large":"x".repeat(1_048_577)}))
                .unwrap_err()
                .contains("超过 1 MiB")
        );
        assert!(!path.exists());
    }

    #[test]
    fn concurrent_setting_updates_preserve_each_other_and_encrypted_fields() {
        let temp = TempDir::new();
        let path = temp.0.join("config.json");
        write_config_at(
            &path,
            &json!({
                "machineId": "stable-machine-id",
                "settings": {
                    "cloud": {"apiKey": "v1:enc:secret"},
                    "unknownSetting": {"preserve": true}
                }
            }),
        )
        .unwrap();
        let barrier = Arc::new(Barrier::new(3));
        let mut updates = Vec::new();
        for (setting, value) in [
            ("cleaner.keepDeletionLog", serde_json::json!(true)),
            ("gameMode.autoDetect", serde_json::json!(true)),
        ] {
            let barrier = Arc::clone(&barrier);
            let path = path.clone();
            updates.push(std::thread::spawn(move || {
                barrier.wait();
                update_config_at(&path, None, setting, value).unwrap();
            }));
        }
        barrier.wait();
        for update in updates {
            update.join().unwrap();
        }
        let saved = read_config_at(&path).unwrap().unwrap();
        assert_eq!(saved["machineId"], "stable-machine-id");
        assert_eq!(saved["settings"]["cloud"]["apiKey"], "v1:enc:secret");
        assert_eq!(saved["settings"]["unknownSetting"]["preserve"], true);
        assert_eq!(saved["settings"]["cleaner"]["keepDeletionLog"], true);
        assert_eq!(saved["settings"]["gameMode"]["autoDetect"], true);
    }

    #[test]
    fn cloud_credentials_preserve_legacy_plaintext_and_persist_machine_id_once() {
        let temp = TempDir::new();
        let path = temp.0.join("config.json");
        let local_state_root = temp.0.join("electron");
        write_config_at(
            &path,
            &serde_json::json!({
                "machineId": "",
                "settings": {"language":"zh-CN", "cloud":{"apiKey":"legacy-cloud-key"}}
            }),
        )
        .unwrap();

        let first = read_cloud_credentials_at(&path, &local_state_root).unwrap();
        let second = read_cloud_credentials_at(&path, &local_state_root).unwrap();
        assert_eq!(first.api_key.as_deref(), Some("legacy-cloud-key"));
        assert!(!first.machine_id.is_empty());
        assert_eq!(first.machine_id, second.machine_id);
        let saved = read_config_at(&path).unwrap().unwrap();
        assert_eq!(saved["settings"]["language"], "zh-CN");
        assert_eq!(saved["settings"]["cloud"]["apiKey"], "legacy-cloud-key");
        assert_eq!(saved["machineId"], first.machine_id);
    }

    #[test]
    fn atomic_cloud_key_clear_preserves_other_settings_and_device_identity() {
        let temp = TempDir::new();
        let path = temp.0.join("config.json");
        write_config_at(
            &path,
            &serde_json::json!({
                "machineId":"stable-device",
                "settings":{"cloud":{"apiKey":"v1:enc:old"}, "language":"en"}
            }),
        )
        .unwrap();
        update_cloud_config_at(&path, |root| {
            cloud_settings_mut(root)?.insert("apiKey".to_owned(), serde_json::json!(""));
            Ok(())
        })
        .unwrap();
        let saved = read_config_at(&path).unwrap().unwrap();
        assert_eq!(saved["settings"]["cloud"]["apiKey"], "");
        assert_eq!(saved["settings"]["language"], "en");
        assert_eq!(saved["machineId"], "stable-device");
    }

    #[test]
    fn cloud_credentials_reject_control_characters_in_persisted_machine_id() {
        let temp = TempDir::new();
        let path = temp.0.join("config.json");
        write_config_at(
            &path,
            &json!({
                "machineId":"machine-1\r\nX-Injected: yes",
                "settings":{"cloud":{"apiKey":""}}
            }),
        )
        .unwrap();

        let result = read_cloud_credentials_at(&path, &temp.0);
        assert!(result.unwrap_err().contains("控制字符"));
    }

    #[test]
    fn cloud_credentials_withhold_malformed_legacy_key_for_explicit_relink() {
        for invalid_key in [
            format!("{}\r\nX-Injected: yes", "legacy-key"),
            "x".repeat(201),
        ] {
            let temp = TempDir::new();
            let path = temp.0.join("config.json");
            write_config_at(
                &path,
                &json!({
                    "machineId":"stable-device",
                    "settings":{"cloud":{"apiKey":invalid_key}}
                }),
            )
            .unwrap();

            let credentials = read_cloud_credentials_at(&path, &temp.0).unwrap();
            assert_eq!(credentials.api_key, None);
            assert!(credentials
                .api_key_error
                .as_deref()
                .unwrap()
                .contains("API 密钥"));
            assert_eq!(credentials.machine_id, "stable-device");
        }
    }
}
