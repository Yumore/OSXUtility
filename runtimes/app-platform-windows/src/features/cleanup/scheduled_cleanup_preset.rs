use app_core::error::AppError;
use app_core::scheduled_cleanup_preset::{
    parse_scheduled_cleanup_presets, ScheduledCleanupTaskPreset,
    ScheduledCleanupUninstallConfiguration, MAX_SCHEDULED_CLEANUP_PRESET_BYTES,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsScheduledCleanupPresetStore;

impl WindowsScheduledCleanupPresetStore {
    pub fn load_all(&self) -> Result<BTreeMap<String, ScheduledCleanupTaskPreset>, AppError> {
        let destination = preset_store_path()?;
        if !destination.exists() {
            migrate_legacy_presets(&destination)?;
        }
        let value = read_raw_presets(&destination)?;
        let bytes = serde_json::to_vec(&value)
            .map_err(|error| AppError::new(format!("序列化定时任务预设失败：{error}")))?;
        parse_scheduled_cleanup_presets(&bytes)
    }

    pub fn save_task(
        &self,
        task_name: &str,
        features: &std::collections::BTreeSet<&'static str>,
        uninstall_configuration: Option<&ScheduledCleanupUninstallConfiguration>,
    ) -> Result<(), AppError> {
        let destination = preset_store_path()?;
        if !destination.exists() {
            migrate_legacy_presets(&destination)?;
        }
        save_task_in(&destination, task_name, features, uninstall_configuration)
    }

    pub fn delete_task(&self, task_name: &str) -> Result<(), AppError> {
        let destination = preset_store_path()?;
        if !destination.exists() {
            migrate_legacy_presets(&destination)?;
        }
        delete_task_in(&destination, task_name)
    }
}

fn save_task_in(
    destination: &Path,
    task_name: &str,
    features: &std::collections::BTreeSet<&'static str>,
    uninstall_configuration: Option<&ScheduledCleanupUninstallConfiguration>,
) -> Result<(), AppError> {
    let mut value = read_raw_presets(destination)?;
    let object = value
        .as_object_mut()
        .ok_or_else(|| AppError::new("定时任务预设根节点不是 JSON 对象。"))?;
    let existing_key = object
        .keys()
        .find(|key| key.eq_ignore_ascii_case(task_name))
        .cloned();
    let mut preset = existing_key
        .as_ref()
        .and_then(|key| object.get(key))
        .and_then(serde_json::Value::as_object)
        .cloned()
        .unwrap_or_default();
    let supported_feature_names = [
        "clean",
        "empty_dirs",
        "shortcuts",
        "registry_cleanup",
        "uninstall_std",
    ];
    let preserved_unknown_features = preset
        .get("features")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .filter(|feature| !supported_feature_names.contains(feature))
        .map(str::to_owned)
        .collect::<std::collections::BTreeSet<_>>();
    let mut feature_names = features
        .iter()
        .map(|feature| (*feature).to_owned())
        .chain(preserved_unknown_features)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    feature_names.sort_unstable();
    preset.insert(
        "features".to_owned(),
        serde_json::Value::Array(
            feature_names
                .into_iter()
                .map(serde_json::Value::String)
                .collect(),
        ),
    );
    preset.insert(
        "updated_at".to_owned(),
        serde_json::Value::String(current_timestamp()),
    );
    if let Some(configuration) = uninstall_configuration {
        let mut uninstall = preset
            .get("uninstall_std")
            .and_then(serde_json::Value::as_object)
            .cloned()
            .unwrap_or_default();
        let existing_items = uninstall
            .get("items")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|item| {
                let object = item.as_object()?;
                let registry_path = object.get("reg")?.as_str()?.trim();
                (!registry_path.is_empty()).then(|| (registry_path.to_ascii_lowercase(), object))
            })
            .collect::<BTreeMap<_, _>>();
        let items = configuration
            .applications
            .iter()
            .map(|application| {
                let mut item = existing_items
                    .get(&application.registry_path.to_ascii_lowercase())
                    .map(|object| (*object).clone())
                    .unwrap_or_default();
                item.insert(
                    "name".to_owned(),
                    serde_json::Value::String(application.name.clone()),
                );
                item.insert(
                    "reg".to_owned(),
                    serde_json::Value::String(application.registry_path.clone()),
                );
                serde_json::Value::Object(item)
            })
            .collect::<Vec<_>>();
        uninstall.insert("items".to_owned(), serde_json::Value::Array(items));
        uninstall.insert(
            "prefer_silent".to_owned(),
            serde_json::Value::Bool(configuration.prefer_silent),
        );
        uninstall.insert(
            "timeout_sec".to_owned(),
            serde_json::Value::from(configuration.timeout_seconds.unwrap_or(1200)),
        );
        preset.insert(
            "uninstall_std".to_owned(),
            serde_json::Value::Object(uninstall),
        );
    }
    if let Some(existing_key) = existing_key {
        object.remove(&existing_key);
    }
    object.insert(task_name.to_owned(), serde_json::Value::Object(preset));
    let bytes = serde_json::to_vec_pretty(&value)
        .map_err(|error| AppError::new(format!("序列化定时任务预设失败：{error}")))?;
    parse_scheduled_cleanup_presets(&bytes)?;
    write_presets_atomically(destination, &bytes, true)
}

