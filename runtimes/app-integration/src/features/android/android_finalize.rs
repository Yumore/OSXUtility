use app_core::android_backup::{
    android_device_identity_digest, AndroidBackupEntry, AndroidBackupGlobalSetting,
};
use app_core::android_finalize::{
    AndroidDeveloperShutdownPlan, AndroidDeveloperShutdownResult, AndroidFinalizeInspection,
    AndroidFinishPlan, AndroidFinishResult, AndroidStayAwakeRestorePlan,
    AndroidStayAwakeRestoreResult, AndroidUsbDebuggingShutdownState, ANDROID_DEV_OFF_CONFIRMATION,
    ANDROID_FINISH_CONFIRMATION, ANDROID_STAY_AWAKE_RESTORE_CONFIRMATION,
};
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;

const GLOBAL_SETTINGS: &[&str] = &[
    "stay_on_while_plugged_in",
    "development_settings_enabled",
    "adb_enabled",
    "adb_wifi_enabled",
];

#[derive(Clone, Copy, Debug, Default)]
pub struct AndroidFinalizeProvider;

impl AndroidFinalizeProvider {
    /// Reads finalization-related global settings. This method never changes device state.
    pub fn inspect(
        &self,
        session: &super::AndroidDeviceSession,
    ) -> Result<AndroidFinalizeInspection, AppError> {
        session.with_exclusive(|session| {
            Ok(AndroidFinalizeInspection {
                stay_on_while_plugged_in: read_stay_on(session)?,
                development_options_enabled: read_boolean_setting(
                    session,
                    "development_settings_enabled",
                )?,
                usb_debugging_enabled: read_boolean_setting(session, "adb_enabled")?,
                wireless_debugging_enabled: read_boolean_setting(session, "adb_wifi_enabled")?,
            })
        })
    }

    /// Creates a device-bound plan to restore only the backed-up stay-awake setting.
    pub fn plan_stay_awake_restore(
        &self,
        session: &super::AndroidDeviceSession,
        backup_id: &str,
        backups: &super::AndroidBackupProvider,
        cancellation: &CancellationToken,
    ) -> Result<AndroidStayAwakeRestorePlan, AppError> {
        let manifest = backups.verify_device(session, backup_id, cancellation)?;
        let desired_stay_on = manifest
            .entries
            .iter()
            .find_map(|entry| match entry {
                AndroidBackupEntry::GlobalSetting {
                    key: AndroidBackupGlobalSetting::StayOnWhilePluggedIn,
                    value,
                } => Some(*value),
                _ => None,
            })
            .ok_or_else(|| {
                AppError::new(
                    "所选备份未保存插电常亮原值；拒绝按默认值恢复，请选择包含该设置的同设备备份。",
                )
            })?;
        let current = session.with_exclusive(|session| {
            ensure_not_cancelled(cancellation)?;
            read_stay_on(session)?
                .ok_or_else(|| AppError::new("当前插电常亮设置无法确认；未生成恢复计划。"))
        })?;
        let identity = android_device_identity_digest(session.serial())
            .map_err(|message| AppError::new(message))?;
        Ok(AndroidStayAwakeRestorePlan::new(
            identity,
            manifest.backup_id,
            current,
            desired_stay_on,
        ))
    }

