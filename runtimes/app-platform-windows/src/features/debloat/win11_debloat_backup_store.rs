use std::path::{Path, PathBuf};

use crate::{capture_win11_debloat_registry_snapshots, Win11DebloatResources};
use app_core::{
    error::AppError,
    operation_id::OperationId,
    win11_debloat::{
        build_win11_debloat_registry_preview, Win11DebloatProfile,
        WIN11_DEBLOAT_BACKUP_DELETE_CONFIRMATION,
    },
    win11_debloat_backup::{
        parse_win11_debloat_registry_backup, validate_win11_debloat_backup_feature_allowlist,
        Win11DebloatRegistryBackup,
    },
    win11_debloat_regfile::build_win11_debloat_capture_plan,
};

const BACKUP_FILENAME_PREFIX: &str = "Win11Debloat-RegistryBackup-";
pub const DELETE_BACKUP_CONFIRMATION: &str = WIN11_DEBLOAT_BACKUP_DELETE_CONFIRMATION;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Win11DebloatBackupListEntry {
    pub path: PathBuf,
    pub byte_count: u64,
    pub created_at: Option<String>,
    pub target: Option<String>,
    pub feature_count: Option<usize>,
    pub error: Option<String>,
}

pub fn capture_and_save_registry_backup(
    resources: &Win11DebloatResources,
    profile: &Win11DebloatProfile,
) -> Result<PathBuf, AppError> {
    let preview = build_win11_debloat_registry_preview(
        profile,
        &resources.catalog,
        &resources.apps,
        &resources.registry_files,
    )?;
    if preview.is_empty() {
        return Err(AppError::new("当前选择没有可备份的注册表操作。"));
    }
    let operations = preview
        .iter()
        .map(|planned| planned.operation.clone())
        .collect::<Vec<_>>();
    let capture_plan = build_win11_debloat_capture_plan(&operations);
    let registry_keys = capture_win11_debloat_registry_snapshots(&capture_plan)?;
    let selected_features = preview
        .iter()
        .map(|planned| planned.feature_id.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let telemetry_task_states = if selected_features
        .iter()
        .any(|feature_id| feature_id.eq_ignore_ascii_case("DisableTelemetry"))
    {
        Some(crate::capture_win11_debloat_telemetry_task_states()?)
    } else {
        None
    };
    let user = std::env::var("USERNAME")
        .ok()
        .filter(|name| !name.trim().is_empty())
        .ok_or_else(|| AppError::new("无法确认当前 Windows 用户，未保存注册表备份。"))?;
    let backup = Win11DebloatRegistryBackup {
        version: "1.1".to_owned(),
        backup_type: "RegistryState".to_owned(),
        created_at: utc_timestamp(),
        created_by: "Win11Debloat".to_owned(),
        target: format!("CurrentUser:{user}"),
        computer_name: std::env::var("COMPUTERNAME").unwrap_or_default(),
        selected_features,
        selected_undo_features: Vec::new(),
        registry_keys,
        telemetry_task_states,
    };
    let json = serde_json::to_string_pretty(&backup)
        .map_err(|error| AppError::new(format!("序列化 Win11Debloat 备份失败：{error}")))?;
    let validated = parse_win11_debloat_registry_backup(&json)?;
    validate_win11_debloat_backup_feature_allowlist(
        &validated,
        &resources.catalog,
        &resources.registry_files,
    )?;
    let json = serde_json::to_vec_pretty(&validated)
        .map_err(|error| AppError::new(format!("序列化 Win11Debloat 备份失败：{error}")))?;
    if json.len() > app_core::win11_debloat_backup::MAX_WIN11_DEBLOAT_BACKUP_BYTES {
        return Err(AppError::new("Win11Debloat 备份超过 32 MiB 限制。"));
    }
    persist_backup(&json)
}

pub fn inspect_registry_backup(
    path: &Path,
    resources: &Win11DebloatResources,
) -> Result<Win11DebloatRegistryBackup, AppError> {
    use std::io::Read;

    let file = std::fs::File::open(path)
        .map_err(|error| AppError::new(format!("读取 Win11Debloat 备份文件信息失败：{error}")))?;
    let metadata = file
        .metadata()
        .map_err(|error| AppError::new(format!("读取 Win11Debloat 备份文件信息失败：{error}")))?;
    if !metadata.is_file()
        || metadata.len() > app_core::win11_debloat_backup::MAX_WIN11_DEBLOAT_BACKUP_BYTES as u64
    {
        return Err(AppError::new(
            "Win11Debloat 备份必须是 32 MiB 内的普通文件。",
        ));
    }
    let mut bytes = Vec::new();
    file.take(app_core::win11_debloat_backup::MAX_WIN11_DEBLOAT_BACKUP_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| AppError::new(format!("读取 Win11Debloat 备份失败：{error}")))?;
    if bytes.len() > app_core::win11_debloat_backup::MAX_WIN11_DEBLOAT_BACKUP_BYTES {
        return Err(AppError::new("Win11Debloat 备份超过 32 MiB 限制。"));
    }
    let json = String::from_utf8(bytes)
        .map_err(|error| AppError::new(format!("Win11Debloat 备份不是有效 UTF-8：{error}")))?;
    let backup = parse_win11_debloat_registry_backup(&json)?;
    validate_win11_debloat_backup_feature_allowlist(
        &backup,
        &resources.catalog,
        &resources.registry_files,
    )?;
    Ok(backup)
}

pub fn list_registry_backups(
    resources: &Win11DebloatResources,
) -> Result<Vec<Win11DebloatBackupListEntry>, AppError> {
    let directory = backup_directory()?;
    ensure_no_reparse_points(&directory)?;
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(AppError::new(format!(
                "读取 Win11Debloat 备份目录失败：{error}"
            )));
        }
    };
    let mut backups = Vec::new();
    for entry in entries {
        let entry = entry
            .map_err(|error| AppError::new(format!("读取 Win11Debloat 备份目录项失败：{error}")))?;
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !is_managed_backup_filename(name) {
            continue;
        }
        ensure_no_reparse_points(&path)?;
        let metadata = std::fs::symlink_metadata(&path)
            .map_err(|error| AppError::new(format!("读取备份文件信息失败：{error}")))?;
        if !metadata.file_type().is_file() {
            continue;
        }
        let mut item = Win11DebloatBackupListEntry {
            path: path.clone(),
            byte_count: metadata.len(),
            created_at: None,
            target: None,
            feature_count: None,
            error: None,
        };
        match inspect_registry_backup(&path, resources) {
            Ok(backup) => {
                item.created_at = Some(backup.created_at);
                item.target = Some(backup.target);
                item.feature_count = Some(backup.selected_features.len());
            }
            Err(error) => item.error = Some(error.to_string()),
        }
        backups.push(item);
    }
    backups.sort_by(|left, right| right.path.file_name().cmp(&left.path.file_name()));
    Ok(backups)
}

