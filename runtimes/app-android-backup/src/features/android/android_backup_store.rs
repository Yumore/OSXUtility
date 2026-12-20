use crate::{AndroidBackupSummary, AndroidLegacyBackupDiscovery};
use app_core::android_backup::{AndroidBackupManifest, MAX_ANDROID_BACKUP_BYTES};
#[cfg(windows)]
use app_core::android_cleanup::{
    AndroidLegacySuspendedBackup, MAX_ANDROID_LEGACY_SUSPENDED_BACKUP_BYTES,
};
#[cfg(windows)]
use app_core::android_quickapps::{
    AndroidLegacyQuickAppSettingBackup, MAX_LEGACY_QUICKAPP_BACKUP_BYTES,
};
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use app_core::operation_id::OperationId;
use std::path::{Component, Path, PathBuf};

const MAX_BACKUP_FILES: usize = 20_000;
#[cfg(windows)]
const MAX_LEGACY_ROOT_ENTRIES: usize = 2_048;
#[cfg(windows)]
const MAX_LEGACY_DIRECTORY_ENTRIES: usize = 32;
#[cfg(windows)]
const MAX_LEGACY_MODEL_NAME_BYTES: usize = 128;

#[cfg(windows)]
const LEGACY_BACKUP_FILE_NAMES: [&str; 10] = [
    "info.txt",
    "sys.txt",
    "user.txt",
    "disabled.txt",
    "notif.txt",
    "settings-before.txt",
    "stay_on.txt",
    "channels.tsv",
    "suspended.txt",
    "quickapp-setting.json",
];

#[derive(Clone, Copy, Debug, Default)]
pub struct AndroidBackupStore;