fn delete_task_in(destination: &Path, task_name: &str) -> Result<(), AppError> {
    let mut value = read_raw_presets(destination)?;
    let object = value
        .as_object_mut()
        .ok_or_else(|| AppError::new("定时任务预设根节点不是 JSON 对象。"))?;
    let existing_key = object
        .keys()
        .find(|key| key.eq_ignore_ascii_case(task_name))
        .cloned();
    let Some(existing_key) = existing_key else {
        return Ok(());
    };
    object.remove(&existing_key);
    let bytes = serde_json::to_vec_pretty(&value)
        .map_err(|error| AppError::new(format!("序列化定时任务预设失败：{error}")))?;
    write_presets_atomically(destination, &bytes, true)
}

fn current_timestamp() -> String {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let seconds = millis / 1000;
    let days = (seconds / 86_400) as i64;
    let day_seconds = (seconds % 86_400) as u64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = month_part + if month_part < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}Z",
        day_seconds / 3600,
        day_seconds % 3600 / 60,
        day_seconds % 60
    )
}

fn preset_store_path() -> Result<PathBuf, AppError> {
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| AppError::new("未设置有效的 LOCALAPPDATA，无法读取定时任务预设。"))?;
    Ok(local_app_data
        .join("AntiDefender")
        .join("Ccleaner")
        .join("scheduled_task_presets.json"))
}

fn migrate_legacy_presets(destination: &Path) -> Result<(), AppError> {
    let Some(executable_directory) = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
    else {
        return Ok(());
    };
    let locator = executable_directory.join("cdisk_cleaner_bootstrap.json");
    ensure_preset_path_safe(&locator)?;
    let source_directory = match std::fs::symlink_metadata(&locator) {
        Ok(metadata) if metadata.file_type().is_file() && metadata.len() <= 64 * 1024 => {
            let bytes = std::fs::read(&locator)
                .map_err(|error| AppError::new(format!("读取旧版配置目录定位文件失败：{error}")))?;
            let locator: serde_json::Value = serde_json::from_slice(&bytes)
                .map_err(|error| AppError::new(format!("解析旧版配置目录定位文件失败：{error}")))?;
            locator
                .get("config_dir")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|path| !path.is_empty())
                .map(|path| legacy_config_directory(path, &executable_directory))
                .unwrap_or_else(|| executable_directory.join("configs"))
        }
        Ok(_) => {
            return Err(AppError::new("旧版配置目录定位文件类型或大小无效。"));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            executable_directory.join("configs")
        }
        Err(error) => {
            return Err(AppError::new(format!(
                "检查旧版配置目录定位文件失败：{error}"
            )));
        }
    };
    let source = source_directory.join("scheduled_task_presets.json");
    import_legacy_preset_file(&source, destination)
}

fn import_legacy_preset_file(source: &Path, destination: &Path) -> Result<(), AppError> {
    if source == destination {
        return Ok(());
    }
    ensure_preset_path_safe(source)?;
    let metadata = match std::fs::symlink_metadata(source) {
        Ok(metadata) if metadata.file_type().is_file() => metadata,
        Ok(_) => return Err(AppError::new("旧版定时任务预设不是普通文件。")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(AppError::new(format!(
                "读取旧版定时任务预设信息失败：{error}"
            )));
        }
    };
    if metadata.len() > MAX_SCHEDULED_CLEANUP_PRESET_BYTES as u64 {
        return Err(AppError::new("旧版定时任务预设超过 4 MiB 限制。"));
    }
    let bytes = std::fs::read(source)
        .map_err(|error| AppError::new(format!("读取旧版定时任务预设失败：{error}")))?;
    parse_scheduled_cleanup_presets(&bytes)?;
    write_presets_atomically(destination, &bytes, false)
}

