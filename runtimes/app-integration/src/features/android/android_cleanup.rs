use app_core::android_backup::{
    android_device_identity_digest, AndroidBackupEntry, AndroidBackupManifest,
};
use app_core::android_cleanup::{
    AndroidBlockedPackageSummary, AndroidCleanupActionResult, AndroidCleanupChange,
    AndroidCleanupComponent, AndroidCleanupComponentKind, AndroidCleanupNetworkChange,
    AndroidCleanupPlan, AndroidCleanupSkipReason, AndroidCleanupSkippedItem,
    AndroidCleanupSkippedRecordKind, AndroidLegacySuspendedBackup, AndroidObservedState,
};
use app_core::android_quickapps::{AndroidQuickAppUsageItem, AndroidQuickAppUsageReport};
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use serde::Deserialize;
use std::collections::HashSet;

const PACKAGE_POLICY: &str =
    include_str!("../../../../../configs/android-cleanad/package-policy.json");
const MAX_POLICY_COMPONENTS: usize = 128;
const MAX_PACKAGE_OUTPUT_BYTES: usize = 4 * 1024 * 1024;
const MSA_PACKAGES: [&str; 2] = ["com.miui.systemAdSolution", "com.miui.msa.global"];
const MSA_NETWORK_UNSUPPORTED_WARNING: &str =
    "本系统不支持 MSA 联网限制接口；组件仍可挂起，但联网广告限制未执行。";

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct AndroidPackagePolicy {
    schema_version: u32,
    source_revision: String,
    blocked_packages: Vec<String>,
    components: Vec<AndroidPackagePolicyEntry>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct AndroidPackagePolicyEntry {
    package_name: String,
    display_name: String,
    brand_family: String,
    kind: String,
    suspension_tested: bool,
    #[serde(default)]
    keep_reason: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PackageUserSuspensionState {
    Suspended,
    NotSuspended,
    NotInstalled,
    Unknown,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AndroidCleanupScanner;

impl AndroidCleanupScanner {
    /// Returns package names from the bundled fixed policy, never from device output.
    pub fn quick_app_policy_package_names(&self) -> Result<Vec<String>, AppError> {
        Ok(load_policy()?
            .components
            .into_iter()
            .filter(|entry| entry.kind == "quick_app")
            .map(|entry| entry.package_name)
            .collect())
    }

    /// Reads only the fixed quick-app allowlist's ACTIVITY_RESUMED event counts.
    /// Raw dumpsys output is parsed in memory and is never returned or persisted.
    pub fn inspect_quick_app_usage(
        &self,
        session: &super::AndroidDeviceSession,
        cancellation: &CancellationToken,
    ) -> Result<AndroidQuickAppUsageReport, AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new(
                "Android 快应用使用统计查询已取消；结果未知。",
            ));
        }
        let package_names = self.quick_app_policy_package_names()?;
        if package_names.is_empty() || package_names.len() > MAX_POLICY_COMPONENTS {
            return Err(AppError::new("固定快应用清单数量无效；使用统计结果未知。"));
        }
        session.with_exclusive(|session| {
            if cancellation.is_cancelled() {
                return Err(AppError::new(
                    "Android 快应用使用统计查询已取消；结果未知。",
                ));
            }
            let output = session.run_shell_locked(&["dumpsys", "usagestats"])?;
            if cancellation.is_cancelled() || output.cancelled {
                return Err(AppError::new(
                    "Android 快应用使用统计查询已取消；结果未知。",
                ));
            }
            if output.timed_out {
                return Err(AppError::new("Android 快应用使用统计查询超时；结果未知。"));
            }
            if output.exit_code != Some(0) {
                return Err(AppError::new(
                    "Android 快应用使用统计命令未成功；结果未知。",
                ));
            }
            if output.stdout_truncated
                || output.stderr_truncated
                || output.stdout.len() > MAX_PACKAGE_OUTPUT_BYTES
            {
                return Err(AppError::new(
                    "Android 快应用使用统计输出被截断或超过本机上限；结果未知。",
                ));
            }
            let report = parse_quick_app_usage(&output.stdout, &package_names)?;
            if cancellation.is_cancelled() {
                return Err(AppError::new(
                    "Android 快应用使用统计查询已取消；结果未知。",
                ));
            }
            Ok(report)
        })
    }

    pub fn scan_components(
        &self,
        session: &super::AndroidDeviceSession,
        cancellation: &CancellationToken,
    ) -> Result<Vec<AndroidCleanupComponent>, AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 清理状态检查已取消。"));
        }
        let policy = load_policy()?;
        session.with_exclusive(|session| scan_components_locked(session, &policy, cancellation))
    }

    /// Reads the fixed-policy component states and writes their backup while retaining the same
    /// device-session lock, so another app operation cannot change those states between capture
    /// and local backup creation.
    pub fn create_component_backup(
        &self,
        session: &super::AndroidDeviceSession,
        backup_provider: &super::AndroidBackupProvider,
        cancellation: &CancellationToken,
    ) -> Result<AndroidBackupManifest, AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 组件备份已取消；未创建备份。"));
        }
        let policy = load_policy()?;
        session.with_exclusive(|session| {
            let components = scan_components_locked(session, &policy, cancellation)?;
            if cancellation.is_cancelled() {
                return Err(AppError::new("Android 组件备份已取消；未创建备份。"));
            }
            let entries = components
                .into_iter()
                .filter(|component| {
                    component.suspension_supported
                        && matches!(
                            component.state,
                            AndroidObservedState::Enabled | AndroidObservedState::Suspended
                        )
                })
                .map(|component| AndroidBackupEntry::PackageSuspension {
                    package_name: component.package_name,
                    suspended: component.state == AndroidObservedState::Suspended,
                })
                .collect::<Vec<_>>();
            if entries.is_empty() {
                return Err(AppError::new(
                    "没有可备份的固定策略组件状态；未创建空备份。",
                ));
            }
            backup_provider.create_locked_with_cancellation(session, entries, cancellation)
        })
    }

    /// Reads suspension state only for the fixed packages blocked by the bundled policy.
    /// Device package names and raw command output are never returned to the caller.
    pub fn scan_blocked_package_summary(
        &self,
        session: &super::AndroidDeviceSession,
        cancellation: &CancellationToken,
    ) -> Result<AndroidBlockedPackageSummary, AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 保护包状态检查已取消。"));
        }
        let policy = load_policy()?;
        session.with_exclusive(|session| {
            scan_blocked_package_summary_locked(session, &policy, cancellation)
        })
    }

    pub fn plan_suspend(
        &self,
        session: &super::AndroidDeviceSession,
        package_names: &[String],
        cancellation: &CancellationToken,
    ) -> Result<AndroidCleanupPlan, AppError> {
        if package_names.is_empty() || package_names.len() > MAX_POLICY_COMPONENTS {
            return Err(AppError::new("请选择有效数量的 Android 组件。"));
        }
        let policy = load_policy()?;
        session.with_exclusive(|session| {
            let components = scan_components_locked(session, &policy, cancellation)?;
            let digest = android_device_identity_digest(session.serial()).map_err(AppError::new)?;
            let mut selected = HashSet::new();
            let mut changes = Vec::new();
            let mut skipped = Vec::new();
            let mut warnings = Vec::new();
            let mut msa_network_supported = None;
            for package_name in package_names {
                if !selected.insert(package_name.to_ascii_lowercase()) {
                    return Err(AppError::new("Android 组件选择中包含重复包名。"));
                }
                let Some(component) = components
                    .iter()
                    .find(|component| component.package_name.eq_ignore_ascii_case(package_name))
                else {
                    return Err(AppError::new(
                        "所选组件未安装或不在固定策略清单中；未生成变更计划。",
                    ));
                };
                if !component.suspension_supported {
                    return Err(AppError::new(
                        component
                            .protected_reason
                            .as_deref()
                            .unwrap_or("该 Android 组件尚未实测挂起行为。"),
                    ));
                }
                let expected_state = component.state;
                match expected_state {
                    AndroidObservedState::Suspended => {
                        skipped.push(AndroidCleanupSkippedItem {
                            package_name: Some(component.package_name.clone()),
                            display_name: Some(component.display_name.clone()),
                            record_kind: None,
                            reason: AndroidCleanupSkipReason::AlreadySuspended,
                        });
                    }
                    AndroidObservedState::Enabled => {
                        let network_access = if is_msa_package(&component.package_name) {
                            let supported = match msa_network_supported {
                                Some(supported) => supported,
                                None => {
                                    let supported = supports_msa_network_restriction(session)?;
                                    msa_network_supported = Some(supported);
                                    supported
                                }
                            };
                            if supported {
                                Some(AndroidCleanupNetworkChange {
                                    expected_enabled: read_msa_network_enabled(
                                        session,
                                        &component.package_name,
                                    )?,
                                    desired_enabled: false,
                                })
                            } else {
                                if !warnings
                                    .iter()
                                    .any(|warning| warning == MSA_NETWORK_UNSUPPORTED_WARNING)
                                {
                                    warnings.push(MSA_NETWORK_UNSUPPORTED_WARNING.to_owned());
                                }
                                None
                            }
                        } else {
                            None
                        };
                        changes.push(AndroidCleanupChange {
                            package_name: component.package_name.clone(),
                            display_name: component.display_name.clone(),
                            expected_state,
                            desired_suspended: true,
                            network_access,
                        });
                    }
                    AndroidObservedState::Disabled => {
                        skipped.push(AndroidCleanupSkippedItem {
                            package_name: Some(component.package_name.clone()),
                            display_name: Some(component.display_name.clone()),
                            record_kind: None,
                            reason: AndroidCleanupSkipReason::Disabled,
                        });
                    }
                    AndroidObservedState::Unknown => {
                        return Err(AppError::new(
                            "所选组件当前状态未知；为避免误改，未生成计划。",
                        ));
                    }
                }
            }
            Ok(AndroidCleanupPlan {
                device_identity_digest: digest,
                source_backup_id: None,
                unbound_legacy_source: false,
                changes,
                skipped,
                warnings,
            })
        })
    }

    pub fn plan_restore(
        &self,
        session: &super::AndroidDeviceSession,
        backup_id: &str,
        backup_provider: &super::AndroidBackupProvider,
        cancellation: &CancellationToken,
    ) -> Result<AndroidCleanupPlan, AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 备份恢复预览已取消。"));
        }
        let manifest = backup_provider.inspect(backup_id)?;
        let policy = load_policy()?;
        session.with_exclusive(|session| {
            let digest = android_device_identity_digest(session.serial()).map_err(AppError::new)?;
            if digest != manifest.device_identity_digest {
                return Err(AppError::new("该备份属于另一台手机；未生成恢复计划。"));
            }
            let components = scan_components_locked(session, &policy, cancellation)?;
            let network_access_by_package = manifest
                .entries
                .iter()
                .filter_map(|entry| match entry {
                    AndroidBackupEntry::PackageNetworkAccess {
                        package_name,
                        enabled,
                    } => Some((package_name.to_ascii_lowercase(), *enabled)),
                    _ => None,
                })
                .collect::<std::collections::HashMap<_, _>>();
            let mut changes = Vec::new();
            let mut skipped = Vec::new();
            let mut msa_network_supported = None;
            for entry in &manifest.entries {
                let AndroidBackupEntry::PackageSuspension {
                    package_name,
                    suspended,
                } = entry
                else {
                    let record_kind = match entry {
                        AndroidBackupEntry::UiToggle { .. } => {
                            Some(AndroidCleanupSkippedRecordKind::UiToggle)
                        }
                        AndroidBackupEntry::NotificationChannel { .. } => {
                            Some(AndroidCleanupSkippedRecordKind::NotificationChannel)
                        }
                        AndroidBackupEntry::QuickAppService { .. } => {
                            Some(AndroidCleanupSkippedRecordKind::QuickAppService)
                        }
                        AndroidBackupEntry::GlobalSetting { .. } => {
                            Some(AndroidCleanupSkippedRecordKind::GlobalSetting)
                        }
                        AndroidBackupEntry::PackageNetworkAccess { .. } => None,
                        AndroidBackupEntry::PackageSuspension { .. } => None,
                    };
                    let Some(record_kind) = record_kind else {
                        continue;
                    };
                    skipped.push(AndroidCleanupSkippedItem {
                        package_name: None,
                        display_name: None,
                        record_kind: Some(record_kind),
                        reason: AndroidCleanupSkipReason::UnsupportedBackupRecord,
                    });
                    continue;
                };
                let Some(policy_entry) = policy
                    .components
                    .iter()
                    .find(|entry| entry.package_name.eq_ignore_ascii_case(package_name))
                else {
                    skipped.push(AndroidCleanupSkippedItem {
                        package_name: Some(package_name.clone()),
                        display_name: None,
                        record_kind: None,
                        reason: AndroidCleanupSkipReason::NotInCurrentPolicy,
                    });
                    continue;
                };
                let Some(component) = components
                    .iter()
                    .find(|component| component.package_name.eq_ignore_ascii_case(package_name))
                else {
                    skipped.push(AndroidCleanupSkippedItem {
                        package_name: Some(package_name.clone()),
                        display_name: Some(policy_entry.display_name.clone()),
                        record_kind: None,
                        reason: AndroidCleanupSkipReason::NotInstalled,
                    });
                    continue;
                };
                match component.state {
                    AndroidObservedState::Unknown => {
                        return Err(AppError::new(
                            "备份组件的当前挂起状态无法确认；为避免漏报或误恢复，未生成计划。",
                        ));
                    }
                    AndroidObservedState::Disabled => {
                        skipped.push(AndroidCleanupSkippedItem {
                            package_name: Some(package_name.clone()),
                            display_name: Some(component.display_name.clone()),
                            record_kind: None,
                            reason: AndroidCleanupSkipReason::Disabled,
                        });
                        continue;
                    }
                    AndroidObservedState::Enabled | AndroidObservedState::Suspended => {}
                }
                let skip_reason = if !policy_entry.suspension_tested {
                    Some(AndroidCleanupSkipReason::NotTested)
                } else if policy_entry.keep_reason.is_some() {
                    Some(AndroidCleanupSkipReason::ProtectedByPolicy)
                } else if policy
                    .blocked_packages
                    .iter()
                    .any(|blocked| blocked.eq_ignore_ascii_case(package_name))
                {
                    Some(AndroidCleanupSkipReason::BlockedByPolicy)
                } else {
                    None
                };
                if let Some(reason) = skip_reason {
                    skipped.push(AndroidCleanupSkippedItem {
                        package_name: Some(package_name.clone()),
                        display_name: Some(component.display_name.clone()),
                        record_kind: None,
                        reason,
                    });
                    continue;
                }
                let network_access = if let Some(desired_enabled) =
                    network_access_by_package.get(&package_name.to_ascii_lowercase())
                {
                    let supported = match msa_network_supported {
                        Some(supported) => supported,
                        None => {
                            let supported = supports_msa_network_restriction(session)?;
                            msa_network_supported = Some(supported);
                            supported
                        }
                    };
                    if !supported {
                        return Err(AppError::new(
                            "备份包含 MSA 联网策略，但当前系统无法安全读取和恢复该策略。",
                        ));
                    }
                    Some(AndroidCleanupNetworkChange {
                        expected_enabled: read_msa_network_enabled(session, package_name)?,
                        desired_enabled: *desired_enabled,
                    })
                } else {
                    None
                };
                let suspension_matches =
                    (component.state == AndroidObservedState::Suspended) == *suspended;
                let network_matches = network_access
                    .as_ref()
                    .is_none_or(|network| network.expected_enabled == network.desired_enabled);
                if suspension_matches && network_matches {
                    skipped.push(AndroidCleanupSkippedItem {
                        package_name: Some(package_name.clone()),
                        display_name: Some(component.display_name.clone()),
                        record_kind: None,
                        reason: AndroidCleanupSkipReason::AlreadyAtBackupState,
                    });
                    continue;
                }
                changes.push(AndroidCleanupChange {
                    package_name: component.package_name.clone(),
                    display_name: component.display_name.clone(),
                    expected_state: component.state,
                    desired_suspended: *suspended,
                    network_access,
                });
            }
            Ok(AndroidCleanupPlan {
                device_identity_digest: digest,
                source_backup_id: Some(manifest.backup_id),
                unbound_legacy_source: false,
                changes,
                skipped,
                warnings: Vec::new(),
            })
        })
    }

    /// Previews recovery from an explicitly selected legacy package list. The legacy file has
    /// no device identity or MSA network values, so MSA packages remain skipped and the plan
    /// requires an explicit user assertion that the file belongs to the connected device.
    pub fn plan_restore_legacy(
        &self,
        session: &super::AndroidDeviceSession,
        source: &AndroidLegacySuspendedBackup,
        cancellation: &CancellationToken,
    ) -> Result<AndroidCleanupPlan, AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new("旧版 Android 组件恢复预览已取消。"));
        }
        let policy = load_policy()?;
        session.with_exclusive(|session| {
            let digest = android_device_identity_digest(session.serial()).map_err(AppError::new)?;
            let components = scan_components_locked(session, &policy, cancellation)?;
            let mut changes = Vec::new();
            let mut skipped = Vec::new();
            let mut warnings = vec![
                "旧版 suspended.txt 不含设备绑定；执行前请确认该文件属于当前连接的手机。"
                    .to_owned(),
            ];

            for package_name in source.package_names() {
                if cancellation.is_cancelled() {
                    return Err(AppError::new("旧版 Android 组件恢复预览已取消。"));
                }
                if is_msa_package(package_name) {
                    skipped.push(AndroidCleanupSkippedItem {
                        package_name: None,
                        display_name: None,
                        record_kind: None,
                        reason: AndroidCleanupSkipReason::LegacyMsaNetworkStateUnknown,
                    });
                    continue;
                }
                let Some(policy_entry) = policy
                    .components
                    .iter()
                    .find(|entry| entry.package_name.eq_ignore_ascii_case(package_name))
                else {
                    skipped.push(AndroidCleanupSkippedItem {
                        package_name: None,
                        display_name: None,
                        record_kind: None,
                        reason: AndroidCleanupSkipReason::NotInCurrentPolicy,
                    });
                    continue;
                };
                let Some(component) = components
                    .iter()
                    .find(|component| component.package_name.eq_ignore_ascii_case(package_name))
                else {
                    skipped.push(AndroidCleanupSkippedItem {
                        package_name: Some(policy_entry.package_name.clone()),
                        display_name: Some(policy_entry.display_name.clone()),
                        record_kind: None,
                        reason: AndroidCleanupSkipReason::NotInstalled,
                    });
                    continue;
                };

                if !policy_entry.suspension_tested {
                    skipped.push(AndroidCleanupSkippedItem {
                        package_name: Some(component.package_name.clone()),
                        display_name: Some(component.display_name.clone()),
                        record_kind: None,
                        reason: AndroidCleanupSkipReason::NotTested,
                    });
                    continue;
                }
                if policy_entry.keep_reason.is_some() {
                    skipped.push(AndroidCleanupSkippedItem {
                        package_name: Some(component.package_name.clone()),
                        display_name: Some(component.display_name.clone()),
                        record_kind: None,
                        reason: AndroidCleanupSkipReason::ProtectedByPolicy,
                    });
                    continue;
                }
                if policy
                    .blocked_packages
                    .iter()
                    .any(|blocked| blocked.eq_ignore_ascii_case(package_name))
                {
                    skipped.push(AndroidCleanupSkippedItem {
                        package_name: Some(component.package_name.clone()),
                        display_name: Some(component.display_name.clone()),
                        record_kind: None,
                        reason: AndroidCleanupSkipReason::BlockedByPolicy,
                    });
                    continue;
                }

                match component.state {
                    AndroidObservedState::Unknown => {
                        return Err(AppError::new(
                            "旧版备份目标的当前挂起状态无法确认；为避免误恢复，未生成计划。",
                        ));
                    }
                    AndroidObservedState::Disabled => {
                        skipped.push(AndroidCleanupSkippedItem {
                            package_name: Some(component.package_name.clone()),
                            display_name: Some(component.display_name.clone()),
                            record_kind: None,
                            reason: AndroidCleanupSkipReason::Disabled,
                        });
                    }
                    AndroidObservedState::Enabled => {
                        skipped.push(AndroidCleanupSkippedItem {
                            package_name: Some(component.package_name.clone()),
                            display_name: Some(component.display_name.clone()),
                            record_kind: None,
                            reason: AndroidCleanupSkipReason::AlreadyAtBackupState,
                        });
                    }
                    AndroidObservedState::Suspended => {
                        changes.push(AndroidCleanupChange {
                            package_name: component.package_name.clone(),
                            display_name: component.display_name.clone(),
                            expected_state: component.state,
                            desired_suspended: false,
                            network_access: None,
                        });
                    }
                }
            }
            if skipped
                .iter()
                .any(|item| item.reason == AndroidCleanupSkipReason::LegacyMsaNetworkStateUnknown)
            {
                warnings.push(
                    "旧备份未记录 MSA 联网原值；MSA 包已跳过，联网设置不会被修改。".to_owned(),
                );
            }
            Ok(AndroidCleanupPlan {
                device_identity_digest: digest,
                source_backup_id: None,
                unbound_legacy_source: true,
                changes,
                skipped,
                warnings,
            })
        })
    }

    pub fn apply_plan(
        &self,
        session: &super::AndroidDeviceSession,
        plan: AndroidCleanupPlan,
        confirmed: bool,
        backup_provider: &super::AndroidBackupProvider,
        cancellation: &CancellationToken,
        mut report_progress: impl FnMut(u64, u64),
    ) -> Result<AndroidCleanupActionResult, AppError> {
        validate_legacy_restore_plan(&plan)?;
        if !confirmed {
            return Err(AppError::new("Android 组件变更需要逐项预览并明确确认。"));
        }
        if plan.changes.is_empty() {
            return Err(AppError::new("计划中没有需要执行的 Android 组件变更。"));
        }
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 组件变更已取消；尚未写入手机。"));
        }
        let policy = load_policy()?;
        session.with_exclusive(|session| {
            let identity =
                android_device_identity_digest(session.serial()).map_err(AppError::new)?;
            if identity != plan.device_identity_digest {
                return Err(AppError::new(
                    "当前连接的手机与预览计划不一致；未执行变更。",
                ));
            }
            let components = scan_components_locked(session, &policy, cancellation)?;
            let mut before_entries = Vec::with_capacity(plan.changes.len() * 2);
            for change in &plan.changes {
                if cancellation.is_cancelled() {
                    return Err(AppError::new("Android 组件变更已取消；尚未写入手机。"));
                }
                let policy_entry = policy
                    .components
                    .iter()
                    .find(|entry| {
                        entry
                            .package_name
                            .eq_ignore_ascii_case(&change.package_name)
                    })
                    .ok_or_else(|| AppError::new("变更计划包含不在固定清单中的 Android 包。"))?;
                if !policy_entry.suspension_tested
                    || policy_entry.keep_reason.is_some()
                    || policy
                        .blocked_packages
                        .iter()
                        .any(|blocked| blocked.eq_ignore_ascii_case(&change.package_name))
                {
                    return Err(AppError::new("变更计划命中了未实测或受保护的 Android 包。"));
                }
                let current = components
                    .iter()
                    .find(|component| {
                        component
                            .package_name
                            .eq_ignore_ascii_case(&change.package_name)
                    })
                    .ok_or_else(|| AppError::new("计划中的 Android 包已不再安装；未执行变更。"))?;
                if current.state != change.expected_state {
                    return Err(AppError::new(
                        "Android 组件状态已变化；请重新扫描并生成计划。",
                    ));
                }
                if matches!(
                    current.state,
                    AndroidObservedState::Unknown | AndroidObservedState::Disabled
                ) {
                    return Err(AppError::new(
                        "Android 组件当前停用或状态未知；拒绝执行状态变更。",
                    ));
                }
                let was_suspended = current.state == AndroidObservedState::Suspended;
                if let Some(network_access) = &change.network_access {
                    if !is_msa_package(&change.package_name)
                        || !supports_msa_network_restriction(session)?
                    {
                        return Err(AppError::new("MSA 联网接口在预览后不可用；未执行变更。"));
                    }
                    let current_enabled = read_msa_network_enabled(session, &change.package_name)?;
                    if current_enabled != network_access.expected_enabled {
                        return Err(AppError::new(
                            "MSA 联网状态已在预览后变化；请重新生成计划。",
                        ));
                    }
                    before_entries.push(AndroidBackupEntry::PackageNetworkAccess {
                        package_name: change.package_name.clone(),
                        enabled: current_enabled,
                    });
                }
                before_entries.push(AndroidBackupEntry::PackageSuspension {
                    package_name: change.package_name.clone(),
                    suspended: was_suspended,
                });
            }
            let backup = backup_provider.create_locked(session, before_entries)?;
            let total = plan.changes.len() as u64;
            let mut completed = Vec::new();
            let mut failed = Vec::new();
            let mut cancelled = false;
            let mut warnings = plan.warnings.clone();
            for (index, change) in plan.changes.iter().enumerate() {
                if cancellation.is_cancelled() {
                    cancelled = true;
                    break;
                }
                let mut failure = None;
                if change.desired_suspended {
                    let suspension_ready = if change.expected_state == AndroidObservedState::Enabled
                    {
                        run_package_suspension_command(session, &change.package_name, true)
                            && matches!(
                                read_suspended_state(session, &change.package_name),
                                Ok(Some(true))
                            )
                    } else {
                        true
                    };
                    if !suspension_ready {
                        failure = Some("手机未确认目标挂起状态；备份已保留。".to_owned());
                    }
                    if suspension_ready && is_msa_package(&change.package_name) {
                        if !run_force_stop(session, &change.package_name) {
                            failure = Some(
                                "MSA 组件已挂起，但无法确认进程已结束；备份已保留。".to_owned(),
                            );
                        }
                    }
                    if suspension_ready
                        && is_msa_package(&change.package_name)
                        && change.network_access.is_none()
                        && !warnings
                            .iter()
                            .any(|warning| warning == MSA_NETWORK_UNSUPPORTED_WARNING)
                    {
                        warnings.push(MSA_NETWORK_UNSUPPORTED_WARNING.to_owned());
                    }
                    if suspension_ready {
                        if let Some(network_access) = &change.network_access {
                            if set_msa_network_access(
                                session,
                                &change.package_name,
                                network_access.desired_enabled,
                            )
                            .is_err()
                            {
                                // Restore the exact package-level value if the restriction did not
                                // verify. The system-wide chain3 switch remains enabled as in the
                                // upstream implementation.
                                let _ = set_msa_network_access(
                                    session,
                                    &change.package_name,
                                    network_access.expected_enabled,
                                );
                                let network_failure =
                                "MSA 联网限制未通过写后复核；包挂起状态可能已改变，备份已保留。";
                                failure = Some(match failure {
                                    Some(existing) => format!("{existing} {network_failure}"),
                                    None => network_failure.to_owned(),
                                });
                            }
                        }
                    }
                } else {
                    if let Some(network_access) = &change.network_access {
                        if set_msa_network_access(
                            session,
                            &change.package_name,
                            network_access.desired_enabled,
                        )
                        .is_err()
                        {
                            failure = Some(
                                "无法恢复 MSA 原联网策略；组件保持当前挂起状态，备份已保留。"
                                    .to_owned(),
                            );
                        }
                    }
                    if failure.is_none()
                        && change.expected_state == AndroidObservedState::Suspended
                        && !run_package_suspension_command(session, &change.package_name, false)
                    {
                        failure = Some("手机未确认目标恢复状态；备份已保留。".to_owned());
                    }
                }
                if cancellation.is_cancelled() {
                    cancelled = true;
                    failed.push((
                        change.package_name.clone(),
                        "写入期间收到取消；设备状态可能部分改变，保留备份并需重新检查。".to_owned(),
                    ));
                    report_progress((index + 1) as u64, total);
                    break;
                }
                let observed = read_suspended_state(session, &change.package_name)
                    .ok()
                    .flatten();
                if cancellation.is_cancelled() {
                    cancelled = true;
                    failed.push((
                        change.package_name.clone(),
                        "写入后复核期间收到取消；设备状态可能未知，保留备份并需重新检查。"
                            .to_owned(),
                    ));
                    report_progress((index + 1) as u64, total);
                    break;
                }
                if failure.is_none() && observed != Some(change.desired_suspended) {
                    failure = Some("手机未确认目标挂起状态；备份已保留。".to_owned());
                }
                if let Some(failure) = failure {
                    failed.push((change.package_name.clone(), failure));
                } else {
                    completed.push(change.package_name.clone());
                }
                report_progress((index + 1) as u64, total);
            }
            Ok(AndroidCleanupActionResult {
                backup_id: backup.backup_id,
                completed,
                failed,
                warnings,
                cancelled,
            })
        })
    }
}

