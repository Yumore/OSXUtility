use crate::android_ui_hierarchy::AndroidUiNode;
use app_core::android_backup::{android_device_identity_digest, AndroidBackupEntry};
use app_core::android_notification_channels::{
    classify_android_notification_channel, plan_android_notification_channel_disable,
    plan_android_notification_channel_enable, plan_android_notification_channel_restore,
    verify_android_notification_channels, AndroidNotificationChannelApplyResult,
    AndroidNotificationChannelCandidate, AndroidNotificationChannelObservation,
    AndroidNotificationChannelPlan, AndroidNotificationChannelScan,
    AndroidNotificationChannelVerification, AndroidNotificationChannelVerificationRequest,
    ANDROID_NOTIFICATION_CHANNEL_DISABLE_CONFIRMATION,
    ANDROID_NOTIFICATION_CHANNEL_ENABLE_CONFIRMATION,
    ANDROID_NOTIFICATION_CHANNEL_RESTORE_CONFIRMATION,
};
use app_core::android_window_identity::{
    parse_android_window_identity, AndroidWindowOwnerObservation,
};
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use std::collections::{HashMap, HashSet};
use std::thread;
use std::time::Duration;

const MAX_NOTIFICATION_DUMP_BYTES: usize = 4 * 1024 * 1024;
const MAX_NOTIFICATION_CHANNELS: usize = 20_000;
const PACKAGE_PREFERENCES_HEADERS: [&str; 2] = ["PackagePreferences:", "per-package config:"];

#[derive(Clone, Copy, Debug, Default)]
pub struct AndroidNotificationChannelScanner;

impl AndroidNotificationChannelScanner {
    /// Reads channel metadata only. It does not request notification bodies or alter device state.
    pub fn scan(
        &self,
        session: &super::AndroidDeviceSession,
        cancellation: &CancellationToken,
    ) -> Result<AndroidNotificationChannelScan, AppError> {
        let output = read_notification_dump(session, cancellation)?;
        scan_notification_dump(&output, false)
    }

    /// Includes eligible disabled channels for the GUI's explicit enable workflow. The CLI's
    /// existing `scan` contract remains limited to enabled channels for compatibility.
    pub fn scan_for_management(
        &self,
        session: &super::AndroidDeviceSession,
        cancellation: &CancellationToken,
    ) -> Result<AndroidNotificationChannelScan, AppError> {
        let output = read_notification_dump(session, cancellation)?;
        scan_notification_dump(&output, true)
    }