fn legacy_config_directory(value: &str, executable_directory: &Path) -> PathBuf {
    let expanded =
        expand_percent_environment_variables_with(value, |name| std::env::var(name).ok());
    let path = PathBuf::from(expanded);
    if path.is_absolute() {
        path
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| executable_directory.to_path_buf())
            .join(path)
    }
}

fn expand_percent_environment_variables_with(
    value: &str,
    mut lookup: impl FnMut(&str) -> Option<String>,
) -> String {
    let mut output = String::new();
    let mut characters = value.chars().peekable();
    while let Some(character) = characters.next() {
        if character != '%' {
            output.push(character);
            continue;
        }
        let mut name = String::new();
        let mut closed = false;
        for next in characters.by_ref() {
            if next == '%' {
                closed = true;
                break;
            }
            name.push(next);
        }
        if closed && !name.is_empty() {
            output.push_str(&lookup(&name).unwrap_or_else(|| format!("%{name}%")));
        } else {
            output.push('%');
            output.push_str(&name);
        }
    }
    output
}

fn read_raw_presets(path: &Path) -> Result<serde_json::Value, AppError> {
    ensure_preset_path_safe(path)?;
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() => metadata,
        Ok(_) => return Err(AppError::new("定时任务预设文件不是普通文件。")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(serde_json::Value::Object(serde_json::Map::new()));
        }
        Err(error) => return Err(AppError::new(format!("读取定时任务预设信息失败：{error}"))),
    };
    if metadata.len() > MAX_SCHEDULED_CLEANUP_PRESET_BYTES as u64 {
        return Err(AppError::new("定时任务预设文件超过 4 MiB 限制。"));
    }
    let bytes = std::fs::read(path)
        .map_err(|error| AppError::new(format!("读取定时任务预设失败：{error}")))?;
    parse_scheduled_cleanup_presets(&bytes)?;
    serde_json::from_slice(&bytes)
        .map_err(|error| AppError::new(format!("解析定时任务预设失败：{error}")))
}

fn write_presets_atomically(
    destination: &Path,
    bytes: &[u8],
    replace_existing: bool,
) -> Result<(), AppError> {
    let parent = destination
        .parent()
        .ok_or_else(|| AppError::new("定时任务预设文件缺少父目录。"))?;
    ensure_preset_path_safe(parent)?;
    std::fs::create_dir_all(parent)
        .map_err(|error| AppError::new(format!("创建定时任务预设目录失败：{error}")))?;
    ensure_preset_path_safe(parent)?;
    let temporary = parent.join(format!(
        "scheduled_task_presets-{}.tmp",
        app_core::operation_id::OperationId::new()
    ));
    ensure_preset_path_safe(&temporary)?;
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| AppError::new(format!("创建预设临时文件失败：{error}")))?;
    if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = std::fs::remove_file(&temporary);
        return Err(AppError::new(format!("写入定时任务预设失败：{error}")));
    }
    drop(file);
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };

        let source = temporary
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let target = destination
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let moved = unsafe {
            MoveFileExW(
                PCWSTR::from_raw(source.as_ptr()),
                PCWSTR::from_raw(target.as_ptr()),
                MOVEFILE_WRITE_THROUGH
                    | if replace_existing {
                        MOVEFILE_REPLACE_EXISTING
                    } else {
                        Default::default()
                    },
            )
        };
        if !moved.as_bool() {
            let error = std::io::Error::last_os_error();
            let _ = std::fs::remove_file(&temporary);
            return Err(AppError::new(format!("发布定时任务预设失败：{error}")));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let publish_result = if replace_existing {
            std::fs::rename(&temporary, destination)
        } else {
            std::fs::hard_link(&temporary, destination)
                .and_then(|()| std::fs::remove_file(&temporary))
        };
        publish_result.map_err(|error| {
            let _ = std::fs::remove_file(&temporary);
            AppError::new(format!("发布定时任务预设失败：{error}"))
        })
    }
}