fn is_msa_package(package_name: &str) -> bool {
    MSA_PACKAGES
        .iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(package_name))
}

fn supports_msa_network_restriction(
    session: &super::AndroidDeviceSession,
) -> Result<bool, AppError> {
    let output = session.run_shell_locked(&["cmd", "connectivity", "help"])?;
    if output.cancelled {
        return Err(AppError::new("读取 MSA 联网接口时已取消。"));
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
    if !is_msa_package(package_name) {
        return Err(AppError::new("联网策略目标不在 MSA 固定清单中。"));
    }
    let output = session.run_shell_locked(&[
        "cmd",
        "connectivity",
        "get-package-networking-enabled",
        package_name,
    ])?;
    if !command_output_succeeded(&output) {
        return Err(AppError::new(
            "无法确认 MSA 当前联网策略；为避免覆盖原值，未生成变更计划。",
        ));
    }
    let value = output.stdout.trim().to_ascii_lowercase();
    let package = package_name.to_ascii_lowercase();
    match value.as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ if value == format!("{package}:allow") => Ok(true),
        _ if value == format!("{package}:deny") => Ok(false),
        _ => Err(AppError::new(
            "MSA 联网策略返回未知状态；为避免覆盖原值，未生成变更计划。",
        )),
    }
}

fn set_msa_network_access(
    session: &super::AndroidDeviceSession,
    package_name: &str,
    enabled: bool,
) -> Result<(), AppError> {
    if !is_msa_package(package_name) {
        return Err(AppError::new("联网策略目标不在 MSA 固定清单中。"));
    }
    let value = if enabled { "true" } else { "false" };
    let output = session.run_shell_locked(&[
        "cmd",
        "connectivity",
        "set-package-networking-enabled",
        value,
        package_name,
    ])?;
    if !connectivity_command_succeeded(&output) {
        return Err(AppError::new("系统拒绝更改 MSA 联网策略。"));
    }
    if !enabled {
        let output =
            session.run_shell_locked(&["cmd", "connectivity", "set-chain3-enabled", "true"])?;
        if !connectivity_command_succeeded(&output) {
            return Err(AppError::new("系统未确认启用 MSA 联网限制链。"));
        }
    }
    if read_msa_network_enabled(session, package_name)? != enabled {
        return Err(AppError::new("MSA 联网策略写后复读与目标不一致。"));
    }
    if !enabled {
        let output = session.run_shell_locked(&["cmd", "connectivity", "get-chain3-enabled"])?;
        if !command_output_succeeded(&output)
            || !matches!(
                output.stdout.trim().to_ascii_lowercase().as_str(),
                "chain:enabled" | "true"
            )
        {
            return Err(AppError::new("MSA 联网限制链写后复读未确认启用。"));
        }
    }
    Ok(())
}

