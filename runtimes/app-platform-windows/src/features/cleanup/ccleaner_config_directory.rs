use app_core::ccleaner_rules::MAX_RULE_PACK_BYTES;
use app_core::error::AppError;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::{collections::BTreeMap, time::SystemTime};

use crate::ccleaner_builtin_rules::ensure_no_reparse_ancestors;

const DIRECTORY_FILE_NAME: &str = "ccleaner-config-directory.json";
pub const CCLEANER_DIRECTORY_LOCATOR_UPDATE_STAGE: &str = "更新 Cleaner Plus 配置目录记录";
const DIRECTORY_FILE_VERSION: u64 = 1;
const MAX_DIRECTORY_FILE_BYTES: u64 = 64 * 1024;
const MAX_RULE_STATE_BYTES: u64 = 64 * 1024;
const MAX_CUSTOM_RULE_BYTES: u64 = MAX_RULE_PACK_BYTES as u64;
const MAX_MANAGER_PREFERENCES_BYTES: u64 = 256 * 1024;
const RULE_PACK_DIRECTORY: &str = "ccleaner-rule-packs";
const MAX_MIGRATED_RULE_PACK_COUNT: usize = 256;
const MAX_MIGRATED_RULE_PACK_CACHE_BYTES: usize = 64 * 1024 * 1024;
const SCHEDULED_LOG_DIRECTORY: &str = "scheduled_logs";
const MAX_MIGRATED_SCHEDULED_LOG_FILES: usize = 20_000;
const MAX_SCANNED_SCHEDULED_LOG_ENTRIES: usize = 100_000;
const MAX_MIGRATED_SCHEDULED_LOG_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_MIGRATED_SCHEDULED_LOG_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const TOOLBOX_STATE_FILES: [(&str, u64); 2] = [
    ("toolbox_link_history.json", 1024 * 1024),
    ("toolbox_migration_journal.json", 4 * 1024 * 1024),
];
const SCHEDULED_PRESET_STATE_FILE: (&str, u64) = (
    "scheduled_task_presets.json",
    app_core::scheduled_cleanup_preset::MAX_SCHEDULED_CLEANUP_PRESET_BYTES as u64,
);
const STATE_FILES: [(&str, u64); 6] = [
    ("ccleaner-default-rule-state.json", MAX_RULE_STATE_BYTES),
    ("ccleaner-custom-rules.json", MAX_CUSTOM_RULE_BYTES),
    (
        "ccleaner-rule-manager-preferences.json",
        MAX_MANAGER_PREFERENCES_BYTES,
    ),
    TOOLBOX_STATE_FILES[0],
    TOOLBOX_STATE_FILES[1],
    SCHEDULED_PRESET_STATE_FILE,
];

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ConfigDirectoryFile {
    version: u64,
    directory: String,
}

/// Returns the selected C Cleaner Plus data directory, or the platform default.
pub fn current_ccleaner_data_directory() -> Result<PathBuf, AppError> {
    let pointer = config_directory_file_path()?;
    match std::fs::symlink_metadata(&pointer) {
        Ok(metadata) => {
            if !metadata.is_file()
                || metadata.file_type().is_symlink()
                || metadata.len() > MAX_DIRECTORY_FILE_BYTES
            {
                return Err(AppError::new(
                    "C Cleaner Plus 配置目录记录必须是 64 KiB 内的普通文件。",
                ));
            }
            ensure_no_reparse_ancestors(&pointer)?;
            let mut bytes = Vec::new();
            std::fs::File::open(&pointer)
                .and_then(|file| {
                    file.take(MAX_DIRECTORY_FILE_BYTES + 1)
                        .read_to_end(&mut bytes)
                })
                .map_err(|error| {
                    AppError::new(format!("读取 C Cleaner Plus 配置目录记录失败：{error}"))
                })?;
            if bytes.len() as u64 > MAX_DIRECTORY_FILE_BYTES {
                return Err(AppError::new("C Cleaner Plus 配置目录记录超过大小限制。"));
            }
            let saved: ConfigDirectoryFile = serde_json::from_slice(&bytes)
                .map_err(|error| AppError::new(format!("配置目录记录 JSON 无效：{error}")))?;
            if saved.version != DIRECTORY_FILE_VERSION {
                return Err(AppError::new("C Cleaner Plus 配置目录记录版本不受支持。"));
            }
            let directory = PathBuf::from(saved.directory);
            validate_absolute_directory_path(&directory)?;
            ensure_no_reparse_ancestors(&directory)?;
            match std::fs::symlink_metadata(&directory) {
                Ok(metadata) if !metadata.is_dir() || metadata.file_type().is_symlink() => {
                    return Err(AppError::new(
                        "C Cleaner Plus 配置目录记录指向的路径不是普通目录。",
                    ));
                }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(AppError::new(format!(
                        "检查 C Cleaner Plus 配置目录失败：{error}"
                    )));
                }
            }
            Ok(directory)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            default_ccleaner_data_directory()
        }
        Err(error) => Err(AppError::new(format!(
            "检查 C Cleaner Plus 配置目录记录失败：{error}"
        ))),
    }
}