pub fn delete_registry_backup(path: &Path, confirmation: &str) -> Result<(), AppError> {
    if confirmation != DELETE_BACKUP_CONFIRMATION {
        return Err(AppError::new("删除备份需要输入完整的确认短语。"));
    }
    let directory = backup_directory()?;
    ensure_no_reparse_points(&directory)?;
    ensure_no_reparse_points(path)?;
    let filename = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| AppError::new("Win11Debloat 备份文件名无效。"))?;
    if !is_managed_backup_filename(filename) {
        return Err(AppError::new(
            "只允许删除应用备份目录中的 Win11Debloat 备份文件。",
        ));
    }
    let canonical_directory = std::fs::canonicalize(&directory)
        .map_err(|error| AppError::new(format!("解析 Win11Debloat 备份目录失败：{error}")))?;
    let canonical_file = std::fs::canonicalize(path)
        .map_err(|error| AppError::new(format!("解析 Win11Debloat 备份文件失败：{error}")))?;
    if canonical_file.parent() != Some(canonical_directory.as_path()) {
        return Err(AppError::new("备份路径不在应用管理的备份目录中。"));
    }
    let metadata = std::fs::symlink_metadata(&canonical_file)
        .map_err(|error| AppError::new(format!("读取备份文件信息失败：{error}")))?;
    if !metadata.file_type().is_file() {
        return Err(AppError::new("只能删除普通备份文件。"));
    }
    std::fs::remove_file(&canonical_file)
        .map_err(|error| AppError::new(format!("删除 Win11Debloat 备份失败：{error}")))
}