fn run_package_suspension_command(
    session: &super::AndroidDeviceSession,
    package_name: &str,
    suspended: bool,
) -> bool {
    let action = if suspended { "suspend" } else { "unsuspend" };
    session
        .run_shell_locked(&["pm", action, "--user", "0", package_name])
        .is_ok_and(|output| command_output_succeeded(&output))
}

fn run_force_stop(session: &super::AndroidDeviceSession, package_name: &str) -> bool {
    session
        .run_shell_locked(&["am", "force-stop", package_name])
        .is_ok_and(|output| command_output_succeeded(&output))
}

fn command_output_succeeded(output: &super::AndroidAdbCommandOutput) -> bool {
    !output.cancelled
        && !output.timed_out
        && !output.stdout_truncated
        && !output.stderr_truncated
        && output.exit_code == Some(0)
}

fn connectivity_command_succeeded(output: &super::AndroidAdbCommandOutput) -> bool {
    if !command_output_succeeded(output) {
        return false;
    }
    let combined = format!("{}\n{}", output.stdout, output.stderr).to_ascii_lowercase();
    ![
        "unknown command",
        "exception",
        "permission denial",
        "error",
        "not supported",
        "denied",
    ]
    .iter()
    .any(|marker| combined.contains(marker))
}

fn scan_components_locked(
    session: &super::AndroidDeviceSession,
    policy: &AndroidPackagePolicy,
    cancellation: &CancellationToken,
) -> Result<Vec<AndroidCleanupComponent>, AppError> {
    let installed = list_packages(session, &["--user", "0"])?;
    let disabled = list_packages_optional(session, &["--user", "0", "-d"])?;
    let blocked = policy
        .blocked_packages
        .iter()
        .map(|value| value.to_ascii_lowercase())
        .collect::<HashSet<_>>();
    let mut components = Vec::new();
    for entry in &policy.components {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 清理状态检查已取消。"));
        }
        if !installed.contains(&entry.package_name) {
            continue;
        }
        let kind = parse_component_kind(&entry.kind)?;
        let suspended = read_suspended_state(session, &entry.package_name)?;
        let state = if suspended == Some(true) {
            AndroidObservedState::Suspended
        } else if disabled.contains(&entry.package_name) {
            AndroidObservedState::Disabled
        } else if suspended == Some(false) {
            AndroidObservedState::Enabled
        } else {
            AndroidObservedState::Unknown
        };
        let running = read_running_state(session, &entry.package_name, kind);
        components.push(AndroidCleanupComponent {
            package_name: entry.package_name.clone(),
            display_name: entry.display_name.clone(),
            brand_family: entry.brand_family.clone(),
            kind,
            state,
            running,
            suspension_supported: entry.suspension_tested
                && !blocked.contains(&entry.package_name.to_ascii_lowercase())
                && entry.keep_reason.is_none(),
            protected_reason: entry.keep_reason.clone().or_else(|| {
                blocked
                    .contains(&entry.package_name.to_ascii_lowercase())
                    .then(|| "此组件在上游安全名单中禁止挂起。".to_owned())
            }),
        });
    }
    components.sort_by(|left, right| {
        left.kind
            .label()
            .cmp(right.kind.label())
            .then_with(|| left.brand_family.cmp(&right.brand_family))
            .then_with(|| left.display_name.cmp(&right.display_name))
    });
    Ok(components)
}