    /// Restores only the fixed stay-awake setting, preserving the pre-change value for rollback.
    /// This method intentionally does not send HOME or perform any other device action.
    pub fn apply_stay_awake_restore(
        &self,
        session: &super::AndroidDeviceSession,
        plan: &AndroidStayAwakeRestorePlan,
        confirmation: &str,
        backups: &super::AndroidBackupProvider,
        cancellation: &CancellationToken,
    ) -> Result<AndroidStayAwakeRestoreResult, AppError> {
        if confirmation != ANDROID_STAY_AWAKE_RESTORE_CONFIRMATION {
            return Err(AppError::new("插电常亮恢复尚未获得精确确认；未执行。"));
        }
        ensure_not_cancelled(cancellation)?;
        let manifest = backups.verify_device(session, plan.source_backup_id(), cancellation)?;
        let backup_value = manifest.entries.iter().find_map(|entry| match entry {
            AndroidBackupEntry::GlobalSetting {
                key: AndroidBackupGlobalSetting::StayOnWhilePluggedIn,
                value,
            } => Some(*value),
            _ => None,
        });
        if backup_value != Some(plan.desired_stay_on()) {
            return Err(AppError::new(
                "来源备份中的插电常亮值与预览不一致；请重新生成恢复预览。",
            ));
        }

        session.with_exclusive(|session| {
            ensure_not_cancelled(cancellation)?;
            let identity = android_device_identity_digest(session.serial())
                .map_err(|message| AppError::new(message))?;
            if !plan.is_bound_to(&identity) {
                return Err(AppError::new("当前手机与恢复预览不一致；未执行。"));
            }
            let observed = read_stay_on(session)?.ok_or_else(|| {
                AppError::new("当前插电常亮设置无法确认；未执行恢复。")
            })?;
            if observed != plan.expected_stay_on() {
                return Err(AppError::new(
                    "插电常亮设置已变化；请重新检查并生成恢复预览。",
                ));
            }
            if observed == plan.desired_stay_on() {
                return Ok(AndroidStayAwakeRestoreResult {
                    pre_restore_backup_id: None,
                    restored_stay_on: observed,
                });
            }

            let rollback = backups.create_locked(session, Vec::new())?;
            let rollback_value = rollback.entries.iter().find_map(|entry| match entry {
                AndroidBackupEntry::GlobalSetting {
                    key: AndroidBackupGlobalSetting::StayOnWhilePluggedIn,
                    value,
                } => Some(*value),
                _ => None,
            });
            if rollback_value != Some(observed) {
                return Err(AppError::new(format!(
                    "执行前备份未能记录当前插电常亮值；未写入设置。备份 {} 已保留。",
                    rollback.backup_id
                )));
            }
            ensure_not_cancelled(cancellation)?;
            if write_stay_on(session, plan.desired_stay_on()).is_err() {
                let rolled_back = rollback_stay_on(session, observed);
                return Err(if rolled_back {
                    AppError::new(format!(
                        "恢复插电常亮失败；已复原执行前状态。执行前备份 {} 已保留。",
                        rollback.backup_id
                    ))
                } else {
                    AppError::new(format!(
                        "恢复结果不确定，且无法确认回滚；执行前备份 {} 已保留，请在手机上检查插电常亮设置。",
                        rollback.backup_id
                    ))
                });
            }
            let verification_failure = match read_stay_on(session) {
                Ok(Some(value)) if value == plan.desired_stay_on() => None,
                Ok(Some(_)) => Some("插电常亮复读与目标不匹配"),
                Ok(None) => Some("插电常亮复读状态无法确认"),
                Err(_) => Some("插电常亮复读失败或任务已取消"),
            };
            if let Some(reason) = verification_failure {
                let rolled_back = rollback_stay_on(session, observed);
                return Err(if rolled_back {
                    AppError::new(format!(
                        "{reason}；已复原执行前状态。执行前备份 {} 已保留。",
                        rollback.backup_id,
                    ))
                } else {
                    AppError::new(format!(
                        "{reason}且回滚未能确认；执行前备份 {} 已保留，请在手机上检查。",
                        rollback.backup_id,
                    ))
                });
            }

            Ok(AndroidStayAwakeRestoreResult {
                pre_restore_backup_id: Some(rollback.backup_id),
                restored_stay_on: plan.desired_stay_on(),
            })
        })
    }

