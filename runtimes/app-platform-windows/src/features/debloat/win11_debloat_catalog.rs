use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use app_core::error::AppError;
use app_core::win11_debloat::{
    parse_win11_debloat_app_catalog, parse_win11_debloat_catalog,
    parse_win11_debloat_config_profile, parse_win11_debloat_default_settings,
    Win11DebloatCatalogProvider, Win11DebloatSystemStateSnapshot, MAX_WIN11_DEBLOAT_CONFIG_BYTES,
};
use app_core::win11_debloat_regfile::{
    parse_win11_debloat_regfile, Win11DebloatRegistryOperation, MAX_WIN11_DEBLOAT_REGFILE_BYTES,
};
use app_core::win11_debloat_state::{
    Win11DebloatSystemFeatureState, Win11DebloatSystemStateContext,
    WIN11_DEBLOAT_SPECIAL_FEATURE_IDS,
};

pub use app_core::win11_debloat::Win11DebloatResources;

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsWin11DebloatCatalog;

impl WindowsWin11DebloatCatalog {
    pub fn load(&self) -> Result<Win11DebloatResources, AppError> {
        let config_directory = locate_config_directory()?;
        load_resources_from_directory(&config_directory)
    }

    pub fn last_used_settings_path(&self) -> Result<PathBuf, AppError> {
        let legacy = locate_config_directory()?.join("LastUsedSettings.json");
        Ok(match user_data_last_used_settings_path() {
            Ok(user_data) => select_last_used_settings_path(&user_data, &legacy),
            Err(_) => legacy,
        })
    }

    pub fn save_last_used_settings(
        &self,
        json: &str,
        resources: &Win11DebloatResources,
    ) -> Result<PathBuf, AppError> {
        if json.len() > MAX_WIN11_DEBLOAT_CONFIG_BYTES {
            return Err(AppError::new("Win11Debloat 最近设置超过 4 MiB 限制。"));
        }
        parse_win11_debloat_config_profile(json, &resources.catalog, &resources.apps)?;
        let config_directory = locate_config_directory()?;
        ensure_no_reparse_ancestors(&config_directory)?;
        let legacy_destination = config_directory.join("LastUsedSettings.json");
        let user_destination = match user_data_last_used_settings_path() {
            Ok(path) => path,
            Err(user_path_error) => {
                ensure_last_used_settings_target_safe(&legacy_destination)?;
                write_last_used_settings_atomically(&legacy_destination, json.as_bytes())
                    .map_err(|legacy_error| {
                        AppError::new(format!(
                            "用户数据目录不可用（{user_path_error}）；保存到旧设置目录也失败（{legacy_error}）。"
                        ))
                    })?;
                return Ok(legacy_destination);
            }
        };
        write_last_used_settings_with_fallback(
            &legacy_destination,
            &user_destination,
            json.as_bytes(),
        )
    }
}

impl Win11DebloatCatalogProvider for WindowsWin11DebloatCatalog {
    fn load_resources(&self) -> Result<Win11DebloatResources, AppError> {
        WindowsWin11DebloatCatalog::load(self)
    }

    fn read_system_state(
        &self,
        resources: &Win11DebloatResources,
        context: Win11DebloatSystemStateContext,
    ) -> Result<Win11DebloatSystemStateSnapshot, AppError> {
        let registry_feature_states = resources
            .catalog
            .features
            .iter()
            .filter(|feature| {
                feature.registry_key.is_some()
                    && !WIN11_DEBLOAT_SPECIAL_FEATURE_IDS
                        .iter()
                        .any(|id| id.eq_ignore_ascii_case(&feature.id))
            })
            .map(|feature| {
                let state =
                    crate::is_win11_debloat_registry_feature_applied(&feature.id, resources)
                        .map_err(|error| error.to_string());
                (
                    feature.id.clone(),
                    Win11DebloatSystemFeatureState::from_applied_result(state),
                )
            })
            .collect();
        Ok(Win11DebloatSystemStateSnapshot {
            registry_feature_states,
            special_feature_states: crate::detect_win11_debloat_special_feature_states(context),
        })
    }