fn validate_legacy_restore_plan(plan: &AndroidCleanupPlan) -> Result<(), AppError> {
    if plan.unbound_legacy_source
        && (plan.source_backup_id.is_some()
            || plan.changes.iter().any(|change| {
                change.desired_suspended
                    || change.network_access.is_some()
                    || is_msa_package(&change.package_name)
            }))
    {
        return Err(AppError::new(
            "旧版未绑定备份计划包含禁止的目标或联网变更；未执行设备操作。",
        ));
    }
    Ok(())
}

fn scan_blocked_package_summary_locked(
    session: &super::AndroidDeviceSession,
    policy: &AndroidPackagePolicy,
    cancellation: &CancellationToken,
) -> Result<AndroidBlockedPackageSummary, AppError> {
    let package_count = policy.blocked_packages.len();
    let mut summary = AndroidBlockedPackageSummary {
        package_count,
        ..AndroidBlockedPackageSummary::default()
    };
    for package_name in &policy.blocked_packages {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 保护包状态检查已取消。"));
        }
        match read_package_user_suspension_state(session, package_name) {
            Ok(PackageUserSuspensionState::Suspended) => summary.suspended_count += 1,
            Ok(PackageUserSuspensionState::NotSuspended) => summary.not_suspended_count += 1,
            Ok(PackageUserSuspensionState::NotInstalled) => {
                summary.not_installed_for_user_0_count += 1
            }
            Ok(PackageUserSuspensionState::Unknown) => summary.unknown_count += 1,
            Err(error) if cancellation.is_cancelled() => return Err(error),
            Err(_) => summary.unknown_count += 1,
        }
    }
    Ok(summary)
}