    /// Rechecks only explicitly selected channels from transient, redacted shell output.
    /// The returned data contains status summaries only; it cannot authorize a device change.
    pub fn verify_selected(
        &self,
        session: &super::AndroidDeviceSession,
        requested: &[AndroidNotificationChannelVerificationRequest],
        cancellation: &CancellationToken,
    ) -> Result<AndroidNotificationChannelVerification, AppError> {
        if requested.is_empty() || requested.len() > 512 {
            return Err(AppError::new("通知渠道复核数量为空或超过 512 项限制。"));
        }
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 通知渠道复核已取消。"));
        }
        let output = read_notification_dump(session, cancellation)?;
        let parsed = parse_notification_dump_exact_identity(&output);
        drop(output);
        let (channels, malformed_channel_lines, saw_channel_line) = parsed?;
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 通知渠道复核已取消。"));
        }

        let requested_keys = requested
            .iter()
            .map(|request| {
                (
                    request.package_name.clone(),
                    request.channel_id.trim().to_owned(),
                )
            })
            .collect::<std::collections::HashSet<_>>();
        let observations = channels
            .into_values()
            .filter(|channel| {
                requested_keys.contains(&(
                    channel.package_name.clone(),
                    channel.channel_id.trim().to_owned(),
                ))
            })
            .map(|channel| AndroidNotificationChannelObservation {
                package_name: channel.package_name,
                channel_id: channel.channel_id,
                name: channel.name,
                importance: channel.importance,
                deleted: channel.deleted,
                app_notifications_blocked: channel.app_notifications_blocked,
                system_locked: channel.system_locked,
                foreground_service: channel.foreground_service,
            })
            .collect::<Vec<_>>();

        verify_android_notification_channels(
            requested,
            &observations,
            malformed_channel_lines != 0 || !saw_channel_line,
        )
        .map_err(|message| AppError::new(message).at_stage("复核通知渠道状态"))
    }

    /// Builds a device-bound disable preview from exact channels in the latest scan. The preview
    /// remains non-authorizing until `apply_disable` receives the explicit confirmation token.
    pub fn plan_disable(
        &self,
        session: &super::AndroidDeviceSession,
        selected: &[(String, String)],
        cancellation: &CancellationToken,
    ) -> Result<AndroidNotificationChannelPlan, AppError> {
        let scan = self.scan(session, cancellation)?;
        plan_android_notification_channel_disable(&scan, selected, session.serial())
            .map_err(|message| AppError::new(message).at_stage("准备通知渠道只读预览"))
    }

    /// Builds an explicit enable preview for user-selected channels from a fresh device read.
    /// Only currently disabled, unblocked, undeleted and policy-eligible targets are accepted.
    pub fn plan_enable(
        &self,
        session: &super::AndroidDeviceSession,
        requested: &[AndroidNotificationChannelVerificationRequest],
        cancellation: &CancellationToken,
    ) -> Result<AndroidNotificationChannelPlan, AppError> {
        if requested.is_empty() || requested.len() > 512 {
            return Err(AppError::new("通知渠道启用目标为空或超过 512 项限制。"));
        }
        let mut selected = Vec::with_capacity(requested.len());
        let mut selected_keys = HashSet::with_capacity(requested.len());
        for request in requested {
            let key = (request.package_name.clone(), request.channel_id.clone());
            if !selected_keys.insert(key.clone()) {
                return Err(AppError::new("通知渠道启用目标重复；未生成预览。"));
            }
            selected.push(key);
        }
        let output = read_notification_dump(session, cancellation)?;
        let parsed = parse_notification_dump_exact_identity(&output);
        drop(output);
        let (channels, malformed, saw_channels) = parsed?;
        if malformed != 0 || !saw_channels {
            return Err(AppError::new(
                "当前通知状态存在无法解析的渠道；未生成启用预览。",
            ));
        }
        let mut observations = Vec::with_capacity(selected.len());
        for key in &selected_keys {
            let channel = channels
                .get(key)
                .ok_or_else(|| AppError::new("指定通知渠道未找到；未生成启用预览。"))?;
            if !is_channel_metadata_eligible(channel) {
                return Err(AppError::new(
                    "指定渠道命中保护、系统锁定、服务通知或不可支持规则；未生成启用预览。",
                ));
            }
            observations.push(AndroidNotificationChannelObservation {
                package_name: channel.package_name.clone(),
                channel_id: channel.channel_id.clone(),
                name: channel.name.clone(),
                importance: channel.importance,
                deleted: channel.deleted,
                app_notifications_blocked: channel.app_notifications_blocked,
                system_locked: channel.system_locked,
                foreground_service: channel.foreground_service,
            });
        }
        plan_android_notification_channel_enable(&selected, &observations, session.serial())
            .map_err(|message| AppError::new(message).at_stage("准备通知渠道启用预览"))
    }

    /// Builds a restore preview only from notification-channel states present in a verified,
    /// same-device backup. Live state and protection metadata are reread before returning it.
    pub fn plan_restore(
        &self,
        session: &super::AndroidDeviceSession,
        source_backup_id: &str,
        backups: &super::AndroidBackupProvider,
        cancellation: &CancellationToken,
    ) -> Result<AndroidNotificationChannelPlan, AppError> {
        let manifest = backups.verify_device(session, source_backup_id, cancellation)?;
        let selected = manifest
            .entries
            .iter()
            .filter_map(|entry| match entry {
                AndroidBackupEntry::NotificationChannel {
                    package_name,
                    channel_id,
                    enabled,
                } => Some((package_name.clone(), channel_id.clone(), *enabled)),
                _ => None,
            })
            .collect::<Vec<_>>();
        if selected.is_empty() || selected.len() > 512 {
            return Err(AppError::new(
                "来源备份未包含有效通知渠道状态，或目标超过 512 项；未生成预览。",
            ));
        }
        let requested = selected
            .iter()
            .map(|(package_name, channel_id, _)| {
                (
                    package_name.to_ascii_lowercase(),
                    channel_id.to_ascii_lowercase(),
                )
            })
            .collect::<HashSet<_>>();
        let output = read_notification_dump(session, cancellation)?;
        let (channels, malformed, saw_channels) = parse_notification_dump(&output)?;
        if malformed != 0 || !saw_channels {
            return Err(AppError::new(
                "当前通知状态包含无法解析的渠道；未生成恢复预览。",
            ));
        }
        let mut observations = Vec::with_capacity(requested.len());
        for channel in channels.into_values().filter(|channel| {
            requested.contains(&(
                channel.package_name.to_ascii_lowercase(),
                channel.channel_id.to_ascii_lowercase(),
            ))
        }) {
            if !is_channel_metadata_eligible(&channel) {
                return Err(AppError::new(
                    "来源备份中的渠道当前命中保护、系统锁定或服务通知规则；未生成恢复预览。",
                ));
            }
            observations.push(AndroidNotificationChannelObservation {
                package_name: channel.package_name,
                channel_id: channel.channel_id,
                name: channel.name,
                importance: channel.importance,
                deleted: channel.deleted,
                app_notifications_blocked: channel.app_notifications_blocked,
                system_locked: channel.system_locked,
                foreground_service: channel.foreground_service,
            });
        }
        plan_android_notification_channel_restore(&selected, &observations, session.serial())
            .map_err(|message| AppError::new(message).at_stage("准备通知渠道恢复预览"))
    }

    /// Applies explicitly selected channel disables one transaction at a time. The complete
    /// target set is backed up before the first change; every channel is revalidated, and any
    /// failed or unknown result stops the batch.
    /// Unknown OEM layouts fail closed and never fall back to coordinate guessing.
    pub fn apply_disable(
        &self,
        session: &super::AndroidDeviceSession,
        plan: &AndroidNotificationChannelPlan,
        confirmation: &str,
        backups: &super::AndroidBackupProvider,
        cancellation: &CancellationToken,
    ) -> Result<AndroidNotificationChannelApplyResult, AppError> {
        if confirmation != ANDROID_NOTIFICATION_CHANNEL_DISABLE_CONFIRMATION {
            return Err(AppError::new("通知渠道关闭尚未获得精确确认；未执行变更。"));
        }
        if plan.changes().is_empty()
            || plan.changes().len() > 512
            || plan
                .changes()
                .iter()
                .any(|change| change.expected_enabled != true || change.desired_enabled)
        {
            return Err(AppError::new(
                "通知渠道关闭计划为空、超过 512 项或包含非关闭目标；未执行变更。",
            ));
        }
        self.apply_channel_batch(session, plan, backups, cancellation)
    }

    /// Enables explicitly selected channels after exact confirmation. The whole target set is
    /// backed up while still disabled before the first change; any unknown result stops the batch.
    pub fn apply_enable(
        &self,
        session: &super::AndroidDeviceSession,
        plan: &AndroidNotificationChannelPlan,
        confirmation: &str,
        backups: &super::AndroidBackupProvider,
        cancellation: &CancellationToken,
    ) -> Result<AndroidNotificationChannelApplyResult, AppError> {
        if confirmation != ANDROID_NOTIFICATION_CHANNEL_ENABLE_CONFIRMATION {
            return Err(AppError::new("通知渠道启用尚未获得精确确认；未执行变更。"));
        }
        if plan.changes().is_empty()
            || plan.changes().len() > 512
            || plan
                .changes()
                .iter()
                .any(|change| change.expected_enabled || !change.desired_enabled)
        {
            return Err(AppError::new(
                "通知渠道启用计划为空、超过 512 项或包含非启用目标；未执行变更。",
            ));
        }
        self.apply_channel_batch(session, plan, backups, cancellation)
    }

    /// Restores exact channel states from a same-device backup after a fresh preview and exact
    /// confirmation. The complete current target set is backed up before the first change;
    /// failures stop the batch and preserve that pre-change backup.
    pub fn apply_restore(
        &self,
        session: &super::AndroidDeviceSession,
        plan: &AndroidNotificationChannelPlan,
        source_backup_id: &str,
        confirmation: &str,
        backups: &super::AndroidBackupProvider,
        cancellation: &CancellationToken,
    ) -> Result<AndroidNotificationChannelApplyResult, AppError> {
        if confirmation != ANDROID_NOTIFICATION_CHANNEL_RESTORE_CONFIRMATION {
            return Err(AppError::new("通知渠道恢复尚未获得精确确认；未执行变更。"));
        }
        if plan.changes().is_empty() || plan.changes().len() > 512 {
            return Err(AppError::new(
                "通知渠道恢复计划为空或超过 512 项；未执行变更。",
            ));
        }
        if plan
            .changes()
            .iter()
            .any(|change| change.expected_enabled == change.desired_enabled)
        {
            return Err(AppError::new("通知渠道恢复目标没有状态变化；未执行。"));
        }
        let manifest = backups.verify_device(session, source_backup_id, cancellation)?;
        for change in plan.changes() {
            let source_matches = manifest.entries.iter().any(|entry| {
                matches!(entry, AndroidBackupEntry::NotificationChannel {
                    package_name,
                    channel_id,
                    enabled,
                } if package_name == &change.package_name
                    && channel_id == &change.channel_id
                    && *enabled == change.desired_enabled)
            });
            if !source_matches {
                return Err(AppError::new(
                    "同设备来源备份未包含全部目标渠道状态；未执行恢复。",
                ));
            }
        }
        self.apply_channel_batch(session, plan, backups, cancellation)
    }

    fn apply_channel_batch(
        &self,
        session: &super::AndroidDeviceSession,
        plan: &AndroidNotificationChannelPlan,
        backups: &super::AndroidBackupProvider,
        cancellation: &CancellationToken,
    ) -> Result<AndroidNotificationChannelApplyResult, AppError> {
        let batch_backup = session.with_exclusive(|session| {
            if cancellation.is_cancelled() {
                return Err(AppError::new("Android 通知渠道批次已取消；未创建备份或执行变更。"));
            }
            if !plan.is_bound_to(
                &android_device_identity_digest(session.serial()).map_err(AppError::new)?,
            ) {
                return Err(AppError::new("设备与通知渠道预览不一致；未执行变更。"));
            }
            session.wait_until_unlocked_locked()?;
            let before_text = read_notification_dump_locked(session, cancellation)?;
            let (before, malformed, saw_channels) = parse_notification_dump(&before_text)?;
            if malformed != 0 || !saw_channels {
                return Err(AppError::new(
                    "当前通知状态包含无法解析的渠道；未创建备份或执行变更。",
                ));
            }

            let mut entries = Vec::with_capacity(plan.changes().len());
            let mut packages = HashSet::new();
            for change in plan.changes() {
                if !is_safe_channel_launch_id(&change.channel_id) {
                    return Err(AppError::new(
                        "渠道 ID 含当前直接设置入口不支持的字符；未创建备份或执行变更。",
                    ));
                }
                let key = (
                    change.package_name.to_ascii_lowercase(),
                    change.channel_id.trim().to_ascii_lowercase(),
                );
                let current = before
                    .get(&key)
                    .ok_or_else(|| AppError::new("预览渠道已不存在；请重新扫描。"))?;
                if current.importance.map(|value| value != 0) != Some(change.expected_enabled)
                    || current.deleted
                    || current.app_notifications_blocked
                    || current.name != change.name
                    || !is_channel_metadata_eligible(current)
                {
                    return Err(AppError::new(
                        "至少一个预览渠道的状态、名称或保护条件已变化；请重新扫描。",
                    ));
                }
                packages.insert(change.package_name.clone());
                entries.push(AndroidBackupEntry::NotificationChannel {
                    package_name: change.package_name.clone(),
                    channel_id: change.channel_id.clone(),
                    enabled: change.expected_enabled,
                });
            }
            for package in packages {
                if read_appops_mode_locked(session, &package)?.is_none() {
                    return Err(AppError::new(
                        "无法确认至少一个应用的通知权限模式；为避免遗漏全局权限副作用，未创建备份或操作。",
                    ));
                }
            }
            backups.create_locked(session, entries)
        })?;

        let mut aggregate = AndroidNotificationChannelApplyResult {
            backup_ids: vec![batch_backup.backup_id.clone()],
            applied_count: 0,
            stopped_reason: None,
        };
        for index in 0..plan.changes().len() {
            if cancellation.is_cancelled() {
                let message = format!(
                    "Android 通知渠道批次已取消；未继续处理剩余项目。执行前备份 {} 已保留。",
                    batch_backup.backup_id
                );
                if aggregate.applied_count == 0 {
                    return Err(AppError::new(message));
                }
                aggregate.stopped_reason = Some(message);
                break;
            }
            let Some(single_plan) = plan.single_change(index) else {
                return Err(AppError::new("通知渠道批次计划索引无效；已停止。"));
            };
            match self.apply_channel_plan(
                session,
                &single_plan,
                &batch_backup.backup_id,
                cancellation,
            ) {
                Ok(result) => {
                    aggregate.applied_count += result.applied_count;
                    if let Some(reason) = result.stopped_reason {
                        aggregate.stopped_reason = Some(reason);
                        break;
                    }
                }
                Err(error) if aggregate.applied_count == 0 => return Err(error),
                Err(error) => {
                    aggregate.stopped_reason = Some(error.message);
                    break;
                }
            }
        }
        Ok(aggregate)
    }

    fn apply_channel_plan(
        &self,
        session: &super::AndroidDeviceSession,
        plan: &AndroidNotificationChannelPlan,
        backup_id: &str,
        cancellation: &CancellationToken,
    ) -> Result<AndroidNotificationChannelApplyResult, AppError> {
        if plan.changes().len() != 1
            || plan
                .changes()
                .iter()
                .any(|change| change.expected_enabled == change.desired_enabled)
        {
            return Err(AppError::new("通知渠道操作必须包含一个明确状态变化目标。"));
        }
        let change = plan.changes()[0].clone();
        if !is_safe_channel_launch_id(&change.channel_id) {
            return Err(AppError::new(
                "渠道 ID 含当前直接设置入口不支持的字符；未执行变更。",
            ));
        }
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 通知渠道操作已取消；未执行变更。"));
        }

        session.with_exclusive(|session| {
            if !plan.is_bound_to(
                &android_device_identity_digest(session.serial()).map_err(AppError::new)?,
            ) {
                return Err(AppError::new("设备与通知渠道预览不一致；未执行变更。"));
            }
            session.wait_until_unlocked_locked()?;
            let before_text = read_notification_dump_locked(session, cancellation)?;
            let (before, malformed, saw_channels) = parse_notification_dump(&before_text)?;
            if malformed != 0 || !saw_channels {
                return Err(AppError::new(
                    "当前通知状态包含无法解析的渠道；未执行本项变更。",
                ));
            }
            let key = (
                change.package_name.to_ascii_lowercase(),
                change.channel_id.trim().to_ascii_lowercase(),
            );
            let current = before
                .get(&key)
                .ok_or_else(|| AppError::new("预览渠道已不存在；请重新扫描。"))?;
            if current.importance.map(|value| value != 0) != Some(change.expected_enabled) {
                return Err(AppError::new("预览渠道当前状态已变化；请重新扫描。"));
            }
            if current.deleted
                || current.app_notifications_blocked
                || current.name != change.name
                || !is_channel_metadata_eligible(current)
            {
                return Err(AppError::new(
                    "预览渠道状态、名称或保护条件已变化；请重新扫描。",
                ));
            }
            let original_appops_mode =
                read_appops_mode_locked(session, &change.package_name)?.ok_or_else(|| {
                    AppError::new(
                        "无法确认应用通知权限模式；为避免遗漏全局权限副作用，未执行本项操作。",
                    )
                })?;

            let mut appops_cleanup_required = false;
            let mut channel_change_verified = false;
            let outcome = (|| {
                if cancellation.is_cancelled() {
                    return Err(AppError::new("Android 通知渠道操作已取消。"));
                }
                // Opening Settings can itself change POST_NOTIFICATION on some Android versions.
                // Schedule compensation before navigation so every later failure still checks it.
                appops_cleanup_required = true;
                open_channel_page_locked(
                    session,
                    &change.package_name,
                    &change.channel_id,
                    &change.name,
                    cancellation,
                )?;
                let initial = observe_channel_page_locked(session, &change.name, cancellation)?
                    .ok_or_else(|| {
                        AppError::new("系统通知设置页、渠道标题或唯一开关无法识别；未点击。")
                    })?;
                if initial.checked() != change.expected_enabled {
                    return Err(AppError::new(
                        "系统设置页开关与预览状态不符；未点击开关。",
                    ));
                }
                tap_channel_switch_locked(session, &change.name, &initial, cancellation)?;
                wait_channel_switch_locked(
                    session,
                    &change.name,
                    change.desired_enabled,
                    cancellation,
                )?;

                let after_text = read_notification_dump_locked(session, cancellation)?;
                let (after, malformed, saw_channels) = parse_notification_dump(&after_text)?;
                if malformed != 0 || !saw_channels {
                    return Err(AppError::new(
                        "渠道开关已操作，但系统复读不完整；结果未知。",
                    ));
                }
                let observed = after.get(&key).ok_or_else(|| {
                    AppError::new("渠道开关已操作，但系统复读未找到目标；结果未知。")
                })?;
                let ui_state = observe_channel_page_locked(session, &change.name, cancellation)?
                    .ok_or_else(|| {
                        AppError::new("写入后通知设置页或唯一渠道开关无法复读。")
                    })?;
                let target_matches = !observed.deleted
                    && !observed.app_notifications_blocked
                    && observed.importance.map(|value| value != 0)
                        == Some(change.desired_enabled)
                    && ui_state.checked() == change.desired_enabled;
                if !target_matches {
                    return Err(AppError::new(
                        "渠道页面与系统状态复读不一致；结果未知。",
                    ));
                }

                if has_unexpected_same_app_side_effect(&before, &after, &key) {
                    let rolled_back = rollback_channel_switch_locked(
                        session,
                        &change.package_name,
                        &change.channel_id,
                        &change.name,
                        change.desired_enabled,
                        cancellation,
                    );
                    let rollback_verified = rolled_back
                        && read_notification_dump_locked(session, cancellation)
                            .and_then(|text| parse_notification_dump(&text))
                            .is_ok_and(|(restored, malformed, _)| {
                                malformed == 0
                                    && same_app_channel_states(&before, &restored, &key)
                            });
                    return Err(AppError::new(if rollback_verified {
                        "检测到应用总开关或同应用其他渠道副作用；已尝试撤销当前目标并复读确认，已停止。"
                            .to_owned()
                    } else {
                        "检测到应用总开关或同应用其他渠道副作用；回滚未能确认，已停止。请在手机上检查通知设置。"
                            .to_owned()
                    }));
                }

                // The channel and same-app sibling states are verified. If a later AppOps
                // read/cleanup fails, report the applied channel and stop the remaining batch.
                channel_change_verified = true;
                let current_appops_mode = read_appops_mode_locked(session, &change.package_name)?
                    .ok_or_else(|| {
                        AppError::new(
                            "渠道状态已变更，但应用通知权限模式无法复读；结果部分完成。",
                        )
                    })?;
                if appops_cleanup_action(&original_appops_mode, Some(&current_appops_mode))
                    == AppOpsCleanupAction::UnexpectedChange
                {
                    return Err(AppError::new(
                        "渠道状态已变更，且应用通知权限模式出现非预期变化；已停止并保留备份。",
                    ));
                }

                Ok(())
            })();

            let appops_cleanup = if appops_cleanup_required {
                restore_appops_side_effect_locked(session, &change.package_name, &original_appops_mode)
            } else {
                Ok(())
            };
            finalize_channel_apply(
                backup_id,
                channel_change_verified,
                outcome,
                appops_cleanup,
            )
            .map_err(|error| {
                AppError::new(format!(
                    "{} 执行前备份 {} 已保留。",
                    error.message, backup_id
                ))
            })
        })
    }
}

