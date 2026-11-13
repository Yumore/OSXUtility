use app_android_backup::AndroidBackupStore;
pub use app_android_backup::AndroidBackupSummary;
pub use app_android_backup::AndroidLegacyBackupDiscovery;
use app_core::android_backup::{
    android_device_identity_digest, AndroidBackupAvailability, AndroidBackupEntry,
    AndroidBackupGlobalSetting, AndroidBackupManifest,
};
#[cfg(windows)]
use app_core::android_cleanup::AndroidLegacySuspendedBackup;
#[cfg(windows)]
use app_core::android_quickapps::AndroidLegacyQuickAppSettingBackup;
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_MODEL_BYTES: usize = 128;
const MAX_RELEASE_BYTES: usize = 64;
const MSA_PACKAGES: [&str; 2] = ["com.miui.systemAdSolution", "com.miui.msa.global"];

#[derive(Clone, Debug, Default)]
pub struct AndroidBackupRequest {
    /// State records must come from the caller's read-only device inspection.
    pub entries: Vec<AndroidBackupEntry>,
}

#[derive(Clone, Debug, Default)]
pub struct AndroidBackupProvider {
    store: AndroidBackupStore,
}

impl AndroidBackupProvider {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn create(
        &self,
        session: &super::AndroidDeviceSession,
        request: AndroidBackupRequest,
        cancellation: &CancellationToken,
    ) -> Result<AndroidBackupManifest, AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 备份已取消。"));
        }
        session.with_exclusive(|session| {
            self.create_locked_with_cancellation(session, request.entries, cancellation)
        })
    }

    /// Adds supported Xiaomi MSA package-level network states to a read-only backup preview.
    /// The returned flag is false only when the selected entries contain MSA packages but the
    /// device does not expose the complete upstream connectivity interface.
    pub fn capture_supported_msa_network_state(
        &self,
        session: &super::AndroidDeviceSession,
        entries: &mut Vec<AndroidBackupEntry>,
    ) -> Result<bool, AppError> {
        session.with_exclusive(|session| capture_msa_network_state(session, entries))
    }

    pub(crate) fn create_locked(
        &self,
        session: &super::AndroidDeviceSession,
        entries: Vec<AndroidBackupEntry>,
    ) -> Result<AndroidBackupManifest, AppError> {
        self.create_locked_with_cancellation(session, entries, &CancellationToken::default())
    }

    pub(crate) fn create_locked_with_cancellation(
        &self,
        session: &super::AndroidDeviceSession,
        mut entries: Vec<AndroidBackupEntry>,
        cancellation: &CancellationToken,
    ) -> Result<AndroidBackupManifest, AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 备份已取消；未创建备份。"));
        }
        if entries.iter().any(|entry| {
            matches!(
                entry,
                AndroidBackupEntry::GlobalSetting {
                    key: AndroidBackupGlobalSetting::StayOnWhilePluggedIn,
                    ..
                }
            )
        }) {
            return Err(AppError::new(
                "备份请求不能自行指定插电常亮原值；将从当前设备读取。",
            ));
        }
        // Some OEM ROMs return `null` or an unknown value for this optional global setting.
        // Keep the requested package/settings backup usable in that case; restore operations
        // that require this setting will reject a backup without the exact value.
        if let Some(stay_on) = read_stay_on_while_plugged_in(session)? {
            entries.push(AndroidBackupEntry::GlobalSetting {
                key: AndroidBackupGlobalSetting::StayOnWhilePluggedIn,
                value: stay_on,
            });
        }
        let _ = capture_msa_network_state(session, &mut entries)?;
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 备份已取消；未创建备份。"));
        }
        let model = read_property(session, "ro.product.model")?;
        let android_release = read_android_release(session)?;
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 备份已取消；未创建备份。"));
        }
        if model.trim().is_empty()
            || model.len() > MAX_MODEL_BYTES
            || android_release.trim().is_empty()
            || android_release.len() > MAX_RELEASE_BYTES
        {
            return Err(AppError::new(
                "无法安全识别当前手机型号或 Android 版本；未创建备份。",
            ));
        }
        let digest = android_device_identity_digest(session.serial())
            .map_err(|message| AppError::new(message))?;
        let created_at_unix_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| AppError::new("系统时间无效，无法创建 Android 备份。"))?
            .as_millis()
            .try_into()
            .map_err(|_| AppError::new("系统时间超出 Android 备份可表示范围。"))?;
        let manifest = AndroidBackupManifest {
            schema_version: app_core::android_backup::ANDROID_BACKUP_SCHEMA_VERSION,
            backup_id: app_core::operation_id::OperationId::new().to_string(),
            device_identity_digest: digest,
            model,
            android_release,
            created_at_unix_ms,
            entries,
        };
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 备份已取消；未创建备份。"));
        }
        self.store.create(&manifest)?;
        Ok(manifest)
    }

    pub fn inspect(&self, backup_id: &str) -> Result<AndroidBackupManifest, AppError> {
        self.store.inspect(backup_id)
    }

    pub fn list(&self) -> Result<Vec<AndroidBackupSummary>, AppError> {
        self.store.list()
    }

    pub fn list_with_cancellation(
        &self,
        cancellation: &CancellationToken,
    ) -> Result<Vec<AndroidBackupSummary>, AppError> {
        self.store.list_with_cancellation(cancellation)
    }

    pub fn export_json(
        &self,
        backup_id: &str,
        destination: &std::path::Path,
    ) -> Result<(), AppError> {
        self.store.export_json(backup_id, destination)
    }

    pub fn delete(&self, backup_id: &str) -> Result<(), AppError> {
        self.store.delete(backup_id)
    }

    pub fn open_backup_directory(&self) -> Result<(), AppError> {
        self.store.open_backup_directory()
    }

    /// Reports whether the newest valid backup for the current model is bound to this device.
    ///
    /// The upstream status command exposes a model-scoped backup path. This safer summary checks
    /// the stored one-way device identity before reporting availability and never returns the
    /// path, backup ID, manifest, or serial. If the newest same-model record belongs to another
    /// device, the result is Unknown rather than claiming that no older matching backup exists.
    pub fn latest_for_device_model_status(
        &self,
        session: &super::AndroidDeviceSession,
        current_model: Option<&str>,
        cancellation: &CancellationToken,
    ) -> Result<AndroidBackupAvailability, AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 备份状态检查已取消。"));
        }

        let backups = match self.store.list() {
            Ok(backups) => backups,
            Err(_) => return Ok(AndroidBackupAvailability::Unknown),
        };
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 备份状态检查已取消。"));
        }
        if backups.is_empty() {
            return Ok(AndroidBackupAvailability::NoIndexedBackups);
        }

        let Some(model) = current_model.filter(|model| !model.trim().is_empty()) else {
            return Ok(AndroidBackupAvailability::Unknown);
        };
        let Some(latest_for_model) = backups.iter().find(|backup| backup.model == model) else {
            return Ok(AndroidBackupAvailability::Unknown);
        };

        match self.verify_device(session, &latest_for_model.backup_id, cancellation) {
            Ok(_) => Ok(AndroidBackupAvailability::AvailableForDevice),
            Err(_) if cancellation.is_cancelled() => {
                Err(AppError::new("Android 备份状态检查已取消。"))
            }
            Err(_) => Ok(AndroidBackupAvailability::Unknown),
        }
    }

    pub fn discover_legacy_backups(
        &self,
        cancellation: &CancellationToken,
    ) -> Result<AndroidLegacyBackupDiscovery, AppError> {
        self.store.discover_legacy_backups(cancellation)
    }

    #[cfg(windows)]
    pub fn read_legacy_suspended_backup(
        &self,
        selected_path: &std::path::Path,
        cancellation: &CancellationToken,
    ) -> Result<AndroidLegacySuspendedBackup, AppError> {
        self.store
            .read_legacy_suspended_backup(selected_path, cancellation)
    }

    #[cfg(windows)]
    pub fn read_legacy_quickapp_setting_backup(
        &self,
        selected_path: &std::path::Path,
        expected_serial: &str,
        cancellation: &CancellationToken,
    ) -> Result<AndroidLegacyQuickAppSettingBackup, AppError> {
        self.store
            .read_legacy_quickapp_setting_backup(selected_path, expected_serial, cancellation)
    }

    pub fn verify_device(
        &self,
        session: &super::AndroidDeviceSession,
        backup_id: &str,
        cancellation: &CancellationToken,
    ) -> Result<AndroidBackupManifest, AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 备份检查已取消。"));
        }
        let manifest = self.store.inspect(backup_id)?;
        session.with_exclusive(|session| {
            let digest = android_device_identity_digest(session.serial())
                .map_err(|message| AppError::new(message))?;
            if digest != manifest.device_identity_digest {
                return Err(AppError::new(
                    "备份属于另一台手机；为避免恢复到错误设备，已停止操作。",
                ));
            }
            Ok(manifest)
        })
    }
}