/// Copies supported Rust Cleaner Plus state, then atomically selects `directory`.
/// `None` selects the default directory and preserves all data in the previous directory.
pub fn set_ccleaner_data_directory(directory: Option<&Path>) -> Result<PathBuf, AppError> {
    let current = current_ccleaner_data_directory()?;
    let target = match directory {
        Some(directory) => canonical_existing_directory(directory)?,
        None => default_ccleaner_data_directory()?,
    };
    if current != target {
        ensure_no_reparse_ancestors(&target)?;
        std::fs::create_dir_all(&target)
            .map_err(|error| AppError::new(format!("创建 Cleaner Plus 配置目录失败：{error}")))?;
        ensure_no_reparse_ancestors(&target)?;
        migrate_legacy_toolbox_state_to(&current)?;
        migrate_legacy_scheduled_preset_to(&current)?;
        migrate_supported_state(&current, &target)?;
    }

    match directory {
        Some(_) => write_directory_pointer(&target)
            .map_err(|error| error.at_stage(CCLEANER_DIRECTORY_LOCATOR_UPDATE_STAGE))?,
        None => remove_directory_pointer()
            .map_err(|error| error.at_stage(CCLEANER_DIRECTORY_LOCATOR_UPDATE_STAGE))?,
    }
    Ok(target)
}

pub(crate) fn migrate_legacy_toolbox_state_to_current() -> Result<PathBuf, AppError> {
    let current = current_ccleaner_data_directory()?;
    migrate_legacy_toolbox_state_to(&current)?;
    Ok(current)
}

fn migrate_legacy_toolbox_state_to(destination: &Path) -> Result<(), AppError> {
    ensure_no_reparse_ancestors(destination)?;
    std::fs::create_dir_all(destination)
        .map_err(|error| AppError::new(format!("创建 Cleaner Plus 配置目录失败：{error}")))?;
    ensure_no_reparse_ancestors(destination)?;
    for source in crate::legacy_ccleaner_config::legacy_runtime_config_directories() {
        if source == destination {
            continue;
        }
        for (filename, size_limit) in TOOLBOX_STATE_FILES {
            copy_missing_regular_file(&source, destination, filename, size_limit)?;
        }
    }
    Ok(())
}

pub(crate) fn migrate_legacy_scheduled_preset_to_current() -> Result<PathBuf, AppError> {
    let current = current_ccleaner_data_directory()?;
    migrate_legacy_scheduled_preset_to(&current)?;
    Ok(current)
}

fn migrate_legacy_scheduled_preset_to(destination: &Path) -> Result<(), AppError> {
    ensure_no_reparse_ancestors(destination)?;
    std::fs::create_dir_all(destination)
        .map_err(|error| AppError::new(format!("创建 Cleaner Plus 配置目录失败：{error}")))?;
    ensure_no_reparse_ancestors(destination)?;

    let (filename, size_limit) = SCHEDULED_PRESET_STATE_FILE;
    let destination_file = destination.join(filename);
    if destination_file_exists(&destination_file, size_limit)? {
        return Ok(());
    }

    let previous_rust_directories = previous_rust_ccleaner_data_directories();
    let legacy_directories = crate::legacy_ccleaner_config::legacy_runtime_config_directories();
    for source in previous_rust_directories
        .into_iter()
        .chain(legacy_directories)
    {
        if source == destination {
            continue;
        }
        copy_missing_regular_file(&source, destination, filename, size_limit)?;
        if destination_file_exists(&destination_file, size_limit)? {
            break;
        }
    }
    Ok(())
}