    /// Creates a device-bound finish plan from an explicitly selected same-device backup.
    pub fn plan_finish(
        &self,
        session: &super::AndroidDeviceSession,
        backup_id: &str,
        backups: &super::AndroidBackupProvider,
        cancellation: &CancellationToken,
    ) -> Result<AndroidFinishPlan, AppError> {
        let manifest = backups.verify_device(session, backup_id, cancellation)?;
        let desired_stay_on = manifest
            .entries
            .iter()
            .find_map(|entry| match entry {
                AndroidBackupEntry::GlobalSetting {
                    key: AndroidBackupGlobalSetting::StayOnWhilePluggedIn,
                    value,
                } => Some(*value),
                _ => None,
            })
            .ok_or_else(|| {
                AppError::new(
                    "所选旧备份未保存插电常亮原值；拒绝按默认值恢复，请选择包含该设置的新备份。",
                )
            })?;
        let current = session.with_exclusive(|session| {
            ensure_not_cancelled(cancellation)?;
            read_stay_on(session)?
                .ok_or_else(|| AppError::new("当前插电常亮设置无法确认；未生成收尾计划。"))
        })?;
        let identity = android_device_identity_digest(session.serial())
            .map_err(|message| AppError::new(message))?;
        Ok(AndroidFinishPlan::new(
            identity,
            manifest.backup_id,
            current,
            desired_stay_on,
        ))
    }

    /// Restores the selected backup value, verifies it, then sends the fixed HOME key event.
    pub fn apply_finish(
        &self,
        session: &super::AndroidDeviceSession,
        plan: &AndroidFinishPlan,
        confirmation: &str,
        backups: &super::AndroidBackupProvider,
        cancellation: &CancellationToken,
    ) -> Result<AndroidFinishResult, AppError> {
        if confirmation != ANDROID_FINISH_CONFIRMATION {
            return Err(AppError::new("Android 收尾操作尚未获得精确确认；未执行。"));
        }
        ensure_not_cancelled(cancellation)?;
        let manifest = backups.verify_device(session, plan.source_backup_id(), cancellation)?;
        let backup_value = manifest.entries.iter().find_map(|entry| match entry {
            AndroidBackupEntry::GlobalSetting {
                key: AndroidBackupGlobalSetting::StayOnWhilePluggedIn,
                value,
            } => Some(*value),
            _ => None,
        });
        if backup_value != Some(plan.desired_stay_on()) {
            return Err(AppError::new(
                "收尾备份中的插电常亮值与计划不一致；请重新生成计划。",
            ));
        }

        session.with_exclusive(|session| {
            ensure_not_cancelled(cancellation)?;
            let identity = android_device_identity_digest(session.serial())
                .map_err(|message| AppError::new(message))?;
            if !plan.is_bound_to(&identity) {
                return Err(AppError::new("当前手机与收尾预览不一致；未执行。"));
            }
            let observed = read_stay_on(session)?.ok_or_else(|| {
                AppError::new("当前插电常亮设置无法确认；未执行收尾。")
            })?;
            if observed != plan.expected_stay_on() {
                return Err(AppError::new(
                    "插电常亮设置已变化；请重新检查并生成收尾预览。",
                ));
            }

            let mut pre_finish_backup_id = None;
            if observed != plan.desired_stay_on() {
                let rollback = backups.create_locked(session, Vec::new())?;
                pre_finish_backup_id = Some(rollback.backup_id);
                if let Err(_write_error) = write_stay_on(session, plan.desired_stay_on()) {
                    let rolled_back = rollback_stay_on(session, observed);
                    return Err(if rolled_back {
                        AppError::new(format!(
                            "恢复插电常亮失败；已复原执行前状态。收尾前备份 {} 已保留。",
                            pre_finish_backup_id.as_deref().unwrap_or_default()
                        ))
                    } else {
                        AppError::new(format!(
                            "恢复插电常亮结果不确定，且无法确认回滚；收尾前备份 {} 已保留，请在手机上检查该设置。",
                            pre_finish_backup_id.as_deref().unwrap_or_default()
                        ))
                    });
                }
                let restored = read_stay_on(session).ok().flatten();
                if restored != Some(plan.desired_stay_on()) {
                    let rolled_back = rollback_stay_on(session, observed);
                    return Err(if rolled_back {
                        AppError::new(format!(
                            "插电常亮恢复复读不匹配；已复原执行前状态。收尾前备份 {} 已保留。",
                            pre_finish_backup_id.as_deref().unwrap_or_default()
                        ))
                    } else {
                        AppError::new(format!(
                            "插电常亮恢复复读不匹配且回滚未能确认；收尾前备份 {} 已保留，请在手机上检查。",
                            pre_finish_backup_id.as_deref().unwrap_or_default()
                        ))
                    });
                }
            }

            let home = session
                .run_shell_locked(&["input", "keyevent", "HOME"])
                .and_then(|output| ensure_process_succeeded(&output, "返回 Android 桌面"));
            if home.is_err() {
                return Err(AppError::new(match pre_finish_backup_id.as_deref() {
                    Some(backup_id) => format!(
                        "插电常亮已恢复并核验，但返回桌面未确认；收尾前备份 {backup_id} 已保留。"
                    ),
                    None => "插电常亮已为目标值且复核通过，但返回桌面未确认。".to_owned(),
                }));
            }
            let developer_options_enabled = read_boolean_setting(
                session,
                "development_settings_enabled",
            )
            .ok()
            .flatten();
            Ok(AndroidFinishResult {
                pre_finish_backup_id,
                restored_stay_on: plan.desired_stay_on(),
                home_event_sent: true,
                developer_options_enabled,
            })
        })
    }