fn finalize_channel_apply(
    backup_id: &str,
    channel_change_verified: bool,
    outcome: Result<(), AppError>,
    appops_cleanup: Result<(), AppError>,
) -> Result<AndroidNotificationChannelApplyResult, AppError> {
    let partial = |message: String| AndroidNotificationChannelApplyResult {
        backup_ids: vec![backup_id.to_owned()],
        applied_count: 1,
        stopped_reason: Some(format!(
            "{message} 执行前备份 {backup_id} 已保留；已停止后续渠道。"
        )),
    };

    match (channel_change_verified, outcome, appops_cleanup) {
        (true, Ok(()), Ok(())) => Ok(AndroidNotificationChannelApplyResult {
            backup_ids: vec![backup_id.to_owned()],
            applied_count: 1,
            stopped_reason: None,
        }),
        (true, Ok(()), Err(cleanup_error)) => Ok(partial(format!(
            "渠道状态已确认变更，但 AppOps 副作用恢复未能确认：{}",
            cleanup_error.message
        ))),
        (true, Err(error), Ok(())) => Ok(partial(format!(
            "渠道状态已确认变更，但操作后续校验未完成：{}",
            error.message
        ))),
        (true, Err(error), Err(cleanup_error)) => Ok(partial(format!(
            "渠道状态已确认变更；操作后续校验失败：{}；AppOps 副作用清理也未能确认：{}",
            error.message, cleanup_error.message
        ))),
        (false, Ok(()), _) => Err(AppError::new(
            "通知渠道执行结果缺少状态复核标记；已停止并保留备份。",
        )),
        (false, Err(error), Ok(())) => Err(error),
        (false, Err(error), Err(cleanup_error)) if error.message == cleanup_error.message => {
            Err(error)
        }
        (false, Err(error), Err(cleanup_error)) => Err(AppError::new(format!(
            "{}；AppOps 副作用清理也未能确认：{}",
            error.message, cleanup_error.message
        ))),
    }
}