impl AndroidBackupStore {
    #[cfg(not(windows))]
    pub fn discover_legacy_backups(
        &self,
        cancellation: &app_core::cancellation::CancellationToken,
    ) -> Result<AndroidLegacyBackupDiscovery, AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new(
                "旧版 Android 备份发现已取消；未读取文件内容。",
            ));
        }
        Ok(AndroidLegacyBackupDiscovery::default())
    }

    /// Counts recognized legacy AndroidAdCleaner backup directories and ordinary files.
    /// This deliberately does not open any backup file or make its contents restorable.
    #[cfg(windows)]
    pub fn discover_legacy_backups(
        &self,
        cancellation: &app_core::cancellation::CancellationToken,
    ) -> Result<AndroidLegacyBackupDiscovery, AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new(
                "旧版 Android 备份发现已取消；未读取文件内容。",
            ));
        }
        let root = legacy_android_backup_directory()?;
        ensure_path_safe(&root)?;
        let root_metadata = match std::fs::symlink_metadata(&root) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(AndroidLegacyBackupDiscovery::default());
            }
            Err(_) => {
                return Err(AppError::new(
                    "无法安全检查旧版 Android 备份目录；未读取文件内容。",
                ));
            }
        };
        if is_reparse_point(&root_metadata) || !root_metadata.file_type().is_dir() {
            return Err(AppError::new(
                "旧版 Android 备份位置不是普通目录或包含重解析点；未读取文件内容。",
            ));
        }

        let mut discovery = AndroidLegacyBackupDiscovery {
            legacy_root_present: true,
            ..AndroidLegacyBackupDiscovery::default()
        };
        ensure_path_safe(&root)?;
        let entries = std::fs::read_dir(&root)
            .map_err(|_| AppError::new("无法枚举旧版 Android 备份目录；未读取文件内容。"))?;
        for (index, entry) in entries.enumerate() {
            if cancellation.is_cancelled() {
                return Err(AppError::new(
                    "旧版 Android 备份发现已取消；未读取文件内容。",
                ));
            }
            if index >= MAX_LEGACY_ROOT_ENTRIES {
                discovery.scan_limited = true;
                break;
            }
            let entry = entry
                .map_err(|_| AppError::new("枚举旧版 Android 备份目录失败；未读取文件内容。"))?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !is_legacy_backup_directory_name(&name) {
                continue;
            }
            let directory = entry.path();
            let metadata = match std::fs::symlink_metadata(&directory) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    discovery.scan_limited = true;
                    continue;
                }
                Err(_) => {
                    return Err(AppError::new(
                        "无法检查旧版 Android 备份目录项；未读取文件内容。",
                    ));
                }
            };
            if is_reparse_point(&metadata) || !metadata.file_type().is_dir() {
                continue;
            }
            ensure_path_safe(&directory)?;

            discovery.recognized_backup_directories =
                discovery.recognized_backup_directories.saturating_add(1);
            let file_count =
                count_legacy_backup_files(&directory, cancellation, &mut discovery.scan_limited)?;
            discovery.recognized_regular_files = discovery
                .recognized_regular_files
                .saturating_add(file_count);
        }
        Ok(discovery)
    }

    /// Reads one explicitly selected, recognized legacy quick-app backup without modifying it.
    #[cfg(windows)]
    pub fn read_legacy_quickapp_setting_backup(
        &self,
        selected_path: &Path,
        expected_serial: &str,
        cancellation: &app_core::cancellation::CancellationToken,
    ) -> Result<AndroidLegacyQuickAppSettingBackup, AppError> {
        use std::io::Read;

        if cancellation.is_cancelled() {
            return Err(AppError::new("旧版快应用备份读取已取消；未读取文件内容。"));
        }
        if !selected_path.is_absolute()
            || !selected_path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case("quickapp-setting.json"))
        {
            return Err(AppError::new(
                "旧版快应用备份必须是当前用户旧版备份目录中的 quickapp-setting.json。",
            ));
        }

        let root = legacy_android_backup_directory()?;
        let parent = selected_path
            .parent()
            .ok_or_else(|| AppError::new("旧版快应用备份路径无效。"))?;
        ensure_path_safe(&root)?;
        ensure_path_safe(parent)?;
        ensure_path_safe(selected_path)?;
        let root_metadata = std::fs::symlink_metadata(&root)
            .map_err(|_| AppError::new("当前用户旧版 Android 备份目录不可用。"))?;
        let parent_metadata = std::fs::symlink_metadata(parent)
            .map_err(|_| AppError::new("所选旧版快应用备份目录不可用。"))?;
        if is_reparse_point(&root_metadata)
            || !root_metadata.file_type().is_dir()
            || is_reparse_point(&parent_metadata)
            || !parent_metadata.file_type().is_dir()
        {
            return Err(AppError::new(
                "旧版快应用备份路径必须由普通目录组成；未读取文件内容。",
            ));
        }
        let directory_name = parent
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| AppError::new("所选旧版快应用备份目录名称无效。"))?;
        if !is_legacy_backup_directory_name(directory_name) {
            return Err(AppError::new(
                "所选目录不是已识别的旧版 Android 备份目录；未读取文件内容。",
            ));
        }
        let canonical_root = std::fs::canonicalize(&root)
            .map_err(|_| AppError::new("当前用户旧版 Android 备份目录不可用。"))?;
        let canonical_parent = std::fs::canonicalize(parent)
            .map_err(|_| AppError::new("所选旧版快应用备份目录不可用。"))?;
        if canonical_parent.parent() != Some(canonical_root.as_path()) {
            return Err(AppError::new(
                "所选旧版快应用备份不在当前用户旧版备份根目录的直接子目录中。",
            ));
        }

        let file = std::fs::File::open(selected_path)
            .map_err(|_| AppError::new("无法打开所选旧版快应用备份；未修改设备。"))?;
        ensure_path_safe(&root)?;
        ensure_path_safe(parent)?;
        ensure_path_safe(selected_path)?;
        let handle_metadata = file
            .metadata()
            .map_err(|_| AppError::new("无法检查所选旧版快应用备份；未修改设备。"))?;
        let path_metadata = std::fs::symlink_metadata(selected_path)
            .map_err(|_| AppError::new("所选旧版快应用备份路径已变化；未修改设备。"))?;
        if !handle_metadata.file_type().is_file()
            || is_reparse_point(&path_metadata)
            || !path_metadata.file_type().is_file()
            || handle_metadata.len() > MAX_LEGACY_QUICKAPP_BACKUP_BYTES as u64
            || !same_file_identity(&file, selected_path)
        {
            return Err(AppError::new(
                "所选旧版快应用备份不是有效的普通文件或超过大小限制；未修改设备。",
            ));
        }
        let mut reader = file
            .try_clone()
            .map_err(|_| AppError::new("无法安全读取所选旧版快应用备份；未修改设备。"))?;
        let mut bytes = Vec::with_capacity(handle_metadata.len() as usize);
        reader
            .by_ref()
            .take((MAX_LEGACY_QUICKAPP_BACKUP_BYTES as u64) + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| AppError::new("读取所选旧版快应用备份失败；未修改设备。"))?;
        if cancellation.is_cancelled() {
            return Err(AppError::new("旧版快应用备份读取已取消；未修改设备。"));
        }
        let final_handle_metadata = file
            .metadata()
            .map_err(|_| AppError::new("无法复核所选旧版快应用备份；未修改设备。"))?;
        if bytes.len() != handle_metadata.len() as usize
            || final_handle_metadata.len() != handle_metadata.len()
            || !same_file_identity(&file, selected_path)
        {
            return Err(AppError::new(
                "所选旧版快应用备份在读取期间发生变化；未修改设备。",
            ));
        }
        AndroidLegacyQuickAppSettingBackup::parse(&bytes, expected_serial).map_err(AppError::new)
    }

    /// Reads one explicitly selected legacy `suspended.txt` without changing the file or device.
    #[cfg(windows)]
    pub fn read_legacy_suspended_backup(
        &self,
        selected_path: &Path,
        cancellation: &app_core::cancellation::CancellationToken,
    ) -> Result<AndroidLegacySuspendedBackup, AppError> {
        use std::io::Read;

        if cancellation.is_cancelled() {
            return Err(AppError::new("旧版组件备份读取已取消；未读取文件内容。"));
        }
        if !selected_path.is_absolute()
            || !selected_path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case("suspended.txt"))
        {
            return Err(AppError::new(
                "旧版组件备份必须是当前用户旧版 Android 备份目录中的 suspended.txt。",
            ));
        }

        let root = legacy_android_backup_directory()?;
        let parent = selected_path
            .parent()
            .ok_or_else(|| AppError::new("旧版组件备份路径无效。"))?;
        ensure_path_safe(&root)?;
        ensure_path_safe(parent)?;
        ensure_path_safe(selected_path)?;
        let root_metadata = std::fs::symlink_metadata(&root)
            .map_err(|_| AppError::new("当前用户旧版 Android 备份目录不可用。"))?;
        let parent_metadata = std::fs::symlink_metadata(parent)
            .map_err(|_| AppError::new("所选旧版组件备份目录不可用。"))?;
        if is_reparse_point(&root_metadata)
            || !root_metadata.file_type().is_dir()
            || is_reparse_point(&parent_metadata)
            || !parent_metadata.file_type().is_dir()
        {
            return Err(AppError::new(
                "旧版组件备份路径必须由普通目录组成；未读取文件内容。",
            ));
        }
        let directory_name = parent
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| AppError::new("所选旧版组件备份目录名称无效。"))?;
        if !is_legacy_backup_directory_name(directory_name) {
            return Err(AppError::new(
                "所选目录不是已识别的旧版 Android 备份目录；未读取文件内容。",
            ));
        }
        let canonical_root = std::fs::canonicalize(&root)
            .map_err(|_| AppError::new("当前用户旧版 Android 备份目录不可用。"))?;
        let canonical_parent = std::fs::canonicalize(parent)
            .map_err(|_| AppError::new("所选旧版组件备份目录不可用。"))?;
        if canonical_parent.parent() != Some(canonical_root.as_path()) {
            return Err(AppError::new(
                "所选旧版组件备份不在当前用户旧版备份根目录的直接子目录中。",
            ));
        }

        let file = std::fs::File::open(selected_path)
            .map_err(|_| AppError::new("无法打开所选旧版组件备份；未修改设备。"))?;
        ensure_path_safe(&root)?;
        ensure_path_safe(parent)?;
        ensure_path_safe(selected_path)?;
        let handle_metadata = file
            .metadata()
            .map_err(|_| AppError::new("无法检查所选旧版组件备份；未修改设备。"))?;
        let path_metadata = std::fs::symlink_metadata(selected_path)
            .map_err(|_| AppError::new("所选旧版组件备份路径已变化；未修改设备。"))?;
        if !handle_metadata.file_type().is_file()
            || is_reparse_point(&path_metadata)
            || !path_metadata.file_type().is_file()
            || handle_metadata.len() > MAX_ANDROID_LEGACY_SUSPENDED_BACKUP_BYTES as u64
            || !same_file_identity(&file, selected_path)
        {
            return Err(AppError::new(
                "所选旧版组件备份不是有效的普通文件或超过大小限制；未修改设备。",
            ));
        }
        let mut reader = file
            .try_clone()
            .map_err(|_| AppError::new("无法安全读取所选旧版组件备份；未修改设备。"))?;
        let mut bytes = Vec::with_capacity(handle_metadata.len() as usize);
        reader
            .by_ref()
            .take((MAX_ANDROID_LEGACY_SUSPENDED_BACKUP_BYTES as u64) + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| AppError::new("读取所选旧版组件备份失败；未修改设备。"))?;
        if cancellation.is_cancelled() {
            return Err(AppError::new("旧版组件备份读取已取消；未修改设备。"));
        }
        let final_handle_metadata = file
            .metadata()
            .map_err(|_| AppError::new("无法复核所选旧版组件备份；未修改设备。"))?;
        if bytes.len() != handle_metadata.len() as usize
            || final_handle_metadata.len() != handle_metadata.len()
            || !same_file_identity(&file, selected_path)
        {
            return Err(AppError::new(
                "所选旧版组件备份在读取期间发生变化；未修改设备。",
            ));
        }
        AndroidLegacySuspendedBackup::parse(&bytes).map_err(AppError::new)
    }

    pub fn create(&self, manifest: &AndroidBackupManifest) -> Result<PathBuf, AppError> {
        manifest
            .validate()
            .map_err(|message| AppError::new(message).at_stage("验证 Android 备份"))?;
        let root = create_and_normalize_android_backup_directory()?;

        let stage = root.join(format!(".stage-{}", OperationId::new()));
        create_private_directory(&stage)
            .map_err(|error| AppError::new(format!("创建 Android 备份暂存目录失败：{error}")))?;
        let staged_manifest = stage.join("manifest.json");
        let result = write_manifest(&staged_manifest, manifest).and_then(|()| {
            ensure_path_safe(&stage)?;
            let destination = root.join(&manifest.backup_id);
            if destination.exists() {
                return Err(AppError::new("同名 Android 备份已存在；未覆盖原备份。"));
            }
            std::fs::rename(&stage, &destination)
                .map_err(|error| AppError::new(format!("提交 Android 备份失败：{error}")))?;
            ensure_path_safe(&destination)?;
            Ok(destination)
        });
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&stage);
        }
        result
    }

    pub fn open_backup_directory(&self) -> Result<(), AppError> {
        let directory = create_and_normalize_android_backup_directory()?;
        ensure_path_safe(&directory)?;
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            use windows::core::PCWSTR;
            use windows::Win32::UI::Shell::ShellExecuteW;
            use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

            let operation = "open".encode_utf16().chain(Some(0)).collect::<Vec<_>>();
            let directory = directory
                .as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>();
            let result = unsafe {
                ShellExecuteW(
                    None,
                    PCWSTR::from_raw(operation.as_ptr()),
                    PCWSTR::from_raw(directory.as_ptr()),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                )
            };
            if result.0 as isize <= 32 {
                return Err(AppError::new(format!(
                    "打开 Android 备份文件夹失败（ShellExecute 返回 {}）。",
                    result.0 as isize
                )));
            }
            Ok(())
        }
        #[cfg(not(windows))]
        {
            #[cfg(target_os = "macos")]
            let opener = "open";
            #[cfg(target_os = "linux")]
            let opener = "xdg-open";
            #[cfg(not(any(target_os = "macos", target_os = "linux")))]
            return Err(AppError::new("当前平台不支持打开 Android 备份文件夹。"));

            #[cfg(any(target_os = "macos", target_os = "linux"))]
            std::process::Command::new(opener)
                .arg(&directory)
                .spawn()
                .map(|_| ())
                .map_err(|error| AppError::new(format!("打开 Android 备份文件夹失败：{error}")))
        }
    }

    pub fn inspect(&self, backup_id: &str) -> Result<AndroidBackupManifest, AppError> {
        read_validated_manifest(backup_id).map(|(manifest, _)| manifest)
    }

    pub fn export_json(&self, backup_id: &str, destination: &Path) -> Result<(), AppError> {
        validate_backup_id(backup_id)?;
        if !self
            .list()?
            .iter()
            .any(|summary| summary.backup_id == backup_id)
        {
            return Err(AppError::new(
                "Android 备份不在当前有效备份索引中；未导出文件。",
            ));
        }
        let (_, bytes) = read_validated_manifest(backup_id)?;
        write_export_file(destination, &bytes)
    }

    pub fn delete(&self, backup_id: &str) -> Result<(), AppError> {
        validate_backup_id(backup_id)?;
        if !self
            .list()?
            .iter()
            .any(|summary| summary.backup_id == backup_id)
        {
            return Err(AppError::new(
                "Android 备份不在当前有效备份索引中；未删除任何文件。",
            ));
        }

        let root = android_backup_directory()?;
        let directory = root.join(backup_id);
        validate_deletable_backup_directory(&directory)?;

        // Revalidate immediately before deletion and retain a valid copy for a safe rollback
        // if the nonrecursive directory removal detects a concurrent unexpected entry.
        let (_, rollback_bytes) = read_validated_manifest(backup_id)?;
        let manifest_path = validate_deletable_backup_directory(&directory)?;
        ensure_path_safe(&root)?;
        ensure_path_safe(&manifest_path)?;
        std::fs::remove_file(&manifest_path)
            .map_err(|error| AppError::new(format!("删除 Android 备份清单失败：{error}")))?;

        if let Err(error) = std::fs::remove_dir(&directory) {
            let rollback = write_new_file(&manifest_path, &rollback_bytes);
            return match rollback {
                Ok(()) => Err(AppError::new(format!(
                    "Android 备份目录出现其他内容，未递归删除；已恢复清单，备份仍保留。目录操作失败：{error}"
                ))),
                Err(rollback_error) => Err(AppError::new(format!(
                    "Android 备份目录删除失败，且无法安全恢复清单；记录状态可能未完成，未触碰其他目录内容。目录错误：{error}；恢复错误：{rollback_error}"
                ))),
            };
        }
        Ok(())
    }

    pub fn list(&self) -> Result<Vec<AndroidBackupSummary>, AppError> {
        self.list_with_cancellation(&CancellationToken::default())
    }

    pub fn list_with_cancellation(
        &self,
        cancellation: &CancellationToken,
    ) -> Result<Vec<AndroidBackupSummary>, AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 备份列表读取已取消。"));
        }
        let root = android_backup_directory()?;
        ensure_path_safe(&root)?;
        let entries = match std::fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(AppError::new(format!("读取 Android 备份目录失败：{error}"))),
        };
        let mut summaries = Vec::new();
        for (count, entry) in entries.enumerate() {
            if cancellation.is_cancelled() {
                return Err(AppError::new("Android 备份列表读取已取消。"));
            }
            if count >= MAX_BACKUP_FILES {
                return Err(AppError::new("Android 备份数量超过扫描上限。"));
            }
            let entry = entry
                .map_err(|error| AppError::new(format!("读取 Android 备份条目失败：{error}")))?;
            let Some(backup_id) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if validate_backup_id(&backup_id).is_err() {
                continue;
            }
            if cancellation.is_cancelled() {
                return Err(AppError::new("Android 备份列表读取已取消。"));
            }
            if let Ok(manifest) = self.inspect(&backup_id) {
                summaries.push(AndroidBackupSummary {
                    backup_id: manifest.backup_id,
                    model: manifest.model,
                    android_release: manifest.android_release,
                    created_at_unix_ms: manifest.created_at_unix_ms,
                    entry_count: manifest.entries.len(),
                });
            }
        }
        summaries.sort_by(|left, right| {
            right
                .created_at_unix_ms
                .cmp(&left.created_at_unix_ms)
                .then_with(|| right.backup_id.cmp(&left.backup_id))
        });
        Ok(summaries)
    }
}

