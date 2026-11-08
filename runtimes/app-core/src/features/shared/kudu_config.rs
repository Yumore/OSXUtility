use crate::kudu_cloud::validate_cloud_api_key;
use serde_json::{json, Map, Value};
use std::path::{Component, Path};

pub trait KuduSettingsProvider: Send + Sync {
    fn system_locale(&self) -> Option<String>;
    fn read_config(&self) -> Result<Option<Value>, String>;
    fn write_config(&self, config: &Value) -> Result<(), String>;

    /// Reads the existing Kudu Cloud identity and secret without exposing an encrypted value as
    /// if it were a usable API key. Platform stores should override this to decrypt Electron's
    /// safeStorage format and persist a missing machine id atomically.
    fn read_cloud_credentials(&self) -> Result<crate::kudu_cloud::KuduCloudCredentials, String> {
        let config = self.read_config()?.unwrap_or_else(|| json!({}));
        let machine_id = config
            .get("machineId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let stored_api_key = config
            .pointer("/settings/cloud/apiKey")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty());
        if stored_api_key.is_some_and(|value| value.starts_with("v1:enc:")) {
            return Err("当前 Kudu 设置存储不支持解密 Electron safeStorage 云密钥。".to_owned());
        }
        let (api_key, api_key_error) = match stored_api_key {
            Some(api_key) => match validate_cloud_api_key(api_key) {
                Ok(()) => (Some(api_key.to_owned()), None),
                Err(error) => (None, Some(error)),
            },
            None => (None, None),
        };
        Ok(crate::kudu_cloud::KuduCloudCredentials {
            machine_id,
            api_key,
            api_key_error,
        })
    }

    /// Stores the cloud API key using the platform-compatible encrypted format.
    fn store_cloud_api_key(&self, _api_key: &str) -> Result<(), String> {
        Err("当前 Kudu 设置存储不支持安全保存云密钥。".to_owned())
    }

    /// Clears only the local API key. Kudu Cloud's existing unlink action does not unregister
    /// the remote device.
    fn clear_cloud_api_key(&self) -> Result<(), String> {
        Err("当前 Kudu 设置存储不支持安全清除云密钥。".to_owned())
    }

    fn update_setting(&self, dotted_path: &str, value: Value) -> Result<Value, String> {
        let locale = self.system_locale();
        let current = self.read_config()?;
        let updated = update_config_setting(current, locale.as_deref(), dotted_path, value)?;
        self.write_config(&updated)?;
        Ok(updated)
    }
}

pub fn resolve_settings(config: Option<Value>) -> Result<Value, String> {
    resolve_settings_for_locale(config, None)
}

pub fn resolve_settings_for_locale(
    config: Option<Value>,
    system_locale: Option<&str>,
) -> Result<Value, String> {
    let default_language = if config.is_none() {
        match_locale_to_language(system_locale)
    } else {
        "en"
    };
    let mut settings = default_settings(default_language);
    let Some(config) = config else {
        return Ok(settings);
    };
    let Some(config) = config.as_object() else {
        return Err("Kudu config 顶层必须是 JSON 对象。".to_owned());
    };
    let Some(stored_settings) = config.get("settings") else {
        return Ok(settings);
    };
    let Some(stored_settings) = stored_settings.as_object() else {
        return Err("Kudu config 的 settings 字段必须是 JSON 对象。".to_owned());
    };
    merge_objects(
        settings.as_object_mut().expect("defaults are an object"),
        stored_settings,
    );
    Ok(redact_settings_for_display(settings))
}