fn read_notification_dump(
    session: &super::AndroidDeviceSession,
    cancellation: &CancellationToken,
) -> Result<String, AppError> {
    if cancellation.is_cancelled() {
        return Err(AppError::new("Android 通知渠道检查已取消。"));
    }
    session.with_exclusive(|session| read_notification_dump_locked(session, cancellation))
}

fn read_notification_dump_locked(
    session: &super::AndroidDeviceSession,
    cancellation: &CancellationToken,
) -> Result<String, AppError> {
    if cancellation.is_cancelled() {
        return Err(AppError::new("Android 通知渠道检查已取消。"));
    }
    // Do not pass --noredact: channel metadata is read from redacted output. The process
    // runner persists command timing only; stdout remains transient and is never logged.
    let output = session.run_shell_locked(&["dumpsys", "notification"])?;
    if output.cancelled || cancellation.is_cancelled() {
        return Err(AppError::new("Android 通知渠道检查已取消。"));
    }
    if output.timed_out {
        return Err(AppError::new("读取 Android 通知渠道超时；未返回部分清单。"));
    }
    if output.exit_code != Some(0) {
        return Err(AppError::new("读取 Android 通知渠道失败；未返回部分清单。"));
    }
    if output.stdout_truncated || output.stdout.len() > MAX_NOTIFICATION_DUMP_BYTES {
        return Err(AppError::new(
            "Android 通知状态输出超过限制；未解析或返回部分清单。",
        ));
    }
    Ok(output.stdout)
}

#[derive(Clone, Eq, PartialEq)]
struct ChannelPageSwitch {
    node: AndroidUiNode,
}

impl ChannelPageSwitch {
    fn checked(&self) -> bool {
        self.node.checked
    }
}

fn observe_channel_page_locked(
    session: &super::AndroidDeviceSession,
    channel_name: &str,
    cancellation: &CancellationToken,
) -> Result<Option<ChannelPageSwitch>, AppError> {
    if cancellation.is_cancelled() {
        return Err(AppError::new("Android 通知渠道操作已取消。"));
    }
    let before = read_notification_window_locked(session)?;
    let hierarchy = session.read_hierarchy_locked()?;
    let after = read_notification_window_locked(session)?;
    if before != after || !is_known_channel_page_owner(&after) {
        return Ok(None);
    }

    let title_matches = hierarchy
        .nodes
        .iter()
        .filter(|node| {
            node.visible
                && node.bounds.within(hierarchy.screen)
                && node.text.trim() == channel_name
                && (node.bounds.top < (hierarchy.screen.height as i32 * 22 / 100)
                    || (node.bounds.top < (hierarchy.screen.height as i32 * 40 / 100)
                        && ["entity_header_title", "header_title"]
                            .iter()
                            .any(|id| node.resource_id.ends_with(id))))
        })
        .count();
    if title_matches != 1 {
        return Ok(None);
    }

    let mut switches = hierarchy.nodes.iter().filter(|node| {
        let label = if node.text.trim().is_empty() {
            node.content_description.trim()
        } else {
            node.text.trim()
        };
        node.checkable
            && node.checked_known
            && node.enabled
            && node.visible
            && node.bounds.within(hierarchy.screen)
            && !node.class_name.contains("RadioButton")
            && is_allow_notification_label(label)
    });
    let Some(node) = switches.next() else {
        return Ok(None);
    };
    if switches.next().is_some() {
        return Ok(None);
    }
    Ok(Some(ChannelPageSwitch { node: node.clone() }))
}

fn read_notification_window_locked(
    session: &super::AndroidDeviceSession,
) -> Result<app_core::android_window_identity::AndroidWindowIdentitySnapshot, AppError> {
    let output = session.run_shell_locked(&["dumpsys", "window"])?;
    if output.cancelled {
        return Err(AppError::new("Android 页面身份检查已取消。"));
    }
    if output.timed_out || output.exit_code != Some(0) || output.stdout_truncated {
        return Err(AppError::new("无法安全读取通知设置页面归属。"));
    }
    Ok(parse_android_window_identity(&output.stdout))
}