#[cfg(windows)]
fn count_legacy_backup_files(
    directory: &Path,
    cancellation: &app_core::cancellation::CancellationToken,
    scan_limited: &mut bool,
) -> Result<usize, AppError> {
    ensure_path_safe(directory)?;
    let current_metadata = match std::fs::symlink_metadata(directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            *scan_limited = true;
            return Ok(0);
        }
        Err(_) => {
            return Err(AppError::new(
                "无法复核旧版 Android 备份目录；未读取文件内容。",
            ));
        }
    };
    if is_reparse_point(&current_metadata) || !current_metadata.file_type().is_dir() {
        return Ok(0);
    }

    let entries = std::fs::read_dir(directory)
        .map_err(|_| AppError::new("无法枚举旧版 Android 备份项；未读取文件内容。"))?;
    let mut recognized_files = 0usize;
    for (index, entry) in entries.enumerate() {
        if cancellation.is_cancelled() {
            return Err(AppError::new(
                "旧版 Android 备份发现已取消；未读取文件内容。",
            ));
        }
        if index >= MAX_LEGACY_DIRECTORY_ENTRIES {
            *scan_limited = true;
            break;
        }
        let entry =
            entry.map_err(|_| AppError::new("枚举旧版 Android 备份项失败；未读取文件内容。"))?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !LEGACY_BACKUP_FILE_NAMES
            .iter()
            .any(|candidate| name.eq_ignore_ascii_case(candidate))
        {
            continue;
        }
        let metadata = match std::fs::symlink_metadata(entry.path()) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                *scan_limited = true;
                continue;
            }
            Err(_) => {
                return Err(AppError::new(
                    "无法检查旧版 Android 备份文件项；未读取文件内容。",
                ));
            }
        };
        if !is_reparse_point(&metadata) && metadata.file_type().is_file() {
            ensure_path_safe(&entry.path())?;
            recognized_files = recognized_files.saturating_add(1);
        }
    }
    Ok(recognized_files)
}