pub fn update_config_setting(
    config: Option<Value>,
    system_locale: Option<&str>,
    dotted_path: &str,
    value: Value,
) -> Result<Value, String> {
    let segments = validate_setting_path(dotted_path)?;
    if contains_api_key_path(&segments) || contains_api_key_field(&value) {
        return Err("为保护云端凭据，Rust CLI 暂不允许通过 config set 写入 apiKey。".to_owned());
    }
    validate_supported_setting_update(&segments, &value)?;
    let default_language = if config.is_none() {
        match_locale_to_language(system_locale)
    } else {
        "en"
    };
    let mut settings = default_settings(default_language);
    let mut root = match config {
        Some(config) => config,
        None => json!({
            "machineId": "",
            "onboardingComplete": false,
            "windowState": null
        }),
    };
    let root_object = root
        .as_object_mut()
        .ok_or_else(|| "Kudu config 顶层必须是 JSON 对象。".to_owned())?;
    if let Some(stored_settings) = root_object.get("settings") {
        let stored_settings = stored_settings
            .as_object()
            .ok_or_else(|| "Kudu config 的 settings 字段必须是 JSON 对象。".to_owned())?;
        merge_objects(
            settings.as_object_mut().expect("defaults are an object"),
            stored_settings,
        );
        preserve_legacy_package_manager_selection(
            settings.as_object_mut().expect("defaults are an object"),
            stored_settings,
        );
    }
    set_nested_setting(&mut settings, &segments, value)?;
    root_object.entry("machineId").or_insert(json!(""));
    root_object
        .entry("onboardingComplete")
        .or_insert(json!(false));
    root_object.entry("windowState").or_insert(Value::Null);
    root_object.remove("stats");
    root_object.insert("settings".to_owned(), settings);
    Ok(root)
}

pub fn validate_kudu_exclusion(value: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() || value.len() > 32 * 1024 || value.chars().any(char::is_control) {
        return Err("排除项不能为空，且长度不得超过 32 KiB。".to_owned());
    }
    if value.contains("..") {
        return Err("排除项不能包含目录回退片段。".to_owned());
    }
    let bytes = value.as_bytes();
    let windows_drive_path =
        bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\';
    let unc_path = value.starts_with("\\\\")
        && bytes
            .get(2)
            .is_some_and(|character| character.is_ascii_alphanumeric());
    let unix_path = value.starts_with('/')
        && bytes
            .get(1)
            .is_some_and(|character| character.is_ascii_alphanumeric());
    let extension_glob = value.strip_prefix("*.").is_some_and(|extension| {
        !extension.is_empty()
            && extension
                .bytes()
                .all(|character| character.is_ascii_alphanumeric())
    });
    if !windows_drive_path && !unc_path && !unix_path && !extension_glob {
        return Err("排除项必须是绝对路径，或格式为 *.ext 的扩展名规则。".to_owned());
    }
    Ok(value.to_owned())
}

/// Validates a backup directory selected by the user.
///
/// An empty value restores Kudu's default backup location. Non-empty paths must be absolute and
/// cannot traverse to a parent directory, matching the fixed upstream settings IPC contract.
pub fn validate_kudu_backup_path(value: &str) -> Result<String, String> {
    if value.is_empty() {
        return Ok(String::new());
    }
    if value.encode_utf16().count() > 1000 || value.chars().any(char::is_control) {
        return Err("Kudu 备份目录长度无效或包含控制字符。".to_owned());
    }
    let path = Path::new(value);
    let bytes = value.as_bytes();
    let windows_drive_path = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    let unc_path = value
        .strip_prefix("\\\\")
        .and_then(|tail| tail.split_once('\\'))
        .is_some_and(|(server, share)| {
            server
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
                && share
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
        });
    let absolute = if value.starts_with(r"\\?\") {
        path.is_absolute()
    } else if value.starts_with("\\\\") {
        unc_path
    } else {
        path.is_absolute() || windows_drive_path
    };
    if !absolute
        || value.contains("..")
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Err("Kudu 备份目录必须是无目录回退片段的绝对路径。".to_owned());
    }
    Ok(value.to_owned())
}