fn is_managed_backup_filename(filename: &str) -> bool {
    filename
        .strip_prefix(BACKUP_FILENAME_PREFIX)
        .and_then(|name| name.strip_suffix(".json"))
        .is_some_and(|name| !name.trim().is_empty())
}

fn backup_directory() -> Result<PathBuf, AppError> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|path| path.join("AntiDefender").join("win11-debloat-backups"))
        .ok_or_else(|| AppError::new("LOCALAPPDATA 缺失或不是绝对路径，无法访问备份目录。"))
}

fn unix_timestamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn utc_timestamp() -> String {
    let system_time = unsafe { windows::Win32::System::SystemInformation::GetSystemTime() };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        system_time.wYear,
        system_time.wMonth,
        system_time.wDay,
        system_time.wHour,
        system_time.wMinute,
        system_time.wSecond,
        system_time.wMilliseconds
    )
}

fn persist_backup(json: &[u8]) -> Result<PathBuf, AppError> {
    use std::{io::Write, os::windows::ffi::OsStrExt};
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};

    let directory = backup_directory()?;
    ensure_no_reparse_points(&directory)?;
    std::fs::create_dir_all(&directory)
        .map_err(|error| AppError::new(format!("创建 Win11Debloat 备份目录失败：{error}")))?;
    ensure_no_reparse_points(&directory)?;
    let filename = format!(
        "Win11Debloat-RegistryBackup-{}-{}.json",
        unix_timestamp(),
        OperationId::new()
    );
    let destination = directory.join(filename);
    let temporary = directory.join(format!("{}.tmp", OperationId::new()));
    ensure_no_reparse_points(&destination)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| AppError::new(format!("创建 Win11Debloat 临时备份失败：{error}")))?;
    if let Err(error) = file.write_all(json).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = std::fs::remove_file(&temporary);
        return Err(AppError::new(format!(
            "写入 Win11Debloat 备份失败：{error}"
        )));
    }
    drop(file);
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
            MOVEFILE_WRITE_THROUGH,
        )
    };
    if !moved.as_bool() {
        let error = std::io::Error::last_os_error();
        let _ = std::fs::remove_file(&temporary);
        return Err(AppError::new(format!(
            "保存 Win11Debloat 备份失败：{error}"
        )));
    }
    Ok(destination)
}

fn ensure_no_reparse_points(path: &Path) -> Result<(), AppError> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND},
        Storage::FileSystem::{GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT},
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
                "检查 Win11Debloat 备份路径失败：{}（{error}）。",
                ancestor.display()
            )));
        }
        if attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err(AppError::new(format!(
                "Win11Debloat 备份路径包含重解析点：{}。",
                ancestor.display()
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::is_managed_backup_filename;

    #[test]
    fn managed_backup_names_require_the_app_prefix_and_json_suffix() {
        assert!(is_managed_backup_filename(
            "Win11Debloat-RegistryBackup-123-id.json"
        ));
        assert!(!is_managed_backup_filename("Other-Backup.json"));
        assert!(!is_managed_backup_filename(
            "Win11Debloat-RegistryBackup-123-id.json.tmp"
        ));
        assert!(!is_managed_backup_filename(
            "Win11Debloat-RegistryBackup-.json"
        ));
    }
}