fn parse_quick_app_usage(
    output: &str,
    package_names: &[String],
) -> Result<AndroidQuickAppUsageReport, AppError> {
    if output.is_empty()
        || !output.ends_with('\n')
        || output.contains('\u{FFFD}')
        || output.chars().any(|character| {
            character == '\0'
                || (character.is_control() && !matches!(character, '\r' | '\n' | '\t'))
        })
    {
        return Err(AppError::new(
            "Android 快应用使用统计输出为空、编码无效或格式不完整；结果未知。",
        ));
    }

    let items = package_names
        .iter()
        .map(|package_name| {
            let needle = format!("type=ACTIVITY_RESUMED package={package_name}");
            let mut count = 0usize;
            let mut cursor = 0usize;
            while let Some(relative_start) = output[cursor..].find(&needle) {
                let start = cursor + relative_start;
                let after = start + needle.len();
                let has_python_word_boundary =
                    output[after..].chars().next().map_or(true, |character| {
                        !(character.is_alphanumeric() || character == '_')
                    });
                if has_python_word_boundary {
                    count += 1;
                }
                cursor = after;
            }
            let activity_resumed_count =
                if count == 0 {
                    None
                } else {
                    Some(u32::try_from(count).map_err(|_| {
                        AppError::new("Android 快应用使用统计超出计数范围；结果未知。")
                    })?)
                };
            Ok(AndroidQuickAppUsageItem {
                package_name: package_name.clone(),
                activity_resumed_count,
            })
        })
        .collect::<Result<Vec<_>, AppError>>()?;

    Ok(AndroidQuickAppUsageReport { items })
}