fn validate_supported_setting_update(segments: &[&str], value: &Value) -> Result<(), String> {
    match segments {
        ["backupPath"] => {
            let path = value
                .as_str()
                .ok_or_else(|| "Kudu 备份目录必须是字符串。".to_owned())?;
            validate_kudu_backup_path(path)?;
        }
        ["backupMode"]
            if !value
                .as_str()
                .is_some_and(|mode| matches!(mode, "targeted" | "full")) =>
        {
            return Err("Kudu 注册表备份模式只能是 targeted 或 full。".to_owned());
        }
        ["cleaner", "protectRecycleBin"] if !value.is_boolean() => {
            return Err("Kudu cleaner.protectRecycleBin 设置必须是布尔值。".to_owned());
        }
        ["cloud", "shareThreatMonitor"] if !value.is_boolean() => {
            return Err("Kudu cloud.shareThreatMonitor 设置必须是布尔值。".to_owned());
        }
        ["showThreatNotifications"] if !value.is_boolean() => {
            return Err("Kudu showThreatNotifications 设置必须是布尔值。".to_owned());
        }
        _ => {}
    }
    Ok(())
}

fn preserve_legacy_package_manager_selection(
    settings: &mut Map<String, Value>,
    stored_settings: &Map<String, Value>,
) {
    if stored_settings.contains_key("windowsPackageManagers") {
        return;
    }
    let Some(legacy_manager) = stored_settings
        .get("windowsPackageManager")
        .and_then(Value::as_str)
        .filter(|manager| matches!(*manager, "winget" | "choco"))
    else {
        return;
    };
    settings.insert("windowsPackageManagers".to_owned(), json!([legacy_manager]));
}

fn validate_setting_path(path: &str) -> Result<Vec<&str>, String> {
    if path.is_empty() || path.len() > 256 {
        return Err("config set 键必须为 1..256 字节。".to_owned());
    }
    let segments = path.split('.').collect::<Vec<_>>();
    if segments.len() > 16
        || segments.iter().any(|segment| {
            segment.is_empty()
                || segment.chars().any(char::is_control)
                || matches!(*segment, "__proto__" | "constructor" | "prototype")
        })
    {
        return Err("config set 键路径无效。".to_owned());
    }
    Ok(segments)
}

fn contains_api_key_path(segments: &[&str]) -> bool {
    segments
        .iter()
        .any(|segment| segment.to_ascii_lowercase().contains("apikey"))
}

fn contains_api_key_field(value: &Value) -> bool {
    match value {
        Value::Object(object) => object.iter().any(|(key, value)| {
            key.to_ascii_lowercase().contains("apikey") || contains_api_key_field(value)
        }),
        Value::Array(items) => items.iter().any(contains_api_key_field),
        _ => false,
    }
}

fn set_nested_setting(settings: &mut Value, path: &[&str], value: Value) -> Result<(), String> {
    let Some((segment, remaining)) = path.split_first() else {
        return Err("config set 键路径不能为空。".to_owned());
    };
    let object = settings
        .as_object_mut()
        .ok_or_else(|| "config set 目标的上级设置必须是对象。".to_owned())?;
    if remaining.is_empty() {
        if let Some(existing) = object.get_mut(*segment) {
            if existing.is_object() && value.is_object() {
                merge_objects(
                    existing
                        .as_object_mut()
                        .expect("value was checked as an object"),
                    value.as_object().expect("value was checked as an object"),
                );
                return Ok(());
            }
            *existing = value;
        } else {
            object.insert((*segment).to_owned(), value);
        }
        return Ok(());
    }
    if !object.get(*segment).is_some_and(Value::is_object) {
        object.insert((*segment).to_owned(), Value::Object(Map::new()));
    }
    set_nested_setting(
        object
            .get_mut(*segment)
            .expect("the nested setting was inserted or already existed"),
        remaining,
        value,
    )
}