#[cfg(windows)]
fn is_legacy_backup_directory_name(name: &str) -> bool {
    let Some(model_and_date) = name.strip_suffix("-gui") else {
        let Some((model_and_date, time)) = name.rsplit_once('-') else {
            return false;
        };
        let Some((model, date)) = model_and_date.rsplit_once('-') else {
            return false;
        };
        return is_safe_legacy_model(model)
            && date.len() == 8
            && date.bytes().all(|byte| byte.is_ascii_digit())
            && time.len() == 4
            && time.bytes().all(|byte| byte.is_ascii_digit());
    };
    is_safe_legacy_model(model_and_date)
}

#[cfg(windows)]
fn is_safe_legacy_model(model: &str) -> bool {
    !model.trim().is_empty()
        && model.len() <= MAX_LEGACY_MODEL_NAME_BYTES
        && model.chars().all(|character| !character.is_control())
}

#[cfg(windows)]
fn legacy_android_backup_directory() -> Result<PathBuf, AppError> {
    let roaming_app_data = std::env::var_os("APPDATA")
        .filter(|value| !value.is_empty())
        .ok_or_else(|| AppError::new("当前用户旧版 Android 备份位置不可用。"))?;
    let root = PathBuf::from(roaming_app_data)
        .join("AndroidAdCleaner")
        .join("backups");
    if !root.is_absolute() {
        return Err(AppError::new("当前用户旧版 Android 备份位置不可用。"));
    }
    Ok(root)
}