pub(crate) fn previous_rust_ccleaner_data_directories() -> Vec<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|path| vec![path.join("AntiDefender").join("Ccleaner")])
        .unwrap_or_default()
}

fn default_ccleaner_data_directory() -> Result<PathBuf, AppError> {
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| AppError::new("当前用户缺少 LOCALAPPDATA 路径。"))?;
    let directory = PathBuf::from(local_app_data).join("AntiDefender");
    validate_absolute_directory_path(&directory)?;
    Ok(directory)
}

fn config_directory_file_path() -> Result<PathBuf, AppError> {
    let app_data = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .filter(|value| !value.is_empty())
        .ok_or_else(|| AppError::new("当前用户缺少 APPDATA 和 LOCALAPPDATA 路径。"))?;
    let directory = PathBuf::from(app_data).join("OSXUtility");
    validate_absolute_directory_path(&directory)?;
    Ok(directory.join(DIRECTORY_FILE_NAME))
}

fn validate_absolute_directory_path(path: &Path) -> Result<(), AppError> {
    if !path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(AppError::new(
            "C Cleaner Plus 配置目录必须是规范的绝对路径。",
        ));
    }
    Ok(())
}

fn canonical_existing_directory(path: &Path) -> Result<PathBuf, AppError> {
    validate_absolute_directory_path(path)?;
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| AppError::new(format!("读取所选配置目录失败：{error}")))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(AppError::new("所选 Cleaner Plus 配置路径必须是普通目录。"));
    }
    ensure_no_reparse_ancestors(path)?;
    let canonical = std::fs::canonicalize(path)
        .map_err(|error| AppError::new(format!("规范化所选配置目录失败：{error}")))?;
    validate_absolute_directory_path(&canonical)?;
    Ok(canonical)
}

fn migrate_supported_state(source: &Path, destination: &Path) -> Result<(), AppError> {
    if source == destination {
        return Ok(());
    }
    for (filename, size_limit) in STATE_FILES {
        copy_missing_regular_file(source, destination, filename, size_limit)?;
    }
    migrate_rule_pack_cache(source, destination)?;
    migrate_scheduled_cleanup_logs(source, destination)
}