pub fn match_locale_to_language(locale: Option<&str>) -> &'static str {
    let Some(locale) = locale.map(str::trim).filter(|locale| !locale.is_empty()) else {
        return "en";
    };
    if locale.eq_ignore_ascii_case("zh-CN") {
        return "zh-CN";
    }
    if locale.eq_ignore_ascii_case("zh-TW") {
        return "zh-TW";
    }
    let base = locale
        .split(['-', '_'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if base == "zh" {
        return if locale.split(['-', '_']).skip(1).any(|part| {
            matches!(
                part.to_ascii_lowercase().as_str(),
                "hant" | "tw" | "hk" | "mo"
            )
        }) {
            "zh-TW"
        } else {
            "zh-CN"
        };
    }
    match base.as_str() {
        "nb" | "nn" => "no",
        "iw" => "he",
        "in" => "id",
        "en" => "en",
        "es" => "es",
        "fr" => "fr",
        "de" => "de",
        "pt" => "pt",
        "it" => "it",
        "ja" => "ja",
        "ko" => "ko",
        "ru" => "ru",
        "ar" => "ar",
        "hi" => "hi",
        "tr" => "tr",
        "nl" => "nl",
        "pl" => "pl",
        "da" => "da",
        "fi" => "fi",
        "cs" => "cs",
        "th" => "th",
        "vi" => "vi",
        "ms" => "ms",
        "uk" => "uk",
        "ro" => "ro",
        "el" => "el",
        "he" => "he",
        "hu" => "hu",
        _ => "en",
    }
}

pub fn redact_settings_for_display(mut settings: Value) -> Value {
    let Some(api_key) = settings
        .get_mut("cloud")
        .and_then(Value::as_object_mut)
        .and_then(|cloud| cloud.get_mut("apiKey"))
        .and_then(|api_key| api_key.as_str())
        .map(str::to_owned)
    else {
        return settings;
    };
    if api_key.is_empty() {
        return settings;
    }
    let display_value = if api_key.starts_with("v1:enc:") {
        "****".to_owned()
    } else {
        mask_api_key(&api_key)
    };
    if let Some(api_key) = settings
        .get_mut("cloud")
        .and_then(Value::as_object_mut)
        .and_then(|cloud| cloud.get_mut("apiKey"))
    {
        *api_key = Value::String(display_value);
    }
    settings
}

pub fn setting_at_path<'a>(settings: &'a Value, dotted_path: &str) -> Option<&'a Value> {
    let mut value = settings;
    for segment in dotted_path.split('.') {
        if segment.is_empty() {
            return None;
        }
        value = value.as_object()?.get(segment)?;
    }
    Some(value)
}

fn default_settings(language: &str) -> Value {
    json!({
        "theme": "system",
        "dashboardView": "simple",
        "language": language,
        "minimizeToTray": false,
        "showNotificationOnComplete": true,
        "showThreatNotifications": true,
        "runAtStartup": false,
        "autoUpdate": true,
        "autoRestart": true,
        "updateCheckIntervalHours": 4,
        "softwareUpdaterNotifications": true,
        "scheduleNudgeDismissed": false,
        "preferElevatedLaunch": false,
        "cleaner": {
            "skipRecentMinutes": 60,
            "secureDelete": false,
            "closeBrowsersBeforeClean": false,
            "createRestorePoint": false,
            "protectRecycleBin": true,
            "keepDeletionLog": false
        },
        "exclusions": [],
        "ignoredSoftwareUpdates": [],
        "ignoredDriverUpdates": [],
        "backupPath": "",
        "backupMode": "targeted",
        "schedule": {"enabled": false, "frequency": "weekly", "day": 1, "hour": 9},
        "schedules": [],
        "cloud": {
            "apiKey": "",
            "telemetryIntervalSec": 60,
            "shareDiskHealth": true,
            "shareProcessList": true,
            "shareThreatMonitor": true,
            "allowRemotePower": false,
            "allowRemoteCleanup": false,
            "allowRemoteInstalls": false,
            "allowRemoteConfig": false
        },
        "windowsPackageManager": "winget",
        "windowsPackageManagers": ["winget", "choco", "scoop", "npm"],
        "gameMode": {
            "enabledOptimizations": [
                "svc-wsearch",
                "svc-sysmain",
                "proc-kill-updaters",
                "mem-clear-standby",
                "sys-focus-assist",
                "sys-power-plan",
                "sys-prevent-sleep",
                "sys-disable-game-bar",
                "sys-disable-fse-opt",
                "net-flush-dns"
            ],
            "customProcessKillList": [],
            "autoDetect": false,
            "autoDeactivate": true,
            "customGameProcesses": []
        },
        "registryIgnoredTweaks": [],
        "malwareAllowlist": []
    })
}