#[cfg(windows)]
fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn read_validated_manifest(backup_id: &str) -> Result<(AndroidBackupManifest, Vec<u8>), AppError> {
    use std::io::Read;

    let root = android_backup_directory()?;
    validate_backup_id(backup_id)?;
    let directory = root.join(backup_id);
    ensure_path_safe(&directory)?;
    let manifest_path = directory.join("manifest.json");
    ensure_path_safe(&manifest_path)?;
    let file = std::fs::File::open(&manifest_path)
        .map_err(|error| AppError::new(format!("打开 Android 备份清单失败：{error}")))?;
    ensure_path_safe(&manifest_path)?;
    let handle_metadata = file
        .metadata()
        .map_err(|error| AppError::new(format!("读取 Android 备份清单信息失败：{error}")))?;
    let path_metadata = std::fs::symlink_metadata(&manifest_path)
        .map_err(|error| AppError::new(format!("读取 Android 备份清单失败：{error}")))?;
    if !handle_metadata.file_type().is_file()
        || !path_metadata.file_type().is_file()
        || handle_metadata.len() > MAX_ANDROID_BACKUP_BYTES as u64
        || !same_file_identity(&file, &manifest_path)
    {
        return Err(AppError::new("Android 备份清单不是有效的普通文件。"));
    }
    let mut bytes = Vec::with_capacity(handle_metadata.len() as usize);
    let mut reader = file.take((MAX_ANDROID_BACKUP_BYTES as u64) + 1);
    reader
        .read_to_end(&mut bytes)
        .map_err(|error| AppError::new(format!("读取 Android 备份清单失败：{error}")))?;
    if bytes.len() > MAX_ANDROID_BACKUP_BYTES {
        return Err(AppError::new("Android 备份清单超过大小限制。"));
    }
    let manifest: AndroidBackupManifest = serde_json::from_slice(&bytes)
        .map_err(|error| AppError::new(format!("解析 Android 备份清单失败：{error}")))?;
    manifest
        .validate()
        .map_err(|message| AppError::new(message).at_stage("检查 Android 备份"))?;
    if manifest.backup_id != backup_id {
        return Err(AppError::new("Android 备份目录与清单 ID 不一致。"));
    }
    Ok((manifest, bytes))
}