    fn last_used_settings_path(&self) -> Result<PathBuf, AppError> {
        WindowsWin11DebloatCatalog::last_used_settings_path(self)
    }

    fn save_last_used_settings(
        &self,
        json: &str,
        resources: &Win11DebloatResources,
    ) -> Result<PathBuf, AppError> {
        WindowsWin11DebloatCatalog::save_last_used_settings(self, json, resources)
    }
}

fn user_data_last_used_settings_path() -> Result<PathBuf, AppError> {
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| AppError::new("未设置 LOCALAPPDATA，无法保存 Win11Debloat 最近设置。"))?;
    if !local_app_data.is_absolute() {
        return Err(AppError::new("LOCALAPPDATA 必须是绝对路径。"));
    }
    Ok(local_app_data
        .join("AntiDefender")
        .join("Win11Debloat")
        .join("LastUsedSettings.json"))
}

fn select_last_used_settings_path(user_data: &Path, legacy: &Path) -> PathBuf {
    if user_data.exists() || !legacy.exists() {
        user_data.to_path_buf()
    } else {
        legacy.to_path_buf()
    }
}

fn write_last_used_settings_with_fallback(
    legacy_destination: &Path,
    user_destination: &Path,
    bytes: &[u8],
) -> Result<PathBuf, AppError> {
    if user_destination.exists() {
        ensure_last_used_settings_target_safe(user_destination)?;
        write_last_used_settings_atomically(user_destination, bytes)?;
        return Ok(user_destination.to_path_buf());
    }
    ensure_last_used_settings_target_safe(legacy_destination)?;
    match write_last_used_settings_atomically(legacy_destination, bytes) {
        Ok(()) => Ok(legacy_destination.to_path_buf()),
        Err(legacy_error) => {
            if user_destination == legacy_destination {
                return Err(legacy_error);
            }
            let parent = user_destination
                .parent()
                .ok_or_else(|| AppError::new("Win11Debloat 用户设置目录无效。"))?;
            ensure_no_reparse_ancestors(parent)?;
            std::fs::create_dir_all(parent).map_err(|error| {
                AppError::new(format!("创建 Win11Debloat 用户设置目录失败：{error}"))
            })?;
            ensure_no_reparse_ancestors(parent)?;
            write_last_used_settings_atomically(user_destination, bytes).map_err(|user_error| {
                AppError::new(format!(
                    "旧设置目录不可写（{legacy_error}）；保存到用户数据目录也失败（{user_error}）。"
                ))
            })?;
            Ok(user_destination.to_path_buf())
        }
    }
}

fn locate_config_directory() -> Result<PathBuf, AppError> {
    let executable = std::env::current_exe()
        .map_err(|error| AppError::new(format!("无法定位 AntiDefender 程序目录：{error}")))?;
    let working_directory = std::env::current_dir().ok();
    let roots = executable
        .ancestors()
        .map(Path::to_path_buf)
        .chain(working_directory)
        .collect::<Vec<_>>();
    for root in roots {
        for relative in [
            Path::new("runtimes/win11Debloat/Config"),
            Path::new("scripts/thirdParty/win11Debloat/Config"),
            Path::new("Win11Debloat/Config"),
        ] {
            let directory = root.join(relative);
            if has_required_files(&directory) {
                return Ok(directory);
            }
        }
    }
    Err(AppError::new(
        "没有找到 Win11Debloat 的 Features.json、Apps.json 和 DefaultSettings.json 配置目录。",
    ))
}

fn has_required_files(directory: &Path) -> bool {
    ["Features.json", "Apps.json", "DefaultSettings.json"]
        .into_iter()
        .all(|filename| directory.join(filename).is_file())
}