    /// Creates a shutdown plan only when all three fixed Android settings can be read.
    pub fn plan_dev_off(
        &self,
        session: &super::AndroidDeviceSession,
        cancellation: &CancellationToken,
    ) -> Result<AndroidDeveloperShutdownPlan, AppError> {
        ensure_not_cancelled(cancellation)?;
        let state = self.inspect(session)?;
        let development = state
            .development_options_enabled
            .ok_or_else(|| AppError::new("无法确认开发者选项状态；未生成关闭计划。"))?;
        let usb = state
            .usb_debugging_enabled
            .ok_or_else(|| AppError::new("无法确认 USB 调试状态；未生成关闭计划。"))?;
        let wireless = state
            .wireless_debugging_enabled
            .ok_or_else(|| AppError::new("无法确认无线调试状态；未生成关闭计划。"))?;
        let identity = android_device_identity_digest(session.serial())
            .map_err(|message| AppError::new(message))?;
        Ok(AndroidDeveloperShutdownPlan::new(
            identity,
            development,
            usb,
            wireless,
        ))
    }

    /// Disables wireless debugging and developer options first, then USB debugging last.
    /// The final ADB write is inherently not guaranteed to be readable after transport shutdown.
    pub fn apply_dev_off(
        &self,
        session: &super::AndroidDeviceSession,
        plan: &AndroidDeveloperShutdownPlan,
        confirmation: &str,
        cancellation: &CancellationToken,
    ) -> Result<AndroidDeveloperShutdownResult, AppError> {
        if confirmation != ANDROID_DEV_OFF_CONFIRMATION {
            return Err(AppError::new(
                "关闭 Android 开发者选项需要精确确认；未执行。",
            ));
        }
        ensure_not_cancelled(cancellation)?;

        session.with_exclusive(|session| {
            ensure_not_cancelled(cancellation)?;
            let identity = android_device_identity_digest(session.serial())
                .map_err(|message| AppError::new(message))?;
            if !plan.is_bound_to(&identity) {
                return Err(AppError::new(
                    "当前手机与开发者选项关闭预览不一致；未执行。",
                ));
            }
            let current_wireless = read_required_boolean(session, "adb_wifi_enabled")?;
            let current_development =
                read_required_boolean(session, "development_settings_enabled")?;
            let current_usb = read_required_boolean(session, "adb_enabled")?;
            if current_wireless != plan.wireless_debugging_enabled()
                || current_development != plan.development_options_enabled()
                || current_usb != plan.usb_debugging_enabled()
            {
                return Err(AppError::new(
                    "开发者选项或调试状态已变化；请重新检查并生成计划。",
                ));
            }
            ensure_not_cancelled(cancellation)?;

            let wireless_debugging_disabled = if current_wireless {
                ensure_not_cancelled(cancellation)?;
                let write_result = write_boolean_setting(session, "adb_wifi_enabled", false);
                let verified = write_result.is_ok()
                    && read_boolean_setting(session, "adb_wifi_enabled")
                        .ok()
                        .flatten()
                        == Some(false);
                if !verified {
                    let rollback_ok = restore_boolean_setting(session, "adb_wifi_enabled", true);
                    return Err(if rollback_ok {
                        AppError::new("无线调试关闭未通过复读；已复原并确认执行前状态。")
                    } else {
                        AppError::new(
                            "无线调试关闭结果不确定，且回滚未确认；请在手机上检查调试设置。",
                        )
                    });
                }
                true
            } else {
                true
            };
            if current_development {
                if cancellation.is_cancelled() {
                    let rollback_ok = !current_wireless
                        || restore_boolean_setting(session, "adb_wifi_enabled", true);
                    return Err(if rollback_ok {
                        AppError::new("开发者选项关闭前任务已取消；无线调试已复原并确认。")
                    } else {
                        AppError::new(
                            "开发者选项关闭前任务已取消；无线调试回滚未确认，请在手机上检查。",
                        )
                    });
                }
                let write_result =
                    write_boolean_setting(session, "development_settings_enabled", false);
                let verified = write_result.is_ok()
                    && read_boolean_setting(session, "development_settings_enabled")
                        .ok()
                        .flatten()
                        == Some(false);
                if !verified {
                    let rollback_dev =
                        restore_boolean_setting(session, "development_settings_enabled", true);
                    let rollback_wireless = !current_wireless
                        || restore_boolean_setting(session, "adb_wifi_enabled", true);
                    let rollback_ok = rollback_dev && rollback_wireless;
                    return Err(if rollback_ok {
                        AppError::new("开发者选项关闭未通过复读；已复原并确认执行前设置。")
                    } else {
                        AppError::new(
                            "开发者选项关闭结果不确定，且回滚未全部确认；请在手机上检查设置。",
                        )
                    });
                }
            }
            let development_options_disabled = true;

            if cancellation.is_cancelled() {
                let rollback_ok =
                    rollback_dev_off_settings(session, current_development, current_wireless);
                return Err(if rollback_ok {
                    AppError::new("关闭 USB 调试前任务已取消；此前设置已复原并确认。")
                } else {
                    AppError::new(
                        "关闭 USB 调试前任务已取消；此前设置回滚未全部确认，请在手机上检查。",
                    )
                });
            }
            let usb_state = if current_usb {
                let _ = write_boolean_setting(session, "adb_enabled", false);
                match read_boolean_setting(session, "adb_enabled") {
                    Ok(Some(false)) => {
                        AndroidUsbDebuggingShutdownState::SettingReadBackDisabledAfterWrite
                    }
                    Ok(Some(true)) => AndroidUsbDebuggingShutdownState::StillEnabled,
                    Ok(None) | Err(_) => {
                        AndroidUsbDebuggingShutdownState::ConnectionUnavailableUnconfirmed
                    }
                }
            } else {
                AndroidUsbDebuggingShutdownState::AlreadyDisabledAtPreflight
            };

            Ok(AndroidDeveloperShutdownResult {
                wireless_debugging_disabled,
                development_options_disabled,
                usb_debugging_state: usb_state,
            })
        })
    }
}