fn ensure_preset_path_safe(path: &Path) -> Result<(), AppError> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
        use windows::Win32::Storage::FileSystem::{
            GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT,
        };

        for ancestor in path.ancestors() {
            let wide = ancestor
                .as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>();
            let attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
            if attributes == u32::MAX {
                let error = std::io::Error::last_os_error();
                if matches!(error.raw_os_error(), Some(code) if code == ERROR_FILE_NOT_FOUND.0 as i32 || code == ERROR_PATH_NOT_FOUND.0 as i32)
                {
                    continue;
                }
                return Err(AppError::new(format!(
                    "检查定时任务预设路径失败：{}：{error}",
                    ancestor.display()
                )));
            }
            if attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                return Err(AppError::new(format!(
                    "定时任务预设路径包含重解析点：{}",
                    ancestor.display()
                )));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        delete_task_in, expand_percent_environment_variables_with, import_legacy_preset_file,
        save_task_in, write_presets_atomically,
    };
    use app_core::scheduled_cleanup_preset::parse_scheduled_cleanup_presets;

    #[test]
    fn atomically_imports_and_preserves_legacy_preset_payload() {
        let temporary = std::env::temp_dir().join(format!(
            "antidefender-scheduled-presets-{}",
            app_core::operation_id::OperationId::new()
        ));
        let destination = temporary.join("scheduled_task_presets.json");
        let bytes = r#"{"C盘强力清理工具 - nightly":{"features":["clean","uninstall_std"],"uninstall_std":{"items":[{"name":"Keep","reg":"HKLM\\Software\\Keep"}]}}}"#
            .as_bytes();
        write_presets_atomically(&destination, bytes, false).unwrap();
        let restored = std::fs::read(&destination).unwrap();
        assert_eq!(restored.as_slice(), bytes);
        let parsed = parse_scheduled_cleanup_presets(&restored).unwrap();
        assert_eq!(
            parsed["C盘强力清理工具 - nightly"].uninstall_application_count,
            1
        );
        let _ = std::fs::remove_dir_all(temporary);
    }

    #[test]
    fn copies_legacy_preset_file_without_removing_the_source() {
        let temporary = std::env::temp_dir().join(format!(
            "antidefender-scheduled-presets-migration-{}",
            app_core::operation_id::OperationId::new()
        ));
        let source_directory = temporary.join("legacy");
        std::fs::create_dir_all(&source_directory).unwrap();
        let source = source_directory.join("scheduled_task_presets.json");
        let destination = temporary.join("rust").join("scheduled_task_presets.json");
        let bytes = r#"{"C盘强力清理工具 - keep":{"features":["clean"]}}"#.as_bytes();
        std::fs::write(&source, bytes).unwrap();

        import_legacy_preset_file(&source, &destination).unwrap();

        assert_eq!(std::fs::read(&source).unwrap(), bytes);
        assert_eq!(std::fs::read(&destination).unwrap(), bytes);
        let _ = std::fs::remove_dir_all(temporary);
    }

    #[test]
    fn updates_supported_fields_without_dropping_legacy_uninstall_data() {
        let temporary = std::env::temp_dir().join(format!(
            "antidefender-scheduled-presets-update-{}",
            app_core::operation_id::OperationId::new()
        ));
        let destination = temporary.join("scheduled_task_presets.json");
        let original = r#"{"C盘强力清理工具 - nightly":{"features":["clean","uninstall_std"],"uninstall_std":{"items":[{"name":"Keep","reg":"HKLM\\Software\\Keep"}],"prefer_silent":true,"timeout_sec":1200},"future_option":{"keep":true}}}"#
            .as_bytes();
        write_presets_atomically(&destination, original, false).unwrap();

        save_task_in(
            &destination,
            "C盘强力清理工具 - nightly",
            &std::collections::BTreeSet::from(["empty_dirs", "shortcuts", "uninstall_std"]),
            None,
        )
        .unwrap();
        let updated: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&destination).unwrap()).unwrap();
        let preset = &updated["C盘强力清理工具 - nightly"];
        assert_eq!(preset["features"][0], "empty_dirs");
        assert_eq!(preset["features"][1], "shortcuts");
        assert_eq!(preset["features"][2], "uninstall_std");
        assert_eq!(preset["uninstall_std"]["items"][0]["name"], "Keep");
        assert!(preset["uninstall_std"]["prefer_silent"].as_bool().unwrap());
        assert!(preset["future_option"]["keep"].as_bool().unwrap());

        delete_task_in(&destination, "c盘强力清理工具 - NIGHTLY").unwrap();
        let deleted: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&destination).unwrap()).unwrap();
        assert!(deleted.as_object().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(temporary);
    }

    #[test]
    fn expands_legacy_config_environment_tokens_and_preserves_unknown_tokens() {
        let expanded = expand_percent_environment_variables_with(
            "%LOCALAPPDATA%\\Ccleaner\\%UNKNOWN%",
            |name| (name == "LOCALAPPDATA").then(|| "C:\\Users\\Tester\\AppData".to_owned()),
        );
        assert_eq!(expanded, "C:\\Users\\Tester\\AppData\\Ccleaner\\%UNKNOWN%");
    }
}
