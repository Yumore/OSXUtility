use app_core::error::AppError;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use crate::LegacyCcleanerConfigFile;
use crate::ccleaner_builtin_rules::ensure_no_reparse_ancestors;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegacyCcleanerConfigMigrationEntry {
    pub file_name: String,
    pub source_bytes: Option<u64>,
    pub destination_exists: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegacyCcleanerConfigMigrationAudit {
    pub source_directory: PathBuf,
    pub destination_directory: PathBuf,
    pub entries: Vec<LegacyCcleanerConfigMigrationEntry>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegacyCcleanerConfigMigrationFailure {
    pub file_name: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LegacyCcleanerConfigMigrationReport {
    pub copied: usize,
    pub source_cleanup_requested: bool,
    pub removed_from_source: usize,
    pub source_removal_failed: usize,
    pub source_removal_failures: Vec<LegacyCcleanerConfigMigrationFailure>,
}

const MIGRATABLE_FILES: [LegacyCcleanerConfigFile; 3] = [
    LegacyCcleanerConfigFile::GlobalSettings,
    LegacyCcleanerConfigFile::RuleState,
    LegacyCcleanerConfigFile::CustomRules,
];
const MAX_REMOVAL_FAILURE_DETAILS: usize = 8;

pub fn inspect_legacy_ccleaner_configuration()
-> Result<LegacyCcleanerConfigMigrationAudit, AppError> {
    let source_directory = legacy_local_app_data_directory()?;
    let destination_directory = crate::current_ccleaner_data_directory()?;
    validate_migration_directory(&source_directory)?;
    ensure_no_reparse_ancestors(&destination_directory)?;
    if same_directory(&source_directory, &destination_directory)? {
        return Err(AppError::new(
            "旧版配置源目录与当前 Rust 配置目录相同，拒绝迁移。",
        ));
    }

    let mut entries = Vec::with_capacity(MIGRATABLE_FILES.len());
    for file in MIGRATABLE_FILES {
        let source = source_directory.join(file.file_name());
        let destination = destination_directory.join(file.file_name());
        let source_bytes = inspect_regular_file(&source, file.size_limit())?;
        let destination_exists = inspect_destination_file(&destination)?;
        entries.push(LegacyCcleanerConfigMigrationEntry {
            file_name: file.file_name().to_owned(),
            source_bytes,
            destination_exists,
        });
    }
    Ok(LegacyCcleanerConfigMigrationAudit {
        source_directory,
        destination_directory,
        entries,
    })
}

/// Returns the previous Python client's persisted skip/acknowledgment flag.
pub fn read_legacy_ccleaner_migration_acknowledged() -> Result<Option<bool>, AppError> {
    let executable = std::env::current_exe()
        .map_err(|error| AppError::new(format!("读取旧配置定位状态失败：{error}")))?;
    let directory = executable
        .parent()
        .ok_or_else(|| AppError::new("应用程序路径缺少父目录。"))?;
    let locator = directory.join(crate::legacy_ccleaner_config::LOCATOR_FILE_NAME);
    let metadata = match std::fs::symlink_metadata(&locator) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(AppError::new(format!("检查旧配置定位状态失败：{error}"))),
    };
    if !metadata.is_file()
        || metadata.file_type().is_symlink()
        || metadata.len() > crate::legacy_ccleaner_config::MAX_LOCATOR_BYTES
    {
        return Err(AppError::new("旧配置定位状态不是受支持的普通文件。"));
    }
    ensure_no_reparse_ancestors(&locator)?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    std::fs::File::open(locator)
        .and_then(|file| {
            file.take(crate::legacy_ccleaner_config::MAX_LOCATOR_BYTES + 1)
                .read_to_end(&mut bytes)
        })
        .map_err(|error| AppError::new(format!("读取旧配置定位状态失败：{error}")))?;
    if bytes.len() as u64 > crate::legacy_ccleaner_config::MAX_LOCATOR_BYTES {
        return Err(AppError::new("旧配置定位状态超过大小限制。"));
    }
    let locator: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|error| AppError::new(format!("旧配置定位状态 JSON 无效：{error}")))?;
    let skipped = locator
        .get("skip_legacy_migration")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let acknowledged = locator
        .get("legacy_migration_acknowledged")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    Ok(Some(skipped || acknowledged))
}

pub fn migrate_legacy_ccleaner_configuration(
    expected_audit: LegacyCcleanerConfigMigrationAudit,
    cleanup_old: bool,
) -> Result<LegacyCcleanerConfigMigrationReport, AppError> {
    let audit = inspect_legacy_ccleaner_configuration()?;
    if audit != expected_audit {
        return Err(AppError::new(
            "旧版配置清单在确认后发生变化，请重新检查后再迁移。",
        ));
    }
    let mut files = Vec::new();
    for entry in &audit.entries {
        if entry.source_bytes.is_none() {
            continue;
        }
        let file = MIGRATABLE_FILES
            .iter()
            .copied()
            .find(|file| file.file_name() == entry.file_name)
            .ok_or_else(|| AppError::new("旧版配置清单无效，拒绝迁移。"))?;
        let source = audit.source_directory.join(file.file_name());
        let destination = audit.destination_directory.join(file.file_name());
        let bytes = read_migration_file(&source, file.size_limit())?;
        files.push((source, destination, bytes));
    }
    if files.is_empty() {
        return Err(AppError::new("未找到可迁移的旧版配置文件。"));
    }

    std::fs::create_dir_all(&audit.destination_directory)
        .map_err(|error| AppError::new(format!("创建 Rust 配置目录失败：{error}")))?;
    ensure_no_reparse_ancestors(&audit.destination_directory)?;
    if same_directory(&audit.source_directory, &audit.destination_directory)? {
        return Err(AppError::new(
            "迁移期间源目录与当前 Rust 配置目录变得相同，拒绝迁移。",
        ));
    }
    for (_, destination, _) in &files {
        inspect_destination_file(destination)?;
    }

    for (_, destination, bytes) in &files {
        write_migration_file_atomically(destination, bytes)?;
    }

    let mut report = LegacyCcleanerConfigMigrationReport {
        copied: files.len(),
        source_cleanup_requested: cleanup_old,
        ..LegacyCcleanerConfigMigrationReport::default()
    };
    if cleanup_old {
        for (source, _, expected_bytes) in &files {
            let Some(file) = MIGRATABLE_FILES.iter().find(|file| {
                source
                    .file_name()
                    .is_some_and(|name| name == file.file_name())
            }) else {
                record_source_removal_failure(
                    &mut report,
                    source,
                    "文件不在受支持的旧配置列表中。".to_owned(),
                );
                continue;
            };
            let current_bytes = match read_migration_file(source, file.size_limit()) {
                Ok(bytes) => bytes,
                Err(error) => {
                    record_source_removal_failure(&mut report, source, error.to_string());
                    continue;
                }
            };
            if current_bytes != *expected_bytes {
                record_source_removal_failure(
                    &mut report,
                    source,
                    "复制后文件内容发生变化，未删除旧文件。".to_owned(),
                );
                continue;
            }
            match std::fs::remove_file(source) {
                Ok(()) => report.removed_from_source += 1,
                Err(error) => record_source_removal_failure(
                    &mut report,
                    source,
                    format!("删除旧文件失败：{error}"),
                ),
            }
        }
    }
    Ok(report)
}

fn record_source_removal_failure(
    report: &mut LegacyCcleanerConfigMigrationReport,
    source: &Path,
    reason: String,
) {
    report.source_removal_failed += 1;
    if report.source_removal_failures.len() >= MAX_REMOVAL_FAILURE_DETAILS {
        return;
    }
    let file_name = source
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "<unknown>".to_owned());
    report
        .source_removal_failures
        .push(LegacyCcleanerConfigMigrationFailure {
            file_name,
            reason: reason.chars().take(1024).collect(),
        });
}

