use crate::ccleaner_builtin_rules::ensure_no_reparse_ancestors;
use app_core::error::AppError;
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

pub(crate) const LOCATOR_FILE_NAME: &str = "cdisk_cleaner_bootstrap.json";
pub(crate) const MAX_LOCATOR_BYTES: u64 = 16 * 1024;

#[derive(Clone, Copy)]
pub enum LegacyCcleanerConfigFile {
    GlobalSettings,
    RuleState,
    CustomRules,
}

impl LegacyCcleanerConfigFile {
    pub(crate) fn file_name(self) -> &'static str {
        match self {
            Self::GlobalSettings => "cdisk_cleaner_global_settings.json",
            Self::RuleState => "cdisk_cleaner_config.json",
            Self::CustomRules => "cdisk_cleaner_custom_rules.json",
        }
    }

    pub(crate) fn size_limit(self) -> u64 {
        match self {
            Self::CustomRules => app_core::ccleaner_rules::MAX_RULE_PACK_BYTES as u64,
            Self::GlobalSettings | Self::RuleState => 64 * 1024,
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::GlobalSettings => "旧版全局设置",
            Self::RuleState => "旧版规则状态",
            Self::CustomRules => "旧版自定义规则",
        }
    }
}

pub fn read_legacy_ccleaner_config_file(
    file: LegacyCcleanerConfigFile,
) -> Result<Option<Vec<u8>>, AppError> {
    for directory in legacy_config_directories()? {
        let path = directory.join(file.file_name());
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(AppError::new(format!(
                    "检查{}失败：{error}",
                    file.description()
                )));
            }
        };
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(AppError::new(format!(
                "{}必须是普通文件。",
                file.description()
            )));
        }
        if metadata.len() > file.size_limit() {
            return Err(AppError::new(format!(
                "{}超过大小限制。",
                file.description()
            )));
        }
        ensure_no_reparse_ancestors(&path)?;
        let mut bytes = Vec::new();
        let size_limit = file.size_limit();
        fs::File::open(&path)
            .and_then(|opened| opened.take(size_limit + 1).read_to_end(&mut bytes))
            .map_err(|error| AppError::new(format!("读取{}失败：{error}", file.description())))?;
        if bytes.len() as u64 > file.size_limit() {
            return Err(AppError::new(format!(
                "{}超过大小限制。",
                file.description()
            )));
        }
        return Ok(Some(bytes));
    }
    Ok(None)
}

pub(crate) fn legacy_config_directories() -> Result<Vec<PathBuf>, AppError> {
    let executable_directory = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf));
    let mut directories = vec![crate::current_ccleaner_data_directory()?];
    if let Some(executable_directory) = &executable_directory {
        if let Some(directory) = legacy_locator_directory(executable_directory) {
            directories.push(directory);
        }
        directories.push(executable_directory.join("configs"));
    }
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
    {
        directories.push(local_app_data.join("C Cleaner Plus").join("configs"));
        directories.push(local_app_data);
    }
    let mut unique = Vec::new();
    for directory in directories {
        if !unique.contains(&directory) {
            unique.push(directory);
        }
    }
    Ok(unique)
}

pub(crate) fn legacy_runtime_config_directories() -> Vec<PathBuf> {
    let Some(executable_directory) = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
    else {
        return Vec::new();
    };
    let configured = legacy_locator_directory(&executable_directory)
        .unwrap_or_else(|| executable_directory.join("configs"));
    vec![configured]
}

fn legacy_locator_directory(executable_directory: &Path) -> Option<PathBuf> {
    let path = executable_directory.join(LOCATOR_FILE_NAME);
    let metadata = fs::symlink_metadata(&path).ok()?;
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || metadata.len() > MAX_LOCATOR_BYTES
    {
        return None;
    }
    ensure_no_reparse_ancestors(&path).ok()?;
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(MAX_LOCATOR_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_LOCATOR_BYTES {
        return None;
    }
    let locator: Value = serde_json::from_slice(&bytes).ok()?;
    let configured = locator.get("config_dir")?.as_str()?.trim();
    if configured.is_empty() {
        return None;
    }
    let expanded = expand_environment_variables(configured)?;
    let path = PathBuf::from(expanded);
    Some(if path.is_absolute() {
        path
    } else {
        executable_directory.join(path)
    })
}

fn expand_environment_variables(value: &str) -> Option<String> {
    let mut expanded = String::with_capacity(value.len());
    let mut remaining = value;
    while let Some(start) = remaining.find('%') {
        expanded.push_str(&remaining[..start]);
        let after_start = &remaining[start + 1..];
        let end = after_start.find('%')?;
        let name = &after_start[..end];
        if name.is_empty() {
            return None;
        }
        expanded.push_str(&std::env::var(name).ok()?);
        remaining = &after_start[end + 1..];
    }
    expanded.push_str(remaining);
    Some(expanded)
}