fn load_policy() -> Result<AndroidPackagePolicy, AppError> {
    let policy: AndroidPackagePolicy = serde_json::from_str(PACKAGE_POLICY)
        .map_err(|error| AppError::new(format!("Android 清理组件策略无效：{error}")))?;
    if policy.schema_version != 1
        || policy.source_revision != "ed1cef11e955262caef20a4a90a7c7fe933f816c"
        || policy.components.is_empty()
        || policy.components.len() > MAX_POLICY_COMPONENTS
        || policy.blocked_packages.is_empty()
        || policy.blocked_packages.len() > MAX_POLICY_COMPONENTS
    {
        return Err(AppError::new("Android 清理组件策略版本或条目数无效。"));
    }
    let mut package_names = HashSet::new();
    for entry in &policy.components {
        if !is_package_name(&entry.package_name)
            || entry.display_name.trim().is_empty()
            || entry.display_name.len() > 128
            || entry.brand_family.trim().is_empty()
            || entry.brand_family.len() > 32
            || !matches!(entry.kind.as_str(), "system_ads" | "quick_app")
            || entry.keep_reason.as_ref().is_some_and(|reason| {
                reason.trim().is_empty()
                    || reason.len() > 256
                    || reason.chars().any(char::is_control)
            })
            || !package_names.insert(entry.package_name.to_ascii_lowercase())
        {
            return Err(AppError::new("Android 清理组件策略包含无效或重复条目。"));
        }
    }
    let mut blocked = HashSet::new();
    for package_name in &policy.blocked_packages {
        if !is_package_name(package_name) || !blocked.insert(package_name.to_ascii_lowercase()) {
            return Err(AppError::new("Android 禁止挂起名单包含无效或重复条目。"));
        }
    }
    Ok(policy)
}