fn is_known_channel_page_owner(
    snapshot: &app_core::android_window_identity::AndroidWindowIdentitySnapshot,
) -> bool {
    let (
        AndroidWindowOwnerObservation::Observed(current),
        AndroidWindowOwnerObservation::Observed(app),
    ) = (&snapshot.current_focus, &snapshot.focused_app)
    else {
        return false;
    };
    if current != app {
        return false;
    }
    let package = current.package_name.as_str();
    let component = if current.component_name.starts_with('.') {
        format!("{package}{}", current.component_name)
    } else {
        current.component_name.clone()
    };
    match package {
        "com.android.settings" => {
            !component.contains("AppNotificationSettings")
                && (component.to_ascii_lowercase().contains("notification")
                    || component.ends_with("SubSettings"))
        }
        "com.oplus.notificationmanager" => {
            component.ends_with("ChannelNotificationSettingsActivity")
        }
        "com.coloros.notificationmanager" => {
            component.ends_with("ChannelNotificationSettingsActivity")
        }
        "com.hihonor.systemmanager" | "com.huawei.systemmanager" => {
            component.contains(".notificationmanager.ui.")
                && component.contains("Notification")
                && component.ends_with("Activity")
        }
        // Upstream uses one Activity for the Vivo app-level notification page and channel pages.
        // Until the Rust app-page-to-channel-row path is ported, do not infer which toggle is shown.
        "com.vivo.systemuiplugin" | "com.android.systemui" => false,
        _ => false,
    }
}

fn is_allow_notification_label(value: &str) -> bool {
    matches!(
        value,
        "Allow notifications"
            | "Show notifications"
            | "允许通知"
            | "显示通知"
            | "允許通知"
            | "顯示通知"
    )
}

fn tap_channel_switch_locked(
    session: &super::AndroidDeviceSession,
    channel_name: &str,
    expected: &ChannelPageSwitch,
    cancellation: &CancellationToken,
) -> Result<(), AppError> {
    let current = observe_channel_page_locked(session, channel_name, cancellation)?
        .ok_or_else(|| AppError::new("通知设置页面或唯一渠道开关已变化；未点击。"))?;
    if current != *expected {
        return Err(AppError::new("通知渠道开关状态已变化；未点击。"));
    }
    let (x, y) = current.node.bounds.center();
    let output = session.run_shell_locked(&["input", "tap", &x.to_string(), &y.to_string()])?;
    ensure_action_succeeded(&output, "点击已识别的通知渠道开关")
}

fn wait_channel_switch_locked(
    session: &super::AndroidDeviceSession,
    channel_name: &str,
    desired_checked: bool,
    cancellation: &CancellationToken,
) -> Result<(), AppError> {
    for _ in 0..60 {
        if cancellation.is_cancelled() {
            return Err(AppError::new(
                "Android 通知渠道操作已取消；结果可能部分完成。",
            ));
        }
        if observe_channel_page_locked(session, channel_name, cancellation)?
            .is_some_and(|switch| switch.checked() == desired_checked)
        {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(250));
    }
    Err(AppError::new(
        "通知设置页面未能复读到目标开关状态；结果未知。",
    ))
}

fn wait_for_channel_page_locked(
    session: &super::AndroidDeviceSession,
    channel_name: &str,
    cancellation: &CancellationToken,
) -> Result<(), AppError> {
    for _ in 0..60 {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 通知渠道操作已取消；未点击开关。"));
        }
        if observe_channel_page_locked(session, channel_name, cancellation)?.is_some() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(250));
    }
    Err(AppError::new(
        "未能在系统设置中确认通知渠道页面、标题和唯一开关；未点击。",
    ))
}

/// Opens a channel directly first. If Android Settings leaves the request on its AOSP app-level
/// notification page, enter the uniquely identified channel row. Other OEM Settings hosts and
/// unrecognized routes remain unsupported.
fn open_channel_page_locked(
    session: &super::AndroidDeviceSession,
    package_name: &str,
    channel_id: &str,
    channel_name: &str,
    cancellation: &CancellationToken,
) -> Result<(), AppError> {
    open_channel_settings_locked(session, package_name, channel_id)?;

    for _ in 0..60 {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 通知渠道操作已取消；未点击开关。"));
        }
        if observe_channel_page_locked(session, channel_name, cancellation)?.is_some() {
            return Ok(());
        }
        let owner = read_notification_window_locked(session)?;
        if is_aosp_app_notification_page_owner(&owner) {
            break;
        }
        thread::sleep(Duration::from_millis(250));
    }

    if cancellation.is_cancelled() {
        return Err(AppError::new("Android 通知渠道操作已取消；未点击开关。"));
    }
    let owner = read_notification_window_locked(session)?;
    if !is_aosp_notification_settings_owner(&owner) {
        return Err(AppError::new(
            "通知渠道深链未到达可识别的渠道页或 AOSP 通知设置页；未进入其他厂商页面。",
        ));
    }

    open_app_notification_settings_locked(session, package_name)?;
    for _ in 0..60 {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 通知渠道操作已取消；未点击开关。"));
        }
        if observe_channel_page_locked(session, channel_name, cancellation)?.is_some() {
            return Ok(());
        }
        if let Some(row) = observe_aosp_app_channel_row_locked(session, channel_name)? {
            tap_aosp_app_channel_row_locked(session, channel_name, &row, cancellation)?;
            return wait_for_channel_page_locked(session, channel_name, cancellation);
        }
        thread::sleep(Duration::from_millis(250));
    }
    Err(AppError::new(
        "AOSP 应用通知页中没有可安全识别的单屏渠道行；未点击。",
    ))
}

#[derive(Clone, Eq, PartialEq)]
struct AospAppChannelRow {
    label: AndroidUiNode,
    click_target: AndroidUiNode,
}

fn observe_aosp_app_channel_row_locked(
    session: &super::AndroidDeviceSession,
    channel_name: &str,
) -> Result<Option<AospAppChannelRow>, AppError> {
    let before = read_notification_window_locked(session)?;
    let hierarchy = session.read_hierarchy_locked()?;
    let after = read_notification_window_locked(session)?;
    if before != after || !is_aosp_app_notification_page_owner(&after) {
        return Ok(None);
    }

    let mut labels = hierarchy.nodes.iter().enumerate().filter(|(_, node)| {
        node.visible
            && node.bounds.within(hierarchy.screen)
            && !node.checkable
            && node.package_name == "com.android.settings"
            && node.text.trim() == channel_name
    });
    let Some((label_index, label)) = labels.next() else {
        return Ok(None);
    };
    if labels.next().is_some() || label.bounds.top < (hierarchy.screen.height as i32 * 22 / 100) {
        return Ok(None);
    }

    // Use the nearest clickable ancestor only. If that node is too large, checkable, disabled,
    // or contains any switch, do not climb to a broader container that could include app-wide UI.
    let Some(click_index) = nearest_clickable_ancestor(&hierarchy, label_index) else {
        return Ok(None);
    };
    let click_target = &hierarchy.nodes[click_index];
    let row_height = click_target.bounds.bottom - click_target.bounds.top;
    let row_width = click_target.bounds.right - click_target.bounds.left;
    if !click_target.visible
        || !click_target.enabled
        || click_target.checkable
        || click_target.package_name != "com.android.settings"
        || !click_target.bounds.within(hierarchy.screen)
        || click_target.bounds.left > label.bounds.left
        || click_target.bounds.top > label.bounds.top
        || click_target.bounds.right < label.bounds.right
        || click_target.bounds.bottom < label.bounds.bottom
        || click_target.bounds.top < (hierarchy.screen.height as i32 * 22 / 100)
        || row_height <= 0
        || row_height > (hierarchy.screen.height as i32 / 5)
        || row_width < (hierarchy.screen.width as i32 / 2)
        || row_width > (hierarchy.screen.width as i32 * 98 / 100)
        || hierarchy.nodes.iter().enumerate().any(|(index, node)| {
            node_is_descendant_of(&hierarchy, index, click_index)
                && ((index != click_index && node.clickable)
                    || node.checkable
                    || is_allow_notification_label(node.text.trim())
                    || is_allow_notification_label(node.content_description.trim()))
        })
    {
        return Ok(None);
    }

    Ok(Some(AospAppChannelRow {
        label: label.clone(),
        click_target: click_target.clone(),
    }))
}