fn load_resources_from_directory(directory: &Path) -> Result<Win11DebloatResources, AppError> {
    let features = read_bounded_config(directory, "Features.json")?;
    let apps = read_bounded_config(directory, "Apps.json")?;
    let defaults = read_bounded_config(directory, "DefaultSettings.json")?;
    let catalog = parse_win11_debloat_catalog(&features)?;
    let apps = parse_win11_debloat_app_catalog(&apps)?;
    let defaults = parse_win11_debloat_default_settings(&defaults)?;
    let regfiles = directory
        .parent()
        .map(|root| root.join("Regfiles"))
        .ok_or_else(|| AppError::new("Win11Debloat 配置目录缺少资源根目录。"))?;
    let mut registry_files = load_registry_file_directory(&regfiles, "")?;
    let undo_files = load_registry_file_directory(&regfiles.join("Undo"), "Undo/")?;
    registry_files.extend(undo_files);
    let sysprep_files = load_registry_file_directory(&regfiles.join("Sysprep"), "Sysprep/")?;
    registry_files.extend(sysprep_files);
    let sysprep_undo_files =
        load_registry_file_directory(&regfiles.join("Sysprep/Undo"), "Sysprep/Undo/")?;
    registry_files.extend(sysprep_undo_files);
    for feature in &catalog.features {
        if feature
            .registry_key
            .as_ref()
            .is_some_and(|name| !registry_file_exists(&registry_files, name))
        {
            return Err(AppError::new(format!(
                "Win11Debloat 功能 {} 缺少注册表文件 {}。",
                feature.id,
                feature.registry_key.as_deref().unwrap_or_default()
            )));
        }
        if feature.registry_undo_key.as_ref().is_some_and(|name| {
            !registry_file_exists(&registry_files, &format!("Undo/{name}"))
                && !registry_file_exists(&registry_files, name)
        }) {
            return Err(AppError::new(format!(
                "Win11Debloat 功能 {} 缺少撤销注册表文件 {}。",
                feature.id,
                feature.registry_undo_key.as_deref().unwrap_or_default()
            )));
        }
    }
    Ok(Win11DebloatResources {
        catalog,
        apps,
        defaults,
        registry_files,
    })
}

fn registry_file_exists(
    files: &BTreeMap<String, Vec<Win11DebloatRegistryOperation>>,
    name: &str,
) -> bool {
    files
        .keys()
        .any(|filename| filename.eq_ignore_ascii_case(name))
}

fn load_registry_file_directory(
    directory: &Path,
    prefix: &str,
) -> Result<BTreeMap<String, Vec<Win11DebloatRegistryOperation>>, AppError> {
    let mut files = BTreeMap::new();
    match std::fs::symlink_metadata(directory) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(files),
        Err(error) => {
            return Err(AppError::new(format!(
                "读取 Win11Debloat 注册表目录失败：{}：{error}",
                directory.display()
            )));
        }
        Ok(metadata) if !metadata.is_dir() => {
            return Err(AppError::new(format!(
                "Win11Debloat 注册表资源路径不是目录：{}。",
                directory.display()
            )));
        }
        Ok(_) => {}
    }
    ensure_no_reparse_ancestors(directory)?;
    let entries = std::fs::read_dir(directory).map_err(|error| {
        AppError::new(format!(
            "读取 Win11Debloat 注册表文件目录失败：{}：{error}",
            directory.display()
        ))
    })?;
    for entry in entries {
        let entry = entry
            .map_err(|error| AppError::new(format!("枚举 Win11Debloat 注册表文件失败：{error}")))?;
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("reg") {
            continue;
        }
        let filename = path
            .file_name()
            .and_then(|filename| filename.to_str())
            .filter(|filename| {
                filename.len() <= 160
                    && filename.chars().all(|character| {
                        character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.')
                    })
            })
            .ok_or_else(|| AppError::new("Win11Debloat 注册表文件名无效。"))?;
        let bytes = read_bounded_file(&path, MAX_WIN11_DEBLOAT_REGFILE_BYTES)?;
        let contents = decode_registry_file(&bytes, &path)?;
        let operations = parse_win11_debloat_regfile(&contents).map_err(|error| {
            AppError::new(format!(
                "解析 Win11Debloat 注册表文件失败：{}：{error}",
                path.display()
            ))
        })?;
        files.insert(format!("{prefix}{filename}"), operations);
    }
    Ok(files)
}