fn list_packages(
    session: &super::AndroidDeviceSession,
    arguments: &[&str],
) -> Result<HashSet<String>, AppError> {
    let pm_arguments = [&["pm", "list", "packages"][..], arguments].concat();
    if let Ok(packages) = run_package_command(session, &pm_arguments) {
        if !packages.is_empty() {
            return Ok(packages);
        }
    }
    let cmd_arguments = [&["cmd", "package", "list", "packages"][..], arguments].concat();
    if let Ok(packages) = run_package_command(session, &cmd_arguments) {
        if !packages.is_empty() {
            return Ok(packages);
        }
    }
    Err(AppError::new(
        "手机未返回可验证的已安装应用清单；没有推断为无可清理项目。",
    ))
}

fn list_packages_optional(
    session: &super::AndroidDeviceSession,
    arguments: &[&str],
) -> Result<HashSet<String>, AppError> {
    let pm_arguments = [&["pm", "list", "packages"][..], arguments].concat();
    if let Ok(packages) = run_package_command(session, &pm_arguments) {
        if !packages.is_empty() {
            return Ok(packages);
        }
    }
    let cmd_arguments = [&["cmd", "package", "list", "packages"][..], arguments].concat();
    run_package_command(session, &cmd_arguments)
}

fn run_package_command(
    session: &super::AndroidDeviceSession,
    arguments: &[&str],
) -> Result<HashSet<String>, AppError> {
    let output = session.run_shell_locked(arguments)?;
    if output.cancelled {
        return Err(AppError::new("Android 包状态检查已取消。"));
    }
    if output.timed_out || output.stdout_truncated || output.stdout.len() > MAX_PACKAGE_OUTPUT_BYTES
    {
        return Err(AppError::new("Android 包状态响应超时或超过大小限制。"));
    }
    if output.exit_code != Some(0) {
        return Err(AppError::new("手机未能读取包状态。"));
    }
    parse_package_list(&output.stdout)
}

fn parse_package_list(output: &str) -> Result<HashSet<String>, AppError> {
    let mut packages = HashSet::new();
    for line in output.lines() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.is_empty() {
            continue;
        }
        let Some(package) = line.strip_prefix("package:") else {
            return Err(AppError::new("Android 包清单包含无法识别的输出。"));
        };
        if !is_package_name(package) {
            return Err(AppError::new("Android 包清单包含无效条目。"));
        }
        packages.insert(package.to_owned());
    }
    Ok(packages)
}

fn read_suspended_state(
    session: &super::AndroidDeviceSession,
    package_name: &str,
) -> Result<Option<bool>, AppError> {
    Ok(
        match read_package_user_suspension_state(session, package_name)? {
            PackageUserSuspensionState::Suspended => Some(true),
            PackageUserSuspensionState::NotSuspended => Some(false),
            PackageUserSuspensionState::NotInstalled | PackageUserSuspensionState::Unknown => None,
        },
    )
}

fn read_package_user_suspension_state(
    session: &super::AndroidDeviceSession,
    package_name: &str,
) -> Result<PackageUserSuspensionState, AppError> {
    let output = session.run_shell_locked(&["dumpsys", "package", package_name])?;
    if output.cancelled {
        return Err(AppError::new("Android 包状态检查已取消。"));
    }
    if output.timed_out
        || output.stdout_truncated
        || output.stdout.len() > MAX_PACKAGE_OUTPUT_BYTES
        || output.exit_code != Some(0)
    {
        return Ok(PackageUserSuspensionState::Unknown);
    }
    Ok(parse_package_user_suspension_state(&output.stdout, 0))
}

fn parse_package_user_suspension_state(
    output: &str,
    target_user_id: u32,
) -> PackageUserSuspensionState {
    let mut target_state = None;
    let mut seen_target = false;
    let target_user = target_user_id.to_string();
    for line in output.lines() {
        let line = line.trim();
        let Some(user_state) = line.strip_prefix("User ") else {
            continue;
        };
        let Some((user_id, values)) = user_state.split_once(':') else {
            return PackageUserSuspensionState::Unknown;
        };
        if user_id != target_user {
            if user_id.trim().parse::<u32>().ok() == Some(target_user_id) {
                return PackageUserSuspensionState::Unknown;
            }
            continue;
        }
        if seen_target {
            return PackageUserSuspensionState::Unknown;
        }
        seen_target = true;

        let mut installed = None;
        let mut suspended = None;
        for value in values.split_whitespace() {
            match value {
                "installed=true" if installed.is_none() => installed = Some(true),
                "installed=false" if installed.is_none() => installed = Some(false),
                "suspended=true" if suspended.is_none() => suspended = Some(true),
                "suspended=false" if suspended.is_none() => suspended = Some(false),
                _ if value.starts_with("installed=") || value.starts_with("suspended=") => {
                    return PackageUserSuspensionState::Unknown;
                }
                _ => {}
            }
        }
        target_state = Some(match (installed, suspended) {
            (Some(false), _) => PackageUserSuspensionState::NotInstalled,
            (Some(true), Some(true)) => PackageUserSuspensionState::Suspended,
            (Some(true), Some(false)) => PackageUserSuspensionState::NotSuspended,
            _ => PackageUserSuspensionState::Unknown,
        });
    }
    target_state.unwrap_or(PackageUserSuspensionState::Unknown)
}