fn nearest_clickable_ancestor(
    hierarchy: &super::android_ui_hierarchy::AndroidUiHierarchy,
    node_index: usize,
) -> Option<usize> {
    let mut current = Some(node_index);
    for _ in 0..12 {
        let index = current?;
        let node = hierarchy.nodes.get(index)?;
        if node.clickable {
            return Some(index);
        }
        current = node.parent_index;
    }
    None
}

fn node_is_descendant_of(
    hierarchy: &super::android_ui_hierarchy::AndroidUiHierarchy,
    mut node_index: usize,
    ancestor_index: usize,
) -> bool {
    for _ in 0..MAX_CHANNEL_ROW_ANCESTOR_DEPTH {
        if node_index == ancestor_index {
            return true;
        }
        let Some(node) = hierarchy.nodes.get(node_index) else {
            return false;
        };
        let Some(parent_index) = node.parent_index else {
            return false;
        };
        node_index = parent_index;
    }
    false
}

const MAX_CHANNEL_ROW_ANCESTOR_DEPTH: usize = 64;

fn tap_aosp_app_channel_row_locked(
    session: &super::AndroidDeviceSession,
    channel_name: &str,
    expected: &AospAppChannelRow,
    cancellation: &CancellationToken,
) -> Result<(), AppError> {
    if cancellation.is_cancelled() {
        return Err(AppError::new("Android 通知渠道操作已取消；未点击开关。"));
    }
    let current = observe_aosp_app_channel_row_locked(session, channel_name)?
        .ok_or_else(|| AppError::new("AOSP 应用通知页或唯一渠道行已变化；未点击。"))?;
    if current != *expected {
        return Err(AppError::new("AOSP 通知渠道行状态已变化；未点击。"));
    }
    let (x, y) = current.click_target.bounds.center();
    let output = session.run_shell_locked(&["input", "tap", &x.to_string(), &y.to_string()])?;
    ensure_action_succeeded(&output, "进入唯一识别的 AOSP 通知渠道行")
}

fn open_app_notification_settings_locked(
    session: &super::AndroidDeviceSession,
    package_name: &str,
) -> Result<(), AppError> {
    let output = session.run_shell_locked(&[
        "am",
        "start",
        "-f",
        "0x10008000",
        "-a",
        "android.settings.APP_NOTIFICATION_SETTINGS",
        "--es",
        "android.provider.extra.APP_PACKAGE",
        package_name,
    ])?;
    ensure_action_succeeded(&output, "打开 AOSP 应用通知设置页")
}

fn is_aosp_notification_settings_owner(
    snapshot: &app_core::android_window_identity::AndroidWindowIdentitySnapshot,
) -> bool {
    let (
        AndroidWindowOwnerObservation::Observed(current),
        AndroidWindowOwnerObservation::Observed(app),
    ) = (&snapshot.current_focus, &snapshot.focused_app)
    else {
        return false;
    };
    if current != app || current.package_name != "com.android.settings" {
        return false;
    }
    let component = normalized_component(current);
    component.ends_with("SubSettings") || component.to_ascii_lowercase().contains("notification")
}

fn is_aosp_app_notification_page_owner(
    snapshot: &app_core::android_window_identity::AndroidWindowIdentitySnapshot,
) -> bool {
    let (
        AndroidWindowOwnerObservation::Observed(current),
        AndroidWindowOwnerObservation::Observed(app),
    ) = (&snapshot.current_focus, &snapshot.focused_app)
    else {
        return false;
    };
    current == app
        && current.package_name == "com.android.settings"
        && normalized_component(current)
            == "com.android.settings.Settings$AppNotificationSettingsActivity"
}

fn normalized_component(owner: &app_core::android_window_identity::AndroidWindowOwner) -> String {
    if owner.component_name.starts_with('.') {
        format!("{}{}", owner.package_name, owner.component_name)
    } else {
        owner.component_name.clone()
    }
}

fn read_appops_mode_locked(
    session: &super::AndroidDeviceSession,
    package_name: &str,
) -> Result<Option<String>, AppError> {
    let output =
        session.run_shell_locked(&["cmd", "appops", "get", package_name, "POST_NOTIFICATION"])?;
    parse_appops_mode_output(output)
}

fn read_appops_mode_locked_for_recovery(
    session: &super::AndroidDeviceSession,
    package_name: &str,
) -> Result<Option<String>, AppError> {
    let output = session.run_shell_locked_for_recovery(&[
        "cmd",
        "appops",
        "get",
        package_name,
        "POST_NOTIFICATION",
    ])?;
    parse_appops_mode_output(output)
}