fn decode_registry_file(bytes: &[u8], path: &Path) -> Result<String, AppError> {
    if bytes.starts_with(&[0xff, 0xfe]) {
        if bytes.len() % 2 != 0 {
            return Err(AppError::new(format!(
                "Win11Debloat UTF-16 注册表文件长度无效：{}。",
                path.display()
            )));
        }
        let words = bytes[2..]
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect::<Vec<_>>();
        return String::from_utf16(&words).map_err(|error| {
            AppError::new(format!(
                "解码 Win11Debloat UTF-16 注册表文件失败：{}：{error}",
                path.display()
            ))
        });
    }
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    String::from_utf8(bytes.to_vec()).map_err(|error| {
        AppError::new(format!(
            "解码 Win11Debloat UTF-8 注册表文件失败：{}：{error}",
            path.display()
        ))
    })
}

fn read_bounded_file(path: &Path, maximum_bytes: usize) -> Result<Vec<u8>, AppError> {
    ensure_no_reparse_ancestors(path)?;
    let metadata = std::fs::symlink_metadata(path).map_err(|error| {
        AppError::new(format!(
            "读取 Win11Debloat 资源失败：{}：{error}",
            path.display()
        ))
    })?;
    if !metadata.file_type().is_file() || metadata.len() > maximum_bytes as u64 {
        return Err(AppError::new(format!(
            "Win11Debloat 资源不是受限大小的普通文件：{}。",
            path.display()
        )));
    }
    let bytes = std::fs::read(path).map_err(|error| {
        AppError::new(format!(
            "读取 Win11Debloat 资源失败：{}：{error}",
            path.display()
        ))
    })?;
    if bytes.len() > maximum_bytes {
        return Err(AppError::new(format!(
            "Win11Debloat 资源超过大小限制：{}。",
            path.display()
        )));
    }
    Ok(bytes)
}

fn read_bounded_config(directory: &Path, filename: &str) -> Result<String, AppError> {
    let path = directory.join(filename);
    let bytes = read_bounded_file(&path, MAX_WIN11_DEBLOAT_CONFIG_BYTES)?;
    String::from_utf8(bytes).map_err(|error| {
        AppError::new(format!(
            "读取 Win11Debloat 配置编码失败：{}：{error}",
            path.display()
        ))
    })
}

fn ensure_no_reparse_ancestors(path: &Path) -> Result<(), AppError> {
    let mut current = Some(path);
    while let Some(component) = current {
        if let Ok(metadata) = std::fs::symlink_metadata(component) {
            if metadata.file_type().is_symlink() || is_windows_reparse_point(&metadata) {
                return Err(AppError::new(format!(
                    "Win11Debloat 配置路径经过重解析点：{}。",
                    component.display()
                )));
            }
        }
        current = component.parent();
    }
    Ok(())
}

fn write_last_used_settings_atomically(destination: &Path, bytes: &[u8]) -> Result<(), AppError> {
    #[cfg(windows)]
    {
        use std::io::Write;
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };

        ensure_last_used_settings_target_safe(destination)?;
        let parent = destination
            .parent()
            .ok_or_else(|| AppError::new("Win11Debloat 最近设置文件缺少父目录。"))?;
        let temporary = parent.join(format!(
            "LastUsedSettings-{}.tmp",
            app_core::operation_id::OperationId::new()
        ));
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
            .map_err(|error| {
                AppError::new(format!("创建 Win11Debloat 最近设置临时文件失败：{error}"))
            })?;
        if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
            drop(file);
            let _ = std::fs::remove_file(&temporary);
            return Err(AppError::new(format!(
                "写入 Win11Debloat 最近设置失败：{error}"
            )));
        }
        drop(file);
        if let Err(error) = ensure_last_used_settings_target_safe(destination) {
            let _ = std::fs::remove_file(&temporary);
            return Err(error);
        }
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
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if !moved.as_bool() {
            let error = std::io::Error::last_os_error();
            let _ = std::fs::remove_file(&temporary);
            return Err(AppError::new(format!(
                "保存 Win11Debloat 最近设置失败：{error}"
            )));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (destination, bytes);
        Err(AppError::new("Win11Debloat 最近设置保存仅支持 Windows。"))
    }
}