fn legacy_local_app_data_directory() -> Result<PathBuf, AppError> {
    let value = std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| AppError::new("当前用户缺少 LOCALAPPDATA 路径。"))?;
    let directory = PathBuf::from(value);
    if !directory.is_absolute() {
        return Err(AppError::new("LOCALAPPDATA 必须是绝对路径。"));
    }
    Ok(directory)
}

fn validate_migration_directory(directory: &Path) -> Result<(), AppError> {
    match std::fs::symlink_metadata(directory) {
        Ok(metadata) if !metadata.is_dir() || metadata.file_type().is_symlink() => {
            Err(AppError::new("旧版配置位置必须是普通目录。"))
        }
        Ok(_) => ensure_no_reparse_ancestors(directory),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(AppError::new(format!("检查旧版配置目录失败：{error}"))),
    }
}

fn same_directory(left: &Path, right: &Path) -> Result<bool, AppError> {
    let left = match std::fs::canonicalize(left) {
        Ok(path) => path,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(AppError::new(format!("解析旧版配置目录失败：{error}"))),
    };
    let right = match std::fs::canonicalize(right) {
        Ok(path) => path,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(AppError::new(format!("解析 Rust 配置目录失败：{error}"))),
    };
    Ok(left == right)
}

fn inspect_regular_file(path: &Path, size_limit: u64) -> Result<Option<u64>, AppError> {
    ensure_no_reparse_ancestors(path)?;
    match std::fs::symlink_metadata(path) {
        Ok(metadata)
            if metadata.is_file()
                && !metadata.file_type().is_symlink()
                && metadata.len() <= size_limit =>
        {
            Ok(Some(metadata.len()))
        }
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            Err(AppError::new("旧版配置文件不是普通文件，拒绝迁移。"))
        }
        Ok(_) => Err(AppError::new("旧版配置文件超过大小限制，拒绝迁移。")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(AppError::new(format!("检查旧版配置文件失败：{error}"))),
    }
}