fn migrate_scheduled_cleanup_logs(source: &Path, destination: &Path) -> Result<(), AppError> {
    let mut source_directories = vec![source.to_path_buf()];
    source_directories.extend(previous_rust_ccleaner_data_directories());
    source_directories.extend(crate::legacy_ccleaner_config::legacy_runtime_config_directories());
    let mut unique_source_directories = Vec::new();
    for source_directory in source_directories {
        if source_directory != destination && !unique_source_directories.contains(&source_directory)
        {
            unique_source_directories.push(source_directory);
        }
    }

    let mut scanned_entries = 0usize;
    let mut candidates = BTreeMap::<String, (SystemTime, PathBuf)>::new();
    let mut candidate_bytes = 0u64;
    let destination_directory = destination.join(SCHEDULED_LOG_DIRECTORY);
    for source_directory in unique_source_directories {
        let source_directory = source_directory.join(SCHEDULED_LOG_DIRECTORY);
        match std::fs::symlink_metadata(&source_directory) {
            Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
            Ok(_) => return Err(AppError::new("计划清理日志源路径必须是普通目录。")),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(AppError::new(format!(
                    "检查计划清理日志源目录失败：{error}"
                )));
            }
        }
        ensure_no_reparse_ancestors(&source_directory)?;
        let entries = std::fs::read_dir(&source_directory)
            .map_err(|error| AppError::new(format!("读取计划清理日志源目录失败：{error}")))?;
        for entry in entries {
            scanned_entries = scanned_entries.saturating_add(1);
            if scanned_entries > MAX_SCANNED_SCHEDULED_LOG_ENTRIES {
                return Err(AppError::new("计划清理日志条目超过迁移扫描上限。"));
            }
            let entry = entry
                .map_err(|error| AppError::new(format!("读取计划清理日志条目失败：{error}")))?;
            let Some(filename) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !crate::scheduled_cleanup_task::is_scheduled_cleanup_log_filename(&filename)
                || candidates.contains_key(&filename)
            {
                continue;
            }

            let destination_file = destination_directory.join(&filename);
            if scheduled_log_destination_exists(&destination_file)? {
                continue;
            }
            let source_file = entry.path();
            let source_metadata = std::fs::symlink_metadata(&source_file)
                .map_err(|error| AppError::new(format!("读取计划清理日志信息失败：{error}")))?;
            if !source_metadata.is_file() || source_metadata.file_type().is_symlink() {
                continue;
            }
            ensure_no_reparse_ancestors(&source_file)?;
            if source_metadata.len() > MAX_MIGRATED_SCHEDULED_LOG_FILE_BYTES {
                return Err(AppError::new(format!(
                    "计划清理日志 {filename} 超过迁移单文件上限。"
                )));
            }
            if candidates.len() >= MAX_MIGRATED_SCHEDULED_LOG_FILES
                || candidate_bytes.saturating_add(source_metadata.len())
                    > MAX_MIGRATED_SCHEDULED_LOG_BYTES
            {
                return Err(AppError::new("计划清理日志超出迁移总量上限。"));
            }
            candidate_bytes = candidate_bytes.saturating_add(source_metadata.len());
            candidates.insert(
                filename,
                (
                    source_metadata.modified().unwrap_or(std::time::UNIX_EPOCH),
                    source_file,
                ),
            );
        }
    }

    if candidates.is_empty() {
        return Ok(());
    }
    std::fs::create_dir_all(&destination_directory)
        .map_err(|error| AppError::new(format!("创建计划清理日志目录失败：{error}")))?;
    ensure_no_reparse_ancestors(&destination_directory)?;

    let mut candidates = candidates.into_iter().collect::<Vec<_>>();
    candidates.sort_by(
        |(left_name, (left_time, _)), (right_name, (right_time, _))| {
            left_time
                .cmp(right_time)
                .then_with(|| left_name.cmp(right_name))
        },
    );
    let mut copied_bytes = 0u64;
    for (filename, (_, source_file)) in candidates {
        let destination_file = destination_directory.join(&filename);
        let mut bytes = Vec::new();
        std::fs::File::open(&source_file)
            .and_then(|file| {
                file.take(MAX_MIGRATED_SCHEDULED_LOG_FILE_BYTES + 1)
                    .read_to_end(&mut bytes)
            })
            .map_err(|error| AppError::new(format!("读取计划清理日志失败：{error}")))?;
        if bytes.len() as u64 > MAX_MIGRATED_SCHEDULED_LOG_FILE_BYTES {
            return Err(AppError::new(format!(
                "计划清理日志 {filename} 在读取期间超过迁移单文件上限。"
            )));
        }
        if copied_bytes.saturating_add(bytes.len() as u64) > MAX_MIGRATED_SCHEDULED_LOG_BYTES {
            return Err(AppError::new("计划清理日志超出迁移总量上限。"));
        }
        write_missing_file(&destination_file, &bytes)?;
        copied_bytes = copied_bytes.saturating_add(bytes.len() as u64);
    }
    Ok(())
}

fn scheduled_log_destination_exists(path: &Path) -> Result<bool, AppError> {
    ensure_no_reparse_ancestors(path)?;
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => Ok(true),
        Ok(_) => Err(AppError::new("计划清理日志目标路径不是普通文件。")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(AppError::new(format!("检查计划清理日志目标失败：{error}"))),
    }
}

fn copy_missing_regular_file(
    source_directory: &Path,
    destination_directory: &Path,
    filename: &str,
    size_limit: u64,
) -> Result<(), AppError> {
    let source = source_directory.join(filename);
    let destination = destination_directory.join(filename);
    ensure_no_reparse_ancestors(&source)?;
    ensure_no_reparse_ancestors(&destination)?;
    let metadata = match std::fs::symlink_metadata(&source) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(AppError::new(format!(
                "检查 Cleaner Plus 状态文件失败：{error}"
            )))
        }
    };
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > size_limit {
        return Err(AppError::new(format!(
            "Cleaner Plus 状态文件 {filename} 类型或大小无效。"
        )));
    }
    if destination_file_exists(&destination, size_limit)? {
        return Ok(());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(&source)
        .and_then(|file| file.take(size_limit + 1).read_to_end(&mut bytes))
        .map_err(|error| AppError::new(format!("读取 Cleaner Plus 状态文件失败：{error}")))?;
    if bytes.len() as u64 > size_limit {
        return Err(AppError::new(format!(
            "Cleaner Plus 状态文件 {filename} 超过大小限制。"
        )));
    }
    write_missing_file(&destination, &bytes)
}