fn validate_deletable_backup_directory(directory: &Path) -> Result<PathBuf, AppError> {
    ensure_path_safe(directory)?;
    let metadata = std::fs::symlink_metadata(directory)
        .map_err(|error| AppError::new(format!("读取 Android 备份目录失败：{error}")))?;
    if !metadata.file_type().is_dir() {
        return Err(AppError::new(
            "Android 备份记录不是普通目录；未删除任何文件。",
        ));
    }

    let mut entries = std::fs::read_dir(directory)
        .map_err(|error| AppError::new(format!("检查 Android 备份目录失败：{error}")))?;
    let Some(entry) = entries
        .next()
        .transpose()
        .map_err(|error| AppError::new(format!("检查 Android 备份条目失败：{error}")))?
    else {
        return Err(AppError::new("Android 备份目录缺少清单；未删除任何文件。"));
    };
    if entries
        .next()
        .transpose()
        .map_err(|error| AppError::new(format!("检查 Android 备份条目失败：{error}")))?
        .is_some()
    {
        return Err(AppError::new(
            "Android 备份目录包含清单以外的内容；为保护其他文件，未删除任何文件。",
        ));
    }
    if entry.file_name() != "manifest.json" {
        return Err(AppError::new(
            "Android 备份目录包含未预期的内容；未删除任何文件。",
        ));
    }
    let manifest_path = entry.path();
    ensure_path_safe(&manifest_path)?;
    let metadata = std::fs::symlink_metadata(&manifest_path)
        .map_err(|error| AppError::new(format!("读取 Android 备份清单失败：{error}")))?;
    if !metadata.file_type().is_file() || metadata.len() > MAX_ANDROID_BACKUP_BYTES as u64 {
        return Err(AppError::new(
            "Android 备份目录中的清单不是有效的普通文件；未删除任何文件。",
        ));
    }
    Ok(manifest_path)
}

fn write_export_file(destination: &Path, bytes: &[u8]) -> Result<(), AppError> {
    use std::io::Write;

    if !destination.is_absolute() {
        return Err(AppError::new("Android 备份导出路径必须是绝对路径。"));
    }
    let parent = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| AppError::new("Android 备份导出路径缺少父目录。"))?;
    ensure_path_safe(parent)?;
    ensure_path_safe(destination)?;
    let parent_metadata = std::fs::symlink_metadata(parent)
        .map_err(|error| AppError::new(format!("读取导出父目录失败：{error}")))?;
    if !parent_metadata.file_type().is_dir() {
        return Err(AppError::new("Android 备份导出父路径不是普通目录。"));
    }
    match std::fs::symlink_metadata(destination) {
        Ok(_) => return Err(AppError::new("目标文件已存在；为保护原文件，未覆盖。")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(AppError::new(format!("检查导出目标失败：{error}")));
        }
    }

    let mut file = open_new_private_file(destination).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            AppError::new("目标文件已存在；为保护原文件，未覆盖。")
        } else {
            AppError::new(format!("创建 Android 备份导出文件失败：{error}"))
        }
    })?;
    let created_metadata = file.metadata().ok();
    let write_result = file
        .write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| AppError::new(format!("写入 Android 备份导出文件失败：{error}")));
    let same_created_file = write_result.is_err()
        && created_metadata.is_some()
        && same_file_identity(&file, destination);
    drop(file);
    if let Err(error) = write_result {
        if same_created_file {
            if let Err(cleanup_error) = std::fs::remove_file(destination) {
                return Err(AppError::new(format!(
                    "{error}；本次新建的导出文件清理失败：{cleanup_error}"
                )));
            }
        } else {
            return Err(AppError::new(format!(
                "{error}；无法确认目标仍是本次新建文件，因此未删除该路径。"
            )));
        }
        return Err(error);
    }
    Ok(())
}