fn capture_msa_network_state(
    session: &super::AndroidDeviceSession,
    entries: &mut Vec<AndroidBackupEntry>,
) -> Result<bool, AppError> {
    let msa_packages = entries
        .iter()
        .filter_map(|entry| match entry {
            AndroidBackupEntry::PackageSuspension { package_name, .. }
                if is_msa_package(package_name) =>
            {
                Some(package_name.clone())
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    if msa_packages.is_empty() {
        return Ok(true);
    }
    let supported = supports_msa_network_restriction(session)?;
    let provided_network_entries = entries
        .iter()
        .filter_map(|entry| match entry {
            AndroidBackupEntry::PackageNetworkAccess {
                package_name,
                enabled,
            } => Some((package_name.clone(), *enabled)),
            _ => None,
        })
        .collect::<Vec<_>>();
    if !supported {
        if !provided_network_entries.is_empty() {
            return Err(AppError::new(
                "MSA 联网接口在备份前不可用；未创建不完整的状态备份。",
            ));
        }
        return Ok(false);
    }
    for package_name in msa_packages {
        let enabled = read_msa_network_enabled(session, &package_name)?;
        if let Some((_, recorded)) = provided_network_entries
            .iter()
            .find(|(recorded_package, _)| recorded_package.eq_ignore_ascii_case(&package_name))
        {
            if enabled != *recorded {
                return Err(AppError::new(
                    "MSA 联网状态在生成备份期间发生变化；未创建备份。",
                ));
            }
        } else {
            entries.push(AndroidBackupEntry::PackageNetworkAccess {
                package_name,
                enabled,
            });
        }
    }
    Ok(true)
}

fn supports_msa_network_restriction(
    session: &super::AndroidDeviceSession,
) -> Result<bool, AppError> {
    let output = session.run_shell_locked(&["cmd", "connectivity", "help"])?;
    if output.cancelled {
        return Err(AppError::new("读取 MSA 联网接口时已取消；未创建备份。"));
    }
    if output.timed_out
        || output.stdout_truncated
        || output.stderr_truncated
        || output.exit_code != Some(0)
    {
        return Ok(false);
    }
    let help = format!("{}\n{}", output.stdout, output.stderr);
    let required = [
        "set-package-networking-enabled",
        "get-package-networking-enabled",
        "set-chain3-enabled",
        "get-chain3-enabled",
    ];
    Ok(required.iter().all(|command| {
        help.lines()
            .filter_map(|line| line.split_whitespace().next())
            .any(|listed| listed == *command)
    }))
}

fn read_msa_network_enabled(
    session: &super::AndroidDeviceSession,
    package_name: &str,
) -> Result<bool, AppError> {
    let output = session.run_shell_locked(&[
        "cmd",
        "connectivity",
        "get-package-networking-enabled",
        package_name,
    ])?;
    if output.cancelled
        || output.timed_out
        || output.stdout_truncated
        || output.stderr_truncated
        || output.exit_code != Some(0)
    {
        return Err(AppError::new(
            "无法确认 MSA 原联网策略；未创建 Android 备份。",
        ));
    }
    let value = output.stdout.trim().to_ascii_lowercase();
    let package = package_name.to_ascii_lowercase();
    match value.as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ if value == format!("{package}:allow") => Ok(true),
        _ if value == format!("{package}:deny") => Ok(false),
        _ => Err(AppError::new("MSA 返回未知联网状态；未创建 Android 备份。")),
    }
}

fn is_msa_package(package_name: &str) -> bool {
    MSA_PACKAGES
        .iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(package_name))
}

fn read_property(
    session: &super::AndroidDeviceSession,
    property: &str,
) -> Result<String, AppError> {
    let output = session.run_shell_locked(&["getprop", property])?;
    if output.cancelled
        || output.timed_out
        || output.exit_code != Some(0)
        || output.stdout_truncated
    {
        return Err(AppError::new("读取手机型号信息失败；未创建备份。"));
    }
    let value = output.stdout.trim();
    if value.chars().any(char::is_control) || value.len() > MAX_MODEL_BYTES {
        return Err(AppError::new("手机型号信息格式无效；未创建备份。"));
    }
    Ok(value.to_owned())
}

fn read_android_release(session: &super::AndroidDeviceSession) -> Result<String, AppError> {
    for property in [
        "ro.build.version.release",
        "ro.build.version.release_or_codename",
        "ro.system.build.version.release",
        "ro.product.build.version.release",
        "ro.system_ext.build.version.release",
    ] {
        let value = read_property(session, property)?;
        if !value.is_empty() {
            return Ok(value);
        }
    }
    Err(AppError::new("无法安全识别当前 Android 版本；未创建备份。"))
}

fn read_stay_on_while_plugged_in(
    session: &super::AndroidDeviceSession,
) -> Result<Option<u8>, AppError> {
    let output =
        session.run_shell_locked(&["settings", "get", "global", "stay_on_while_plugged_in"])?;
    if output.cancelled
        || output.timed_out
        || output.exit_code != Some(0)
        || output.stdout_truncated
    {
        return Err(AppError::new("读取插电常亮设置失败；未创建 Android 备份。"));
    }
    let value = output.stdout.trim();
    let value = value.parse::<u8>().ok().filter(|value| *value <= 7);
    Ok(value)
}