fn inspect_destination_file(path: &Path) -> Result<bool, AppError> {
    ensure_no_reparse_ancestors(path)?;
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if !metadata.is_file() || metadata.file_type().is_symlink() => {
            Err(AppError::new("Rust 配置目标不是普通文件，拒绝迁移覆盖。"))
        }
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(AppError::new(format!("检查 Rust 配置目标失败：{error}"))),
    }
}

fn read_migration_file(path: &Path, size_limit: u64) -> Result<Vec<u8>, AppError> {
    let Some(size) = inspect_regular_file(path, size_limit)? else {
        return Err(AppError::new("旧版配置文件已不存在，取消本次迁移。"));
    };
    let mut bytes = Vec::with_capacity(size as usize);
    std::fs::File::open(path)
        .and_then(|file| file.take(size_limit + 1).read_to_end(&mut bytes))
        .map_err(|error| AppError::new(format!("读取旧版配置文件失败：{error}")))?;
    if bytes.len() as u64 > size_limit {
        return Err(AppError::new("旧版配置文件超过大小限制，拒绝迁移。"));
    }
    Ok(bytes)
}

fn write_migration_file_atomically(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    inspect_destination_file(path)?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| AppError::new("Rust 配置目标名称无效。"))?;
    let temporary = path.with_file_name(format!(
        "{name}.legacy-migration-{}.tmp",
        app_core::operation_id::OperationId::new()
    ));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| AppError::new(format!("创建迁移临时文件失败：{error}")))?;
    if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = std::fs::remove_file(&temporary);
        return Err(AppError::new(format!("写入迁移临时文件失败：{error}")));
    }
    drop(file);
    if let Err(error) = ensure_no_reparse_ancestors(&temporary) {
        let _ = std::fs::remove_file(&temporary);
        return Err(error);
    }
    let result = replace_migrated_file(&temporary, path);
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

fn replace_migrated_file(source: &Path, destination: &Path) -> Result<(), AppError> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::Storage::FileSystem::{
            MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
        };
        use windows::core::PCWSTR;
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
            Err(AppError::new(format!(
                "发布迁移后的配置文件失败：{}",
                std::io::Error::last_os_error()
            )))
        }
    }
    #[cfg(not(windows))]
    {
        std::fs::rename(source, destination)
            .map_err(|error| AppError::new(format!("发布迁移后的配置文件失败：{error}")))
    }
}