fn ensure_last_used_settings_target_safe(destination: &Path) -> Result<(), AppError> {
    ensure_no_reparse_ancestors(destination)?;
    match std::fs::symlink_metadata(destination) {
        Ok(metadata)
            if metadata.file_type().is_file()
                && metadata.len() <= MAX_WIN11_DEBLOAT_CONFIG_BYTES as u64 =>
        {
            Ok(())
        }
        Ok(_) => Err(AppError::new(
            "Win11Debloat 最近设置目标必须是 4 MiB 内的普通文件。",
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(AppError::new(format!(
            "检查 Win11Debloat 最近设置目标失败：{error}"
        ))),
    }
}

#[cfg(windows)]
fn is_windows_reparse_point(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_windows_reparse_point(_metadata: &std::fs::Metadata) -> bool {
    false
}

#[cfg(all(test, windows))]
mod tests {
    use super::{
        load_resources_from_directory, locate_config_directory, select_last_used_settings_path,
        write_last_used_settings_atomically, write_last_used_settings_with_fallback,
    };

    #[test]
    fn saved_settings_writer_atomically_creates_and_replaces_the_legacy_file() {
        let directory = std::env::temp_dir().join(format!(
            "win11-debloat-saved-settings-{}",
            app_core::operation_id::OperationId::new()
        ));
        std::fs::create_dir_all(&directory).expect("create isolated settings directory");
        let path = directory.join("LastUsedSettings.json");
        write_last_used_settings_atomically(&path, br#"{"Version":"1.0","Settings":[]}"#)
            .expect("create saved settings");
        write_last_used_settings_atomically(
            &path,
            br#"{"Version":"1.0","Settings":[{"Name":"F","Value":true}]}"#,
        )
        .expect("replace saved settings");
        assert_eq!(
            std::fs::read_to_string(&path).expect("read saved settings"),
            r#"{"Version":"1.0","Settings":[{"Name":"F","Value":true}]}"#
        );
        std::fs::remove_dir_all(directory).expect("remove isolated settings directory");
    }

    #[test]
    fn saved_settings_fall_back_to_user_data_when_legacy_directory_is_unavailable() {
        let directory = std::env::temp_dir().join(format!(
            "win11-debloat-saved-settings-fallback-{}",
            app_core::operation_id::OperationId::new()
        ));
        let legacy = directory
            .join("missing-install-root")
            .join("Config")
            .join("LastUsedSettings.json");
        let user_data = directory
            .join("LocalAppData")
            .join("AntiDefender")
            .join("Win11Debloat")
            .join("LastUsedSettings.json");
        let bytes = br#"{"Version":"1.0","Settings":[]}"#;
        assert_eq!(
            write_last_used_settings_with_fallback(&legacy, &user_data, bytes)
                .expect("save using user-data fallback"),
            user_data
        );
        assert_eq!(
            std::fs::read(&user_data).expect("read fallback settings"),
            bytes
        );
        assert_eq!(
            select_last_used_settings_path(&user_data, &legacy),
            user_data
        );
        std::fs::remove_dir_all(directory).expect("remove isolated settings directory");
    }

    #[test]
    fn saved_settings_loader_prefers_user_data_then_legacy_then_user_data_destination() {
        let directory = std::env::temp_dir().join(format!(
            "win11-debloat-saved-settings-order-{}",
            app_core::operation_id::OperationId::new()
        ));
        std::fs::create_dir_all(&directory).expect("create isolated settings directory");
        let user_data = directory.join("user").join("LastUsedSettings.json");
        let legacy = directory.join("legacy").join("LastUsedSettings.json");
        std::fs::create_dir_all(user_data.parent().expect("user parent"))
            .expect("create user settings directory");
        std::fs::create_dir_all(legacy.parent().expect("legacy parent"))
            .expect("create legacy settings directory");
        std::fs::write(&legacy, b"legacy").expect("write legacy settings");
        assert_eq!(select_last_used_settings_path(&user_data, &legacy), legacy);
        std::fs::write(&user_data, b"user").expect("write user settings");
        assert_eq!(
            select_last_used_settings_path(&user_data, &legacy),
            user_data
        );
        std::fs::remove_file(&legacy).expect("remove legacy settings");
        assert_eq!(
            select_last_used_settings_path(&user_data, &legacy),
            user_data
        );
        std::fs::remove_dir_all(directory).expect("remove isolated settings directory");
    }

    #[test]
    fn validates_all_registry_files_from_the_local_frozen_source_when_present() {
        let Ok(directory) = locate_config_directory() else {
            return;
        };
        let resources = load_resources_from_directory(&directory)
            .expect("validate local frozen Win11Debloat configuration and registry files");
        assert_eq!(resources.catalog.features.len(), 113);
        assert_eq!(resources.registry_files.len(), 271);
        let legacy_backup = app_core::win11_debloat_backup::parse_win11_debloat_registry_backup(
            include_str!("../../../../../scripts/thirdParty/win11Debloat/Tests/TestData/JsonFileLoading/RegistryBackup.RealStructure.json"),
        )
        .expect("parse frozen legacy registry backup fixture");
        app_core::win11_debloat_backup::validate_win11_debloat_backup_feature_allowlist(
            &legacy_backup,
            &resources.catalog,
            &resources.registry_files,
        )
        .expect("validate frozen legacy backup against selected-feature allowlist");
    }

    #[test]
    fn loads_and_validates_the_three_catalog_files_as_one_versioned_resource_set() {
        let resource_root = std::env::temp_dir().join(format!(
            "win11-debloat-resources-{}",
            app_core::operation_id::OperationId::new()
        ));
        let directory = resource_root.join("Config");
        std::fs::create_dir_all(&directory).expect("create isolated config directory");
        std::fs::write(
            directory.join("Features.json"),
            r#"{"Version":"1.0","Categories":[{"CategoryId":"A","Name":"A"}],"UiGroups":[],"Features":[{"FeatureId":"F","Label":"Feature","Category":"A"}]}"#,
        )
        .expect("write feature catalog");
        std::fs::write(
            directory.join("Apps.json"),
            "\u{feff}{\"Version\":\"1.1\",\"Apps\":[{\"FriendlyName\":\"Test\",\"AppId\":[\"Vendor.App\",\"Vendor.Alias\"],\"Recommendation\":\"optional\",\"RemovalMethod\":\"Appx\"}]}"
        )
        .expect("write app catalog");
        std::fs::write(
            directory.join("DefaultSettings.json"),
            r#"{"Version":"1.0","Settings":[{"Name":"F","Value":true}]}"#,
        )
        .expect("write defaults");
        let registry_directory = resource_root.join("Regfiles");
        std::fs::create_dir_all(&registry_directory).expect("create registry resource directory");
        std::fs::write(
            registry_directory.join("Change.reg"),
            "Windows Registry Editor Version 5.00\n[HKEY_CURRENT_USER\\Software\\Example]\n\"Enabled\"=dword:00000001\n",
        )
        .expect("write registry resource");

        let resources =
            load_resources_from_directory(&directory).expect("load validated resources");
        assert_eq!(resources.catalog.features.len(), 1);
        assert_eq!(resources.apps.apps[0].app_ids.len(), 2);
        assert!(resources.defaults.settings["F"]);
        assert_eq!(resources.registry_files.len(), 1);
        assert_eq!(resources.registry_files["Change.reg"].len(), 2);
        std::fs::remove_dir_all(resource_root).expect("remove isolated resource directory");
    }
}