fn read_running_state(
    session: &super::AndroidDeviceSession,
    package_name: &str,
    kind: AndroidCleanupComponentKind,
) -> Option<bool> {
    let package_running = read_running_process_state(session, package_name);
    if package_running == Some(true) || kind != AndroidCleanupComponentKind::QuickApp {
        return package_running;
    }

    let provider_process = format!("{package_name}:provider");
    let provider_running = read_running_process_state(session, &provider_process);
    match (package_running, provider_running) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), Some(false)) => Some(false),
        _ => None,
    }
}

fn read_running_process_state(
    session: &super::AndroidDeviceSession,
    process_name: &str,
) -> Option<bool> {
    let output = session.run_shell_locked(&["pidof", process_name]).ok()?;
    if output.timed_out
        || output.stdout_truncated
        || output.stderr_truncated
        || output.cancelled
        || !output.stderr.trim().is_empty()
    {
        return None;
    }
    let stdout_empty = output.stdout.trim().is_empty();
    let valid_pid_list = !stdout_empty
        && output
            .stdout
            .split_whitespace()
            .all(|pid| pid.parse::<u32>().is_ok_and(|pid| pid > 0));
    match output.exit_code {
        Some(0) if valid_pid_list => Some(true),
        Some(1) if stdout_empty => Some(false),
        _ => None,
    }
}

fn parse_component_kind(value: &str) -> Result<AndroidCleanupComponentKind, AppError> {
    match value {
        "system_ads" => Ok(AndroidCleanupComponentKind::SystemAds),
        "quick_app" => Ok(AndroidCleanupComponentKind::QuickApp),
        _ => Err(AppError::new("Android 清理组件类型无效。")),
    }
}

fn is_package_name(value: &str) -> bool {
    value.len() <= 255
        && value.split('.').count() >= 2
        && value.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })
}

#[cfg(test)]
mod tests {
    use super::{
        parse_package_list, parse_package_user_suspension_state, validate_legacy_restore_plan,
        PackageUserSuspensionState,
    };
    use app_core::android_cleanup::{
        AndroidCleanupChange, AndroidCleanupNetworkChange, AndroidCleanupPlan, AndroidObservedState,
    };

    fn legacy_plan(change: AndroidCleanupChange) -> AndroidCleanupPlan {
        AndroidCleanupPlan {
            device_identity_digest: "digest".to_owned(),
            source_backup_id: None,
            unbound_legacy_source: true,
            changes: vec![change],
            skipped: Vec::new(),
            warnings: Vec::new(),
        }
    }

    fn restore_change(package_name: &str) -> AndroidCleanupChange {
        AndroidCleanupChange {
            package_name: package_name.to_owned(),
            display_name: "测试组件".to_owned(),
            expected_state: AndroidObservedState::Suspended,
            desired_suspended: false,
            network_access: None,
        }
    }

    #[test]
    fn legacy_restore_plan_allows_only_non_msa_unsuspend_without_network_changes() {
        assert!(
            validate_legacy_restore_plan(&legacy_plan(restore_change("com.example.app"))).is_ok()
        );

        let mut msa = restore_change("com.miui.msa.global");
        msa.expected_state = AndroidObservedState::Suspended;
        assert!(validate_legacy_restore_plan(&legacy_plan(msa)).is_err());

        let mut suspend = restore_change("com.example.app");
        suspend.desired_suspended = true;
        assert!(validate_legacy_restore_plan(&legacy_plan(suspend)).is_err());

        let mut network = restore_change("com.example.app");
        network.network_access = Some(AndroidCleanupNetworkChange {
            expected_enabled: false,
            desired_enabled: true,
        });
        assert!(validate_legacy_restore_plan(&legacy_plan(network)).is_err());
    }

    #[test]
    fn suspended_state_is_bound_to_the_requested_user() {
        let output = "Package [com.example.app]\n  User 10: installed=true suspended=true\n  User 0: installed=true suspended=false\n";

        assert_eq!(
            parse_package_user_suspension_state(output, 0),
            PackageUserSuspensionState::NotSuspended
        );
        assert_eq!(
            parse_package_user_suspension_state(output, 10),
            PackageUserSuspensionState::Suspended
        );
    }

    #[test]
    fn suspended_state_is_unknown_when_user_state_is_missing_or_ambiguous() {
        assert_eq!(
            parse_package_user_suspension_state("Package [com.example.app]\n suspended=true\n", 0),
            PackageUserSuspensionState::Unknown
        );
        assert_eq!(
            parse_package_user_suspension_state(
                "User 0: installed=true suspended=true\nUser 0: installed=true suspended=false\n",
                0
            ),
            PackageUserSuspensionState::Unknown
        );
        assert_eq!(
            parse_package_user_suspension_state("User 0: installed=false suspended=false\n", 0),
            PackageUserSuspensionState::NotInstalled
        );
        assert_eq!(
            parse_package_user_suspension_state("User 00: installed=true suspended=false\n", 0),
            PackageUserSuspensionState::Unknown
        );
        assert_eq!(
            parse_package_user_suspension_state("User 0 : installed=true suspended=false\n", 0),
            PackageUserSuspensionState::Unknown
        );
        assert_eq!(
            parse_package_user_suspension_state("User  0: installed=true suspended=false\n", 0),
            PackageUserSuspensionState::Unknown
        );
        assert_eq!(
            parse_package_user_suspension_state(
                "User 0: installed=true suspended=true\nUser 0 : installed=true suspended=false\n",
                0
            ),
            PackageUserSuspensionState::Unknown
        );
    }

    #[test]
    fn package_inventory_rejects_unrecognized_output() {
        assert!(parse_package_list("package:com.example.app\n").is_ok());
        assert!(parse_package_list("package:com.example.app\npartial output\n").is_err());
        assert!(parse_package_list("package:invalid\n").is_err());
        assert!(parse_package_list(" package:com.example.app\n").is_err());
        assert!(parse_package_list("package: com.example.app\n").is_err());
    }
}