fn merge_objects(target: &mut Map<String, Value>, source: &Map<String, Value>) {
    for (key, source_value) in source {
        if matches!(key.as_str(), "__proto__" | "constructor" | "prototype") {
            continue;
        }
        match (target.get_mut(key), source_value) {
            (Some(Value::Object(target_child)), Value::Object(source_child)) => {
                merge_objects(target_child, source_child);
            }
            (_, source_value) => {
                target.insert(key.clone(), source_value.clone());
            }
        }
    }
}

fn mask_api_key(api_key: &str) -> String {
    let characters = api_key.chars().collect::<Vec<_>>();
    if characters.len() >= 16 {
        let suffix = characters[characters.len() - 4..]
            .iter()
            .collect::<String>();
        format!("****{suffix}")
    } else {
        "****".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        match_locale_to_language, resolve_settings, resolve_settings_for_locale, setting_at_path,
        update_config_setting,
    };
    use serde_json::json;

    #[test]
    fn settings_merge_overrides_nested_defaults_and_preserves_other_defaults() {
        let settings = resolve_settings(Some(json!({
            "settings": {
                "cleaner": {"secureDelete": true},
                "language": "zh-CN"
            }
        })))
        .unwrap();
        assert_eq!(
            setting_at_path(&settings, "cleaner.secureDelete"),
            Some(&json!(true))
        );
        assert_eq!(
            setting_at_path(&settings, "cleaner.skipRecentMinutes"),
            Some(&json!(60))
        );
        assert_eq!(
            setting_at_path(&settings, "language"),
            Some(&json!("zh-CN"))
        );
        assert_eq!(setting_at_path(&settings, "theme"), Some(&json!("system")));
    }

    #[test]
    fn settings_redact_plaintext_and_encrypted_api_keys() {
        let long = resolve_settings(Some(json!({
            "settings": {"cloud": {"apiKey": "0123456789abcdef"}}
        })))
        .unwrap();
        assert_eq!(
            setting_at_path(&long, "cloud.apiKey"),
            Some(&json!("****cdef"))
        );

        let encrypted = resolve_settings(Some(json!({
            "settings": {"cloud": {"apiKey": "v1:enc:ciphertext"}}
        })))
        .unwrap();
        assert_eq!(
            setting_at_path(&encrypted, "cloud.apiKey"),
            Some(&json!("****"))
        );

        let unicode = resolve_settings(Some(json!({
            "settings": {"cloud": {"apiKey": "授权授权授权授权授权授权授权授权授权"}}
        })))
        .unwrap();
        assert_eq!(
            setting_at_path(&unicode, "cloud.apiKey"),
            Some(&json!("****授权授权"))
        );
    }

    #[test]
    fn settings_reject_invalid_shapes_and_ignore_prototype_keys() {
        assert!(resolve_settings(Some(json!([]))).is_err());
        assert!(resolve_settings(Some(json!({"settings": []}))).is_err());
        let settings = resolve_settings(Some(json!({
            "settings": {"__proto__": {"polluted": true}}
        })))
        .unwrap();
        assert_eq!(setting_at_path(&settings, "__proto__.polluted"), None);
    }

    #[test]
    fn exclusion_validation_matches_legacy_absolute_path_and_extension_rules() {
        use super::validate_kudu_exclusion;

        for value in [
            r"C:\Users\Test\Downloads",
            r"\\server\share\folder",
            "/home/test/downloads",
            "*.tmp",
        ] {
            assert_eq!(validate_kudu_exclusion(value).unwrap(), value);
        }
        assert!(validate_kudu_exclusion("relative\\folder").is_err());
        assert!(validate_kudu_exclusion(r"C:\Users\..\Windows").is_err());
        assert!(validate_kudu_exclusion("*.zip.tmp").is_err());
        assert!(validate_kudu_exclusion("C:\\folder\0name").is_err());
    }

    #[test]
    fn backup_directory_requires_a_safe_absolute_path_or_empty_default() {
        use super::validate_kudu_backup_path;

        assert_eq!(validate_kudu_backup_path("").unwrap(), "");
        assert_eq!(
            validate_kudu_backup_path(r"D:\Kudu Backups\Registry").unwrap(),
            r"D:\Kudu Backups\Registry"
        );
        assert_eq!(
            validate_kudu_backup_path(r"\\server\share\Kudu").unwrap(),
            r"\\server\share\Kudu"
        );
        assert!(validate_kudu_backup_path(r"relative\Kudu Backups").is_err());
        assert!(validate_kudu_backup_path(r"\\server").is_err());
        assert!(validate_kudu_backup_path(r"D:\Kudu\..\Windows").is_err());
        assert!(validate_kudu_backup_path(&"x".repeat(1001)).is_err());
        assert!(validate_kudu_backup_path(r"D:\folder..backup").is_err());
        assert!(validate_kudu_backup_path("D:\\Kudu\0Backups").is_err());
    }

    #[test]
    fn backup_setting_updates_validate_values_and_preserve_unknown_and_encrypted_fields() {
        let original = json!({
            "machineId": "stable-machine-id",
            "settings": {
                "backupPath": "",
                "backupMode": "targeted",
                "cloud": { "apiKey": "v1:enc:opaque-ciphertext" },
                "futureSetting": { "keep": true }
            }
        });
        let with_path = update_config_setting(
            Some(original),
            None,
            "backupPath",
            json!(r"D:\Kudu Backups"),
        )
        .unwrap();
        let updated =
            update_config_setting(Some(with_path), None, "backupMode", json!("full")).unwrap();

        assert_eq!(updated["machineId"], "stable-machine-id");
        assert_eq!(updated["settings"]["backupPath"], r"D:\Kudu Backups");
        assert_eq!(updated["settings"]["backupMode"], "full");
        assert_eq!(
            updated["settings"]["cloud"]["apiKey"],
            "v1:enc:opaque-ciphertext"
        );
        assert_eq!(updated["settings"]["futureSetting"]["keep"], true);
        assert!(update_config_setting(
            Some(updated.clone()),
            None,
            "backupPath",
            json!(r"relative\folder")
        )
        .is_err());
        assert!(
            update_config_setting(Some(updated.clone()), None, "backupMode", json!("partial"))
                .is_err()
        );
        assert!(update_config_setting(Some(updated), None, "backupMode", json!(true)).is_err());
    }

    #[test]
    fn fresh_settings_follow_the_supported_os_locale_mapping() {
        assert_eq!(match_locale_to_language(Some("zh-Hant-TW")), "zh-TW");
        assert_eq!(match_locale_to_language(Some("zh-Hans")), "zh-CN");
        assert_eq!(match_locale_to_language(Some("nb-NO")), "no");
        assert_eq!(match_locale_to_language(Some("iw-IL")), "he");
        assert_eq!(match_locale_to_language(Some("in-ID")), "id");
        assert_eq!(match_locale_to_language(Some("xx-YY")), "en");
        let settings = resolve_settings_for_locale(None, Some("fr-FR")).unwrap();
        assert_eq!(setting_at_path(&settings, "language"), Some(&json!("fr")));
        let stored =
            resolve_settings_for_locale(Some(json!({"settings":{"theme":"dark"}})), Some("fr-FR"))
                .unwrap();
        assert_eq!(setting_at_path(&stored, "language"), Some(&json!("en")));
    }

    #[test]
    fn setting_update_preserves_store_metadata_encrypted_keys_and_unknown_fields() {
        let config = json!({
            "machineId": "machine-1",
            "onboardingComplete": true,
            "windowState": null,
            "stats": {"legacy": true},
            "customTopLevel": "preserved",
            "settings": {
                "theme": "system",
                "cloud": {"apiKey": "v1:enc:opaque", "shareDiskHealth": true},
                "customSetting": 42
            }
        });
        let updated =
            update_config_setting(Some(config), None, "cloud.shareDiskHealth", json!(false))
                .unwrap();
        assert_eq!(updated["machineId"], "machine-1");
        assert_eq!(updated["customTopLevel"], "preserved");
        assert!(updated.get("stats").is_none());
        assert_eq!(updated["settings"]["cloud"]["apiKey"], "v1:enc:opaque");
        assert_eq!(updated["settings"]["cloud"]["shareDiskHealth"], false);
        assert_eq!(updated["settings"]["cleaner"]["skipRecentMinutes"], 60);
        assert_eq!(updated["settings"]["customSetting"], 42);
    }

    #[test]
    fn threat_preferences_default_true_validate_booleans_and_preserve_cloud_credentials() {
        let defaults = resolve_settings(Some(json!({ "settings": {} }))).unwrap();
        assert_eq!(defaults["showThreatNotifications"], true);
        assert_eq!(defaults["cloud"]["shareThreatMonitor"], true);

        let original = json!({
            "machineId": "machine-1",
            "settings": {
                "showThreatNotifications": true,
                "cloud": {
                    "apiKey": "v1:enc:opaque-ciphertext",
                    "shareThreatMonitor": true,
                    "telemetryIntervalSec": 120
                },
                "futureSetting": { "keep": true }
            }
        });
        let updated = update_config_setting(
            Some(original.clone()),
            None,
            "cloud.shareThreatMonitor",
            json!(false),
        )
        .unwrap();
        let updated =
            update_config_setting(Some(updated), None, "showThreatNotifications", json!(false))
                .unwrap();

        assert_eq!(updated["settings"]["showThreatNotifications"], false);
        assert_eq!(updated["settings"]["cloud"]["shareThreatMonitor"], false);
        assert_eq!(updated["settings"]["cloud"]["telemetryIntervalSec"], 120);
        assert_eq!(
            updated["settings"]["cloud"]["apiKey"],
            "v1:enc:opaque-ciphertext"
        );
        assert_eq!(updated["settings"]["futureSetting"]["keep"], true);

        assert!(update_config_setting(
            Some(original.clone()),
            None,
            "cloud.shareThreatMonitor",
            json!("false")
        )
        .is_err());
        assert!(
            update_config_setting(Some(original), None, "showThreatNotifications", json!(1))
                .is_err()
        );
    }

    #[test]
    fn setting_update_builds_a_fresh_store_with_locale_defaults() {
        let updated =
            update_config_setting(None, Some("fr-FR"), "cleaner.secureDelete", json!(true))
                .unwrap();
        assert_eq!(updated["settings"]["language"], "fr");
        assert_eq!(updated["settings"]["cleaner"]["secureDelete"], true);
        assert_eq!(updated["onboardingComplete"], false);
    }

    #[test]
    fn setting_update_preserves_legacy_package_manager_migration() {
        let updated = update_config_setting(
            Some(json!({
                "settings": {
                    "windowsPackageManager": "choco"
                }
            })),
            None,
            "theme",
            json!("dark"),
        )
        .unwrap();
        assert_eq!(
            updated["settings"]["windowsPackageManagers"],
            json!(["choco"])
        );
        assert_eq!(updated["machineId"], "");
        assert_eq!(updated["onboardingComplete"], false);
        assert!(updated["windowState"].is_null());
    }

    #[test]
    fn setting_update_rejects_secrets_and_unsafe_paths_but_matches_legacy_type_updates() {
        let config = Some(json!({"settings":{"theme":"system", "cloud":{"apiKey":""}}}));
        assert!(
            update_config_setting(config.clone(), None, "cloud.apiKey", json!("secret-value"))
                .unwrap_err()
                .contains("apiKey")
        );
        assert!(
            update_config_setting(config.clone(), None, "__proto__.polluted", json!(true)).is_err()
        );
        let scalar_update =
            update_config_setting(config.clone(), None, "theme", json!(true)).unwrap();
        assert_eq!(scalar_update["settings"]["theme"], true);
        let nested_update =
            update_config_setting(config, None, "theme.color", json!("blue")).unwrap();
        assert_eq!(nested_update["settings"]["theme"]["color"], "blue");
    }
}