fn parse_appops_mode_output(
    output: crate::android_adb::AndroidAdbCommandOutput,
) -> Result<Option<String>, AppError> {
    if output.cancelled
        || output.timed_out
        || output.exit_code != Some(0)
        || output.stdout_truncated
    {
        return Ok(None);
    }
    for line in output.stdout.lines() {
        if let Some((key, value)) = line.trim().split_once(':') {
            if key.trim() == "POST_NOTIFICATION" {
                let mode = value
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if !mode.is_empty()
                    && mode
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                {
                    return Ok(Some(mode));
                }
            }
        }
    }
    Ok(output
        .stdout
        .contains("No operations.")
        .then(|| "default".to_owned()))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AppOpsCleanupAction {
    NoChange,
    RestoreDefault,
    UnexpectedChange,
    Unknown,
}

fn appops_cleanup_action(original: &str, current: Option<&str>) -> AppOpsCleanupAction {
    match current {
        Some("allow") if original == "default" => AppOpsCleanupAction::RestoreDefault,
        Some(value) if value == original => AppOpsCleanupAction::NoChange,
        Some(_) => AppOpsCleanupAction::UnexpectedChange,
        None => AppOpsCleanupAction::Unknown,
    }
}

fn restore_appops_side_effect_locked(
    session: &super::AndroidDeviceSession,
    package_name: &str,
    original: &str,
) -> Result<(), AppError> {
    let current = read_appops_mode_locked_for_recovery(session, package_name)?;
    match appops_cleanup_action(original, current.as_deref()) {
        AppOpsCleanupAction::NoChange => Ok(()),
        AppOpsCleanupAction::RestoreDefault => restore_default_appops_locked(session, package_name),
        AppOpsCleanupAction::UnexpectedChange => Err(AppError::new(
            "渠道状态已变更，且应用通知权限模式出现非预期变化；已停止并保留备份。",
        )),
        AppOpsCleanupAction::Unknown => Err(AppError::new(
            "无法确认渠道操作后的应用通知权限模式；已保留执行前备份。",
        )),
    }
}

fn restore_default_appops_locked(
    session: &super::AndroidDeviceSession,
    package_name: &str,
) -> Result<(), AppError> {
    let output = session.run_shell_locked_for_recovery(&[
        "cmd",
        "appops",
        "set",
        package_name,
        "POST_NOTIFICATION",
        "default",
    ])?;
    ensure_action_succeeded(&output, "恢复通知权限模式")?;
    if read_appops_mode_locked_for_recovery(session, package_name)?.as_deref() != Some("default") {
        return Err(AppError::new(
            "通知渠道状态已变更，但应用通知权限模式恢复 default 后复读不匹配。",
        ));
    }
    Ok(())
}

fn rollback_channel_switch_locked(
    session: &super::AndroidDeviceSession,
    package_name: &str,
    channel_id: &str,
    channel_name: &str,
    current_checked: bool,
    cancellation: &CancellationToken,
) -> bool {
    let result = (|| {
        open_channel_page_locked(
            session,
            package_name,
            channel_id,
            channel_name,
            cancellation,
        )?;
        wait_channel_switch_locked(session, channel_name, current_checked, cancellation)?;
        let switch = observe_channel_page_locked(session, channel_name, cancellation)?
            .ok_or_else(|| AppError::new("通知渠道页面无法识别。"))?;
        if switch.checked() != current_checked {
            return Err(AppError::new("通知渠道状态变化；未执行回滚点击。"));
        }
        tap_channel_switch_locked(session, channel_name, &switch, cancellation)?;
        wait_channel_switch_locked(session, channel_name, !current_checked, cancellation)
    })();
    result.is_ok()
}

fn open_channel_settings_locked(
    session: &super::AndroidDeviceSession,
    package_name: &str,
    channel_id: &str,
) -> Result<(), AppError> {
    let output = session.run_shell_locked(&[
        "am",
        "start",
        "-f",
        "0x10008000",
        "-a",
        "android.settings.CHANNEL_NOTIFICATION_SETTINGS",
        "--es",
        "android.provider.extra.APP_PACKAGE",
        package_name,
        "--es",
        "android.provider.extra.CHANNEL_ID",
        channel_id,
    ])?;
    ensure_action_succeeded(&output, "打开通知渠道设置页面")
}

fn has_unexpected_same_app_side_effect(
    before: &HashMap<(String, String), RawChannel>,
    after: &HashMap<(String, String), RawChannel>,
    target: &(String, String),
) -> bool {
    let package = &target.0;
    before.iter().any(|(key, channel)| {
        key.0 == *package
            && key != target
            && after.get(key).map_or(true, |current| {
                !same_channel_effective_state(channel, current)
            })
    }) || after
        .iter()
        .any(|(key, channel)| key.0 == *package && !before.contains_key(key) && !channel.deleted)
        || before
            .get(target)
            .zip(after.get(target))
            .is_some_and(|(old, new)| {
                old.app_notifications_blocked != new.app_notifications_blocked
            })
}

fn same_app_channel_states(
    before: &HashMap<(String, String), RawChannel>,
    after: &HashMap<(String, String), RawChannel>,
    target: &(String, String),
) -> bool {
    let package = &target.0;
    let before_keys = before
        .keys()
        .filter(|key| key.0 == *package)
        .collect::<HashSet<_>>();
    let after_keys = after
        .keys()
        .filter(|key| key.0 == *package)
        .collect::<HashSet<_>>();
    before_keys == after_keys
        && before_keys.iter().all(|key| {
            before
                .get(*key)
                .zip(after.get(*key))
                .is_some_and(|(old, new)| same_channel_effective_state(old, new))
        })
}

fn same_channel_effective_state(left: &RawChannel, right: &RawChannel) -> bool {
    (
        left.importance == Some(0),
        left.deleted,
        left.app_notifications_blocked,
    ) == (
        right.importance == Some(0),
        right.deleted,
        right.app_notifications_blocked,
    )
}

fn is_channel_metadata_eligible(channel: &RawChannel) -> bool {
    let judgement = classify_android_notification_channel(
        &channel.package_name,
        &channel.channel_id,
        &channel.name,
        None,
        channel.foreground_service,
    );
    !channel.deleted
        && !channel.app_notifications_blocked
        && !channel.system_locked
        && !channel.foreground_service
        && !is_truncated_channel_id(&channel.channel_id)
        && judgement.marketing_candidate
        && !judgement.scan_excluded
        && !judgement.protected
        && !judgement.foreground_service
}

fn is_safe_channel_launch_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b':'))
}

fn ensure_action_succeeded(
    output: &super::AndroidAdbCommandOutput,
    stage: &str,
) -> Result<(), AppError> {
    if output.cancelled {
        return Err(AppError::new("Android 通知渠道操作已取消。").at_stage(stage));
    }
    if output.timed_out {
        return Err(AppError::new("Android 通知渠道操作超时。").at_stage(stage));
    }
    if output.exit_code != Some(0) {
        return Err(AppError::new("Android 通知渠道操作失败；未确认变更。")
            .at_stage(stage)
            .with_process_exit_code(output.exit_code.unwrap_or(-1)));
    }
    Ok(())
}

#[derive(Clone, Debug)]
struct RawChannel {
    package_name: String,
    channel_id: String,
    name: String,
    importance: Option<i32>,
    deleted: bool,
    app_notifications_blocked: bool,
    system_locked: bool,
    foreground_service: bool,
}

fn parse_notification_dump(
    output: &str,
) -> Result<(HashMap<(String, String), RawChannel>, usize, bool), AppError> {
    parse_notification_dump_with_identity_mode(output, false)
}

fn parse_notification_dump_exact_identity(
    output: &str,
) -> Result<(HashMap<(String, String), RawChannel>, usize, bool), AppError> {
    parse_notification_dump_with_identity_mode(output, true)
}

fn parse_notification_dump_with_identity_mode(
    output: &str,
    exact_identity: bool,
) -> Result<(HashMap<(String, String), RawChannel>, usize, bool), AppError> {
    if output.is_empty() || output.len() > MAX_NOTIFICATION_DUMP_BYTES {
        return Err(AppError::new("Android 通知状态输出为空或超过大小限制。"));
    }
    let start = PACKAGE_PREFERENCES_HEADERS
        .iter()
        .filter_map(|header| output.find(header))
        .min()
        .ok_or_else(|| AppError::new("系统未提供可识别的通知渠道区段；为避免误判，未返回清单。"))?;

    let mut current_package: Option<String> = None;
    let mut fixed_importance = false;
    let mut app_blocked = false;
    let mut channels: HashMap<(String, String), RawChannel> = HashMap::new();
    let mut malformed_channel_lines = 0usize;
    let mut saw_channel_line = false;

    for line in output[start..].lines() {
        if line.trim_start().starts_with("AppSettings:") {
            if let Some((package_name, uid)) = parse_app_settings(line) {
                if uid.is_some_and(|uid| uid >= 100_000) {
                    current_package = None;
                    fixed_importance = false;
                    app_blocked = false;
                    continue;
                }
                current_package = Some(package_name);
                fixed_importance = line.contains("fixedImportance=true");
                app_blocked = line.contains("importance=NONE");
            } else {
                current_package = None;
                fixed_importance = false;
                app_blocked = false;
            }
            continue;
        }
        if !line.contains("NotificationChannel{") {
            continue;
        }
        saw_channel_line = true;
        let Some(package_name) = current_package.as_ref() else {
            malformed_channel_lines = malformed_channel_lines.saturating_add(1);
            continue;
        };
        let Some(mut channel) = parse_channel_line(line, package_name, app_blocked) else {
            malformed_channel_lines = malformed_channel_lines.saturating_add(1);
            continue;
        };
        channel.system_locked =
            fixed_importance && !channel.deleted && line.contains("mBlockableSystem=false");
        channel.foreground_service = !channel.deleted
            && (line.contains("mFgServiceShown=true")
                || line.contains("mUserVisibleTaskShown=true"));

        let key = if exact_identity {
            (
                channel.package_name.clone(),
                channel.channel_id.trim().to_owned(),
            )
        } else {
            (
                channel.package_name.to_ascii_lowercase(),
                channel.channel_id.trim().to_ascii_lowercase(),
            )
        };
        match channels.get_mut(&key) {
            Some(previous) => {
                let retain_new = (previous.deleted && !channel.deleted)
                    || (previous.deleted == channel.deleted
                        && previous.importance == Some(0)
                        && channel.importance.is_some_and(|importance| importance != 0));
                let was_locked = previous.system_locked;
                let was_foreground = previous.foreground_service;
                if retain_new {
                    channel.system_locked |= was_locked;
                    channel.foreground_service |= was_foreground;
                    *previous = channel;
                } else {
                    previous.system_locked |= channel.system_locked;
                    previous.foreground_service |= channel.foreground_service;
                }
            }
            None => {
                if channels.len() >= MAX_NOTIFICATION_CHANNELS {
                    return Err(AppError::new(
                        "Android 通知渠道数量超过 20,000 项限制；未返回部分清单。",
                    ));
                }
                channels.insert(key, channel);
            }
        }
    }

    Ok((channels, malformed_channel_lines, saw_channel_line))
}