fn migrate_rule_pack_cache(source: &Path, destination: &Path) -> Result<(), AppError> {
    let source_cache = source.join(RULE_PACK_DIRECTORY);
    let source_metadata = match std::fs::symlink_metadata(&source_cache) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(AppError::new(format!("检查规则包缓存目录失败：{error}"))),
    };
    if !source_metadata.is_dir() || source_metadata.file_type().is_symlink() {
        return Err(AppError::new("规则包缓存路径必须是普通目录。"));
    }
    ensure_no_reparse_ancestors(&source_cache)?;
    let destination_cache = destination.join(RULE_PACK_DIRECTORY);
    std::fs::create_dir_all(&destination_cache)
        .map_err(|error| AppError::new(format!("创建规则包缓存目录失败：{error}")))?;
    ensure_no_reparse_ancestors(&destination_cache)?;
    let entries = std::fs::read_dir(&source_cache)
        .map_err(|error| AppError::new(format!("读取规则包缓存目录失败：{error}")))?;
    let mut copied_count = 0;
    let mut copied_bytes = 0usize;
    let mut scanned_count = 0;
    for entry in entries {
        if scanned_count >= MAX_MIGRATED_RULE_PACK_COUNT * 16 {
            break;
        }
        scanned_count += 1;
        let entry =
            entry.map_err(|error| AppError::new(format!("读取规则包缓存条目失败：{error}")))?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Some(filename) = app_core::ccleaner_rule_store::normalize_rule_pack_filename(&name)
        else {
            continue;
        };
        let source_file = entry.path();
        let destination_file = destination_cache.join(filename);
        ensure_no_reparse_ancestors(&source_file)?;
        ensure_no_reparse_ancestors(&destination_file)?;
        let metadata = std::fs::symlink_metadata(&source_file)
            .map_err(|error| AppError::new(format!("读取规则包缓存信息失败：{error}")))?;
        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || metadata.len() > MAX_RULE_PACK_BYTES as u64
            || destination_file_exists(&destination_file, MAX_RULE_PACK_BYTES as u64)?
        {
            continue;
        }
        let mut bytes = Vec::new();
        std::fs::File::open(&source_file)
            .and_then(|file| {
                file.take(MAX_RULE_PACK_BYTES as u64 + 1)
                    .read_to_end(&mut bytes)
            })
            .map_err(|error| AppError::new(format!("读取规则包缓存失败：{error}")))?;
        if bytes.len() > MAX_RULE_PACK_BYTES
            || std::str::from_utf8(&bytes)
                .ok()
                .and_then(|json| app_core::ccleaner_rules::parse_rule_pack(json).ok())
                .is_none()
        {
            continue;
        }
        if copied_count >= MAX_MIGRATED_RULE_PACK_COUNT
            || copied_bytes.saturating_add(bytes.len()) > MAX_MIGRATED_RULE_PACK_CACHE_BYTES
        {
            continue;
        }
        write_missing_file(&destination_file, &bytes)?;
        copied_count += 1;
        copied_bytes = copied_bytes.saturating_add(bytes.len());
    }
    Ok(())
}

fn destination_file_exists(path: &Path, size_limit: u64) -> Result<bool, AppError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata)
            if metadata.is_file()
                && !metadata.file_type().is_symlink()
                && metadata.len() <= size_limit =>
        {
            Ok(true)
        }
        Ok(_) => Err(AppError::new("Cleaner Plus 目标数据文件类型或大小无效。")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(AppError::new(format!("检查目标状态文件失败：{error}"))),
    }
}

fn write_missing_file(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    let parent = path
        .parent()
        .ok_or_else(|| AppError::new("Cleaner Plus 状态文件缺少父目录。"))?;
    ensure_no_reparse_ancestors(path)?;
    let temporary = parent.join(format!(
        "ccleaner-state-copy-{}.tmp",
        app_core::operation_id::OperationId::new()
    ));
    let mut file = match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
    {
        Ok(file) => file,
        Err(error) => {
            return Err(AppError::new(format!(
                "创建 Cleaner Plus 状态临时文件失败：{error}"
            )))
        }
    };
    if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = std::fs::remove_file(&temporary);
        return Err(AppError::new(format!(
            "写入 Cleaner Plus 状态临时文件失败：{error}"
        )));
    }
    drop(file);
    if let Err(error) = ensure_no_reparse_ancestors(&temporary) {
        let _ = std::fs::remove_file(&temporary);
        return Err(error);
    }
    publish_missing_file_atomically(&temporary, path)
}