#[cfg(windows)]
fn same_file_identity(file: &std::fs::File, path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };

    let open_path = path
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let path_handle = unsafe {
        CreateFileW(
            PCWSTR::from_raw(open_path.as_ptr()),
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
    };
    let Ok(path_handle) = path_handle else {
        return false;
    };

    let mut file_info = BY_HANDLE_FILE_INFORMATION::default();
    let mut path_info = BY_HANDLE_FILE_INFORMATION::default();
    let file_handle = HANDLE(file.as_raw_handle() as isize);
    let file_read = unsafe { GetFileInformationByHandle(file_handle, &mut file_info) };
    let path_read = unsafe { GetFileInformationByHandle(path_handle, &mut path_info) };
    let _ = unsafe { CloseHandle(path_handle) };
    let file_index =
        (u64::from(file_info.nFileIndexHigh) << 32) | u64::from(file_info.nFileIndexLow);
    let path_index =
        (u64::from(path_info.nFileIndexHigh) << 32) | u64::from(path_info.nFileIndexLow);
    file_read.as_bool()
        && path_read.as_bool()
        && path_info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
        && path_info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 == 0
        && file_index != 0
        && file_index == path_index
        && file_info.dwVolumeSerialNumber != 0
        && file_info.dwVolumeSerialNumber == path_info.dwVolumeSerialNumber
}

#[cfg(not(windows))]
fn same_file_identity(file: &std::fs::File, path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let Ok(file_metadata) = file.metadata() else {
            return false;
        };
        let Ok(path_metadata) = std::fs::symlink_metadata(path) else {
            return false;
        };
        path_metadata.file_type().is_file()
            && file_metadata.dev() == path_metadata.dev()
            && file_metadata.ino() == path_metadata.ino()
    }
    #[cfg(not(unix))]
    {
        let _ = (file, path);
        false
    }
}

fn write_new_file(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    use std::io::Write;

    ensure_path_safe(path)?;
    let mut file = open_new_private_file(path)
        .map_err(|error| AppError::new(format!("创建 Android 备份清单恢复文件失败：{error}")))?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| AppError::new(format!("恢复 Android 备份清单失败：{error}")))
}

fn android_backup_directory() -> Result<PathBuf, AppError> {
    let directory = android_backup_data_base_directory()?
        .join("AntiDefender")
        .join("Android")
        .join("backups");
    if !directory.is_absolute()
        || directory
            .components()
            .any(|component| matches!(component, Component::CurDir | Component::ParentDir))
    {
        return Err(AppError::new(
            "Android 备份路径必须是无相对跳转的绝对路径。",
        ));
    }
    Ok(directory)
}

fn android_backup_data_base_directory() -> Result<PathBuf, AppError> {
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        return Err(AppError::new("当前平台不支持保存 Android 备份。"));
    }

    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    {
        #[cfg(windows)]
        let directory = std::env::var_os("LOCALAPPDATA")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| AppError::new("未设置 LOCALAPPDATA，无法保存 Android 备份。"))?;
        #[cfg(target_os = "macos")]
        let directory = home_directory()?
            .join("Library")
            .join("Application Support");
        #[cfg(target_os = "linux")]
        let directory = match std::env::var_os("XDG_DATA_HOME").filter(|value| !value.is_empty()) {
            Some(value) => PathBuf::from(value),
            None => home_directory()?.join(".local").join("share"),
        };

        if !directory.is_absolute()
            || directory
                .components()
                .any(|component| matches!(component, Component::CurDir | Component::ParentDir))
        {
            return Err(AppError::new(
                "Android 应用数据目录必须是无相对跳转的绝对路径。",
            ));
        }
        Ok(directory)
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn home_directory() -> Result<PathBuf, AppError> {
    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| AppError::new("未设置 HOME，无法保存 Android 备份。"))?;
    if !home.is_absolute()
        || home
            .components()
            .any(|component| matches!(component, Component::CurDir | Component::ParentDir))
    {
        return Err(AppError::new("HOME 必须是无相对跳转的绝对路径。"));
    }
    Ok(home)
}