fn read_stay_on(session: &super::AndroidDeviceSession) -> Result<Option<u8>, AppError> {
    Ok(read_setting(session, "stay_on_while_plugged_in")?
        .and_then(|value| value.parse::<u8>().ok())
        .filter(|value| *value <= 7))
}

fn read_boolean_setting(
    session: &super::AndroidDeviceSession,
    key: &str,
) -> Result<Option<bool>, AppError> {
    Ok(match read_setting(session, key)?.as_deref() {
        Some("0") => Some(false),
        Some("1") => Some(true),
        _ => None,
    })
}

fn read_required_boolean(
    session: &super::AndroidDeviceSession,
    key: &str,
) -> Result<bool, AppError> {
    read_boolean_setting(session, key)?
        .ok_or_else(|| AppError::new("Android 调试状态无法确认；已停止后续设置写入。"))
}

fn read_setting(
    session: &super::AndroidDeviceSession,
    key: &str,
) -> Result<Option<String>, AppError> {
    if !GLOBAL_SETTINGS.contains(&key) {
        return Err(AppError::new("Android 收尾读取项不在固定清单中。"));
    }
    let output = session.run_shell_locked(&["settings", "get", "global", key])?;
    if output.cancelled {
        return Err(AppError::new("Android 收尾操作已取消。"));
    }
    if output.timed_out || output.exit_code != Some(0) || output.stdout_truncated {
        return Ok(None);
    }
    let value = output.stdout.trim();
    if value.is_empty() || value == "null" {
        return Ok(None);
    }
    if value.len() > 16 || value.chars().any(char::is_control) {
        return Ok(None);
    }
    Ok(Some(value.to_owned()))
}