fn publish_missing_file_atomically(source: &Path, destination: &Path) -> Result<(), AppError> {
    #[cfg(windows)]
    let result = {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};
        let source_wide = source
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let destination_wide = destination
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let moved = unsafe {
            MoveFileExW(
                PCWSTR::from_raw(source_wide.as_ptr()),
                PCWSTR::from_raw(destination_wide.as_ptr()),
                MOVEFILE_WRITE_THROUGH,
            )
        };
        if moved.as_bool() {
            Ok(())
        } else {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                Ok(())
            } else {
                Err(AppError::new(format!(
                    "原子复制 Cleaner Plus 状态文件失败：{error}"
                )))
            }
        }
    };
    #[cfg(not(windows))]
    let result = match std::fs::hard_link(source, destination) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(AppError::new(format!(
            "原子复制 Cleaner Plus 状态文件失败：{error}"
        ))),
    };
    let _ = std::fs::remove_file(source);
    result
}

fn write_directory_pointer(directory: &Path) -> Result<(), AppError> {
    let path = config_directory_file_path()?;
    let parent = path
        .parent()
        .ok_or_else(|| AppError::new("无法解析 Cleaner Plus 配置目录记录路径。"))?;
    ensure_no_reparse_ancestors(parent)?;
    std::fs::create_dir_all(parent)
        .map_err(|error| AppError::new(format!("创建配置目录记录位置失败：{error}")))?;
    ensure_no_reparse_ancestors(&path)?;
    let directory = directory
        .to_str()
        .ok_or_else(|| AppError::new("配置目录路径无法保存为 Unicode 文本。"))?;
    let bytes = serde_json::to_vec_pretty(&ConfigDirectoryFile {
        version: DIRECTORY_FILE_VERSION,
        directory: directory.to_owned(),
    })
    .map_err(|error| AppError::new(format!("序列化配置目录记录失败：{error}")))?;
    if bytes.len() as u64 > MAX_DIRECTORY_FILE_BYTES {
        return Err(AppError::new("C Cleaner Plus 配置目录记录超过大小限制。"));
    }
    let temporary = parent.join(format!(
        "ccleaner-config-directory-{}.tmp",
        app_core::operation_id::OperationId::new()
    ));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| AppError::new(format!("创建配置目录记录临时文件失败：{error}")))?;
    if let Err(error) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = std::fs::remove_file(&temporary);
        return Err(AppError::new(format!("写入配置目录记录失败：{error}")));
    }
    drop(file);
    if let Err(error) = ensure_no_reparse_ancestors(&temporary) {
        let _ = std::fs::remove_file(&temporary);
        return Err(error);
    }
    let result = publish_pointer_atomically(&temporary, &path);
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

fn publish_pointer_atomically(source: &Path, destination: &Path) -> Result<(), AppError> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };
        let source_wide = source
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let destination_wide = destination
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let moved = unsafe {
            MoveFileExW(
                PCWSTR::from_raw(source_wide.as_ptr()),
                PCWSTR::from_raw(destination_wide.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if moved.as_bool() {
            Ok(())
        } else {
            let error = std::io::Error::last_os_error();
            let _ = std::fs::remove_file(source);
            Err(AppError::new(format!(
                "切换 Cleaner Plus 配置目录失败：{error}"
            )))
        }
    }
    #[cfg(not(windows))]
    {
        std::fs::rename(source, destination)
            .map_err(|error| AppError::new(format!("切换 Cleaner Plus 配置目录失败：{error}")))
    }
}

fn remove_directory_pointer() -> Result<(), AppError> {
    let path = config_directory_file_path()?;
    ensure_no_reparse_ancestors(&path)?;
    match std::fs::symlink_metadata(&path) {
        Ok(metadata) if !metadata.is_file() || metadata.file_type().is_symlink() => {
            Err(AppError::new("配置目录记录不是普通文件，拒绝删除。"))
        }
        Ok(_) => std::fs::remove_file(&path)
            .map_err(|error| AppError::new(format!("重置 Cleaner Plus 配置目录失败：{error}"))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(AppError::new(format!("检查配置目录记录失败：{error}"))),
    }
}