fn scan_notification_dump(
    output: &str,
    include_disabled: bool,
) -> Result<AndroidNotificationChannelScan, AppError> {
    let (channels, malformed_channel_lines, _) = parse_notification_dump(output)?;
    let mut scan = AndroidNotificationChannelScan::default();
    scan.skipped.unknown = malformed_channel_lines;
    for channel in channels.into_values() {
        let Some(importance) = channel.importance else {
            scan.skipped.unknown = scan.skipped.unknown.saturating_add(1);
            continue;
        };
        if channel.deleted {
            scan.skipped.deleted = scan.skipped.deleted.saturating_add(1);
            continue;
        }
        let enabled = importance != 0;
        if !enabled && !include_disabled {
            scan.skipped.disabled = scan.skipped.disabled.saturating_add(1);
            continue;
        }
        if channel.app_notifications_blocked {
            scan.skipped.app_notifications_blocked =
                scan.skipped.app_notifications_blocked.saturating_add(1);
            continue;
        }
        let judgement = classify_android_notification_channel(
            &channel.package_name,
            &channel.channel_id,
            &channel.name,
            None,
            channel.foreground_service,
        );
        if !judgement.marketing_candidate {
            if enabled {
                scan.skipped.not_marketing = scan.skipped.not_marketing.saturating_add(1);
            } else {
                scan.skipped.disabled = scan.skipped.disabled.saturating_add(1);
            }
        } else if judgement.scan_excluded {
            scan.skipped.service_or_system = scan.skipped.service_or_system.saturating_add(1);
        } else if judgement.protected {
            scan.skipped.protected = scan.skipped.protected.saturating_add(1);
        } else if judgement.foreground_service {
            scan.skipped.foreground_service = scan.skipped.foreground_service.saturating_add(1);
        } else if is_truncated_channel_id(&channel.channel_id) {
            scan.skipped.truncated_id = scan.skipped.truncated_id.saturating_add(1);
        } else if channel.system_locked {
            scan.skipped.system_locked = scan.skipped.system_locked.saturating_add(1);
        } else {
            scan.candidates.push(AndroidNotificationChannelCandidate {
                package_name: channel.package_name,
                channel_id: channel.channel_id,
                name: channel.name,
                enabled,
                default_selected: false,
            });
        }
    }
    scan.candidates.sort_by(|left, right| {
        left.package_name
            .cmp(&right.package_name)
            .then_with(|| left.channel_id.cmp(&right.channel_id))
    });
    Ok(scan)
}

fn parse_app_settings(line: &str) -> Option<(String, Option<u32>)> {
    let rest = line.trim_start().strip_prefix("AppSettings: ")?;
    let package_name = rest.split_whitespace().next()?.trim();
    if !is_android_package_name(package_name) {
        return None;
    }
    let uid = rest
        .split_once('(')
        .and_then(|(_, suffix)| suffix.split_once(')'))
        .and_then(|(value, _)| value.parse::<u32>().ok());
    Some((package_name.to_owned(), uid))
}

fn parse_channel_line(line: &str, package_name: &str, app_blocked: bool) -> Option<RawChannel> {
    let start = line.find("NotificationChannel{")?;
    let line = &line[start..];
    let channel_id = value_between(line, "mId='", "', mName=")?.trim();
    let name = value_between(line, "mName=", ", mDescription=")?.trim();
    let importance = value_between(line, ", mImportance=", ", mDeleted=")?
        .trim()
        .parse::<i32>()
        .ok();
    let deleted_value = value_between(line, ", mDeleted=", ",")
        .or_else(|| value_between(line, ", mDeleted=", "}"))?
        .trim();
    let deleted = match deleted_value {
        "true" => true,
        "false" => false,
        _ => return None,
    };
    if channel_id.is_empty()
        || channel_id.len() > 512
        || name.is_empty()
        || name.len() > 1024
        || channel_id.chars().any(char::is_control)
        || name.chars().any(char::is_control)
    {
        return None;
    }
    Some(RawChannel {
        package_name: package_name.to_owned(),
        channel_id: channel_id.to_owned(),
        name: name.to_owned(),
        importance,
        deleted,
        app_notifications_blocked: app_blocked,
        system_locked: false,
        foreground_service: false,
    })
}

fn value_between<'a>(value: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let value = value.get(value.find(start)? + start.len()..)?;
    value.get(..value.find(end)?)
}

fn is_truncated_channel_id(value: &str) -> bool {
    value.ends_with("...") || value.ends_with('…')
}

fn is_android_package_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 255
        && value.split('.').count() >= 2
        && value.split('.').all(|segment| {
            !segment.is_empty()
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })
}

#[cfg(test)]
mod tests {
    use super::{appops_cleanup_action, scan_notification_dump, AppOpsCleanupAction};

    #[test]
    fn notification_channel_cleanup_only_restores_default_to_allow() {
        assert_eq!(
            appops_cleanup_action("default", Some("allow")),
            AppOpsCleanupAction::RestoreDefault
        );
        assert_eq!(
            appops_cleanup_action("default", Some("default")),
            AppOpsCleanupAction::NoChange
        );
        assert_eq!(
            appops_cleanup_action("allow", Some("allow")),
            AppOpsCleanupAction::NoChange
        );
        assert_eq!(
            appops_cleanup_action("foreground", Some("foreground")),
            AppOpsCleanupAction::NoChange
        );
        assert_eq!(
            appops_cleanup_action("allow", Some("default")),
            AppOpsCleanupAction::UnexpectedChange
        );
        assert_eq!(
            appops_cleanup_action("foreground", Some("allow")),
            AppOpsCleanupAction::UnexpectedChange
        );
        assert_eq!(
            appops_cleanup_action("default", None),
            AppOpsCleanupAction::Unknown
        );
    }

    #[test]
    fn management_scan_includes_eligible_disabled_channels_but_cli_scan_does_not() {
        let dump = concat!(
            "PackagePreferences:\n",
            "  AppSettings: com.example.app (10000) importance=DEFAULT\n",
            "    NotificationChannel{mId='offers', mName=优惠活动, mDescription=, mImportance=3, mDeleted=false}\n",
            "    NotificationChannel{mId='offers_disabled', mName=优惠促销, mDescription=, mImportance=0, mDeleted=false}\n",
        );

        let cli_scan = scan_notification_dump(dump, false).unwrap();
        assert_eq!(cli_scan.candidates.len(), 1);
        assert!(cli_scan.candidates[0].enabled);

        let management_scan = scan_notification_dump(dump, true).unwrap();
        assert_eq!(management_scan.candidates.len(), 2);
        assert!(management_scan
            .candidates
            .iter()
            .any(|candidate| { candidate.channel_id == "offers_disabled" && !candidate.enabled }));
    }
}