fn write_stay_on(session: &super::AndroidDeviceSession, value: u8) -> Result<(), AppError> {
    if value > 7 {
        return Err(AppError::new("插电常亮目标值无效；未写入设置。"));
    }
    let value = value.to_string();
    let output = session.run_shell_locked(&[
        "settings",
        "put",
        "global",
        "stay_on_while_plugged_in",
        &value,
    ])?;
    ensure_process_succeeded(&output, "恢复插电常亮设置")
}

fn rollback_stay_on(session: &super::AndroidDeviceSession, value: u8) -> bool {
    write_stay_on_for_recovery(session, value)
        && read_stay_on_for_recovery(session).ok().flatten() == Some(value)
}

fn read_stay_on_for_recovery(
    session: &super::AndroidDeviceSession,
) -> Result<Option<u8>, AppError> {
    let output = session.run_shell_locked_for_recovery(&[
        "settings",
        "get",
        "global",
        "stay_on_while_plugged_in",
    ])?;
    if output.timed_out || output.exit_code != Some(0) || output.stdout_truncated {
        return Ok(None);
    }
    Ok(output
        .stdout
        .trim()
        .parse::<u8>()
        .ok()
        .filter(|value| *value <= 7))
}

fn write_stay_on_for_recovery(session: &super::AndroidDeviceSession, value: u8) -> bool {
    if value > 7 {
        return false;
    }
    let value = value.to_string();
    session
        .run_shell_locked_for_recovery(&[
            "settings",
            "put",
            "global",
            "stay_on_while_plugged_in",
            &value,
        ])
        .is_ok_and(|output| ensure_process_succeeded(&output, "回滚插电常亮设置").is_ok())
}

fn write_boolean_setting(
    session: &super::AndroidDeviceSession,
    key: &str,
    value: bool,
) -> Result<(), AppError> {
    if !GLOBAL_SETTINGS.contains(&key) || key == "stay_on_while_plugged_in" {
        return Err(AppError::new("Android 收尾写入项不在固定布尔设置清单中。"));
    }
    let value = if value { "1" } else { "0" };
    let output = session.run_shell_locked(&["settings", "put", "global", key, value])?;
    ensure_process_succeeded(&output, "写入 Android 调试设置")
}

fn restore_boolean_setting(session: &super::AndroidDeviceSession, key: &str, value: bool) -> bool {
    write_boolean_setting(session, key, value).is_ok()
        && read_boolean_setting(session, key).ok().flatten() == Some(value)
}

fn rollback_dev_off_settings(
    session: &super::AndroidDeviceSession,
    development_was_enabled: bool,
    wireless_was_enabled: bool,
) -> bool {
    let restore_development = !development_was_enabled
        || restore_boolean_setting(session, "development_settings_enabled", true);
    let restore_wireless =
        !wireless_was_enabled || restore_boolean_setting(session, "adb_wifi_enabled", true);
    restore_development && restore_wireless
}

fn ensure_process_succeeded(
    output: &super::AndroidAdbCommandOutput,
    stage: &str,
) -> Result<(), AppError> {
    if output.cancelled {
        return Err(AppError::new("Android 收尾操作已取消；结果可能需要复核。"));
    }
    if output.timed_out {
        return Err(AppError::new(
            "Android 收尾命令响应超时；结果可能需要复核。",
        ));
    }
    if output.exit_code != Some(0) {
        return Err(AppError::new("Android 收尾命令失败；未报告设置已完成。").at_stage(stage));
    }
    Ok(())
}

fn ensure_not_cancelled(cancellation: &CancellationToken) -> Result<(), AppError> {
    if cancellation.is_cancelled() {
        Err(AppError::new("Android 收尾操作已取消；后续命令未执行。"))
    } else {
        Ok(())
    }
}