fn create_and_normalize_android_backup_directory() -> Result<PathBuf, AppError> {
    let data_base = android_backup_data_base_directory()?;
    let directory = android_backup_directory()?;
    ensure_path_safe(&directory)?;
    std::fs::create_dir_all(&directory)
        .map_err(|error| AppError::new(format!("创建 Android 备份目录失败：{error}")))?;
    ensure_path_safe(&directory)?;
    set_private_directory_permissions(&directory)?;

    let canonical_data_base = std::fs::canonicalize(&data_base)
        .map_err(|error| AppError::new(format!("规范化 Android 应用数据目录失败：{error}")))?;
    let canonical_directory = std::fs::canonicalize(&directory)
        .map_err(|error| AppError::new(format!("规范化 Android 备份目录失败：{error}")))?;
    ensure_path_safe(&canonical_data_base)?;
    ensure_path_safe(&canonical_directory)?;
    let relative = canonical_directory
        .strip_prefix(&canonical_data_base)
        .map_err(|_| AppError::new("Android 备份目录逃逸出应用数据目录；拒绝打开。"))?;
    let expected_components = ["AntiDefender", "Android", "backups"];
    let relative_components = relative.components().collect::<Vec<_>>();
    let matches_expected_location = relative_components.len() == expected_components.len()
        && relative_components
            .iter()
            .zip(expected_components)
            .all(|(component, expected)| match component {
                Component::Normal(value) => value.to_str().is_some_and(|value| {
                    #[cfg(windows)]
                    {
                        value.eq_ignore_ascii_case(expected)
                    }
                    #[cfg(not(windows))]
                    {
                        value == expected
                    }
                }),
                _ => false,
            });
    if !matches_expected_location {
        return Err(AppError::new(
            "规范化后的 Android 备份目录不匹配应用数据路径；拒绝打开。",
        ));
    }
    Ok(canonical_directory)
}

fn validate_backup_id(value: &str) -> Result<(), AppError> {
    if value.is_empty()
        || value.len() > 80
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
    {
        return Err(AppError::new("Android 备份 ID 无效。"));
    }
    Ok(())
}

fn write_manifest(path: &Path, manifest: &AndroidBackupManifest) -> Result<(), AppError> {
    use std::io::Write;
    let bytes = serde_json::to_vec_pretty(manifest)
        .map_err(|error| AppError::new(format!("序列化 Android 备份失败：{error}")))?;
    if bytes.len() > MAX_ANDROID_BACKUP_BYTES {
        return Err(AppError::new("Android 备份清单超过大小限制。"));
    }
    ensure_path_safe(path)?;
    let mut file = open_new_private_file(path)
        .map_err(|error| AppError::new(format!("创建 Android 备份清单失败：{error}")))?;
    file.write_all(&bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| AppError::new(format!("写入 Android 备份清单失败：{error}")))
}

fn open_new_private_file(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn create_private_directory(path: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

fn set_private_directory_permissions(path: &Path) -> Result<(), AppError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
            .map_err(|error| AppError::new(format!("设置 Android 备份目录权限失败：{error}")))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn ensure_path_safe(path: &Path) -> Result<(), AppError> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::Storage::FileSystem::{
            GetFileAttributesW, FILE_ATTRIBUTE_REPARSE_POINT,
        };
        let mut current = Some(path);
        while let Some(ancestor) = current {
            let wide = ancestor
                .as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>();
            let attributes = unsafe { GetFileAttributesW(PCWSTR::from_raw(wide.as_ptr())) };
            if attributes == u32::MAX {
                let error = std::io::Error::last_os_error();
                if matches!(
                    error.raw_os_error(),
                    Some(code)
                        if code == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND.0 as i32
                            || code == windows::Win32::Foundation::ERROR_PATH_NOT_FOUND.0 as i32
                ) {
                    current = ancestor.parent();
                    continue;
                }
                return Err(AppError::new(format!("检查 Android 备份路径失败：{error}")));
            }
            if attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                return Err(AppError::new(
                    "Android 备份路径包含重解析点；为保护备份已停止操作。",
                ));
            }
            current = ancestor.parent();
        }
    }
    #[cfg(not(windows))]
    {
        let mut current = Some(path);
        while let Some(ancestor) = current {
            if let Ok(metadata) = std::fs::symlink_metadata(ancestor) {
                if metadata.file_type().is_symlink() {
                    return Err(AppError::new(
                        "Android 备份路径包含符号链接；为保护备份已停止操作。",
                    ));
                }
            }
            current = ancestor.parent();
        }
    }
    Ok(())
}

#[test]
fn export_never_overwrites_and_extra_files_block_backup_deletion() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let manifest = root.join("manifest.json");
    write_export_file(&manifest, b"{}").unwrap();
    assert!(write_export_file(&manifest, b"replacement").is_err());
    assert_eq!(std::fs::read(&manifest).unwrap(), b"{}");
    assert_eq!(validate_deletable_backup_directory(&root).unwrap(), manifest);
    let extra = root.join("notes.txt");
    std::fs::write(&extra, b"keep").unwrap();
    assert!(validate_deletable_backup_directory(&root).is_err());
    assert_eq!(std::fs::read(&extra).unwrap(), b"keep");
    assert!(manifest.exists());
}

#[test]
fn invalid_backup_ids_stop_before_filesystem_access() {
    for id in ["", "../other", "a/b", "backup.json", &"a".repeat(81)] {
        assert!(AndroidBackupStore.inspect(id).is_err());
    }
    assert!(validate_backup_id("abcd-1234").is_ok());
}
