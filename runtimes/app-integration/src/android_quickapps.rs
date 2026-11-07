use app_core::android_backup::{android_device_identity_digest, AndroidBackupEntry};
use app_core::android_quickapps::{
    AndroidLegacyQuickAppSettingBackup, AndroidQuickAppHandlerRecognition,
    AndroidQuickAppServicePlan, AndroidQuickAppServiceResult, AndroidQuickAppServiceState,
    ANDROID_QUICKAPP_SERVICE_CONFIRMATION, ANDROID_QUICKAPP_SERVICE_SETTING_KEY,
};
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;

use super::{AndroidBackupProvider, AndroidDeviceSession};

const VIVO_QUICKAPP_PACKAGE: &str = "com.vivo.hybrid";
const MAX_HAP_HANDLER_OUTPUT_BYTES: usize = 64 * 1024;
const MAX_HAP_HANDLER_ITEMS: usize = 128;
const MAX_HAP_HANDLER_LINES: usize = MAX_HAP_HANDLER_ITEMS * 2 + 1;
const HAP_HANDLER_QUERY_ARGS: &[&str] = &[
    "pm",
    "query-activities",
    "--brief",
    "-a",
    "android.intent.action.VIEW",
    "-d",
    "hap://app/x",
];

#[derive(Clone, Copy, Debug, Default)]
pub struct AndroidQuickAppServiceProvider;

impl AndroidQuickAppServiceProvider {
    /// Checks the fixed upstream hap:// URI using only the bundled quick-app package allowlist.
    /// Raw resolver output is parsed in memory and is never returned, logged, or persisted.
    pub fn inspect_hap_handler(
        &self,
        session: &AndroidDeviceSession,
        allowed_quick_app_packages: &[String],
    ) -> AndroidQuickAppHandlerRecognition {
        let output =
            session.with_exclusive(|session| session.run_shell_locked(HAP_HANDLER_QUERY_ARGS));
        let Ok(output) = output else {
            return AndroidQuickAppHandlerRecognition::Unknown;
        };
        if output.cancelled
            || output.timed_out
            || output.exit_code != Some(0)
            || output.stdout_truncated
            || output.stdout.len() > MAX_HAP_HANDLER_OUTPUT_BYTES
        {
            return AndroidQuickAppHandlerRecognition::Unknown;
        }
        parse_hap_handler_output(&output.stdout, allowed_quick_app_packages)
    }

    pub fn inspect(
        &self,
        session: &AndroidDeviceSession,
    ) -> Result<AndroidQuickAppServiceState, AppError> {
        session.with_exclusive(read_service_state_locked)
    }

    /// Creates a preview for the upstream-supported Vivo/iQOO service-disable operation.
    pub fn plan_disable(
        &self,
        session: &AndroidDeviceSession,
        cancellation: &CancellationToken,
    ) -> Result<AndroidQuickAppServicePlan, AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 快应用操作已取消；未生成计划。"));
        }
        session.with_exclusive(|session| {
            if cancellation.is_cancelled() {
                return Err(AppError::new("Android 快应用操作已取消；未生成计划。"));
            }
            let state = read_service_state_locked(session)?;
            if cancellation.is_cancelled() {
                return Err(AppError::new("Android 快应用操作已取消；未生成计划。"));
            }
            let expected_enabled = state.enabled().ok_or_else(|| state_error(state))?;
            Ok(AndroidQuickAppServicePlan::for_disable(
                device_digest(session)?,
                expected_enabled,
            ))
        })
    }

    /// Restores only the original value recorded for this exact device and setting.
    pub fn plan_restore(
        &self,
        session: &AndroidDeviceSession,
        backup_id: &str,
        backups: &AndroidBackupProvider,
        cancellation: &CancellationToken,
    ) -> Result<AndroidQuickAppServicePlan, AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 快应用恢复已取消；未生成计划。"));
        }
        let manifest = backups.verify_device(session, backup_id, cancellation)?;
        let desired_enabled = manifest
            .entries
            .iter()
            .find_map(|entry| match entry {
                AndroidBackupEntry::QuickAppService {
                    setting_key,
                    enabled,
                } if setting_key == ANDROID_QUICKAPP_SERVICE_SETTING_KEY => Some(*enabled),
                _ => None,
            })
            .ok_or_else(|| AppError::new("指定备份没有 Vivo 快应用服务原值；未生成恢复计划。"))?;
        session.with_exclusive(|session| {
            let state = read_service_state_locked(session)?;
            let expected_enabled = state.enabled().ok_or_else(|| state_error(state))?;
            Ok(AndroidQuickAppServicePlan::for_restore(
                device_digest(session)?,
                expected_enabled,
                desired_enabled,
                manifest.backup_id,
            ))
        })
    }

    /// Restores a validated legacy value only when it was parsed for this exact session serial.
    pub fn plan_restore_legacy(
        &self,
        session: &AndroidDeviceSession,
        source: &AndroidLegacyQuickAppSettingBackup,
        cancellation: &CancellationToken,
    ) -> Result<AndroidQuickAppServicePlan, AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 快应用恢复已取消；未生成计划。"));
        }
        if !source.is_bound_to_serial(session.serial()) {
            return Err(AppError::new(
                "旧版快应用备份与当前设备不匹配；未生成恢复计划。",
            ));
        }
        session.with_exclusive(|session| {
            if cancellation.is_cancelled() {
                return Err(AppError::new("Android 快应用恢复已取消；未生成计划。"));
            }
            let state = read_service_state_locked(session)?;
            if cancellation.is_cancelled() {
                return Err(AppError::new("Android 快应用恢复已取消；未生成计划。"));
            }
            let expected_enabled = state.enabled().ok_or_else(|| state_error(state))?;
            Ok(AndroidQuickAppServicePlan::for_legacy_restore(
                device_digest(session)?,
                expected_enabled,
                source,
            ))
        })
    }

    /// Applies one immutable preview after exact user confirmation, saving the current value first.
    pub fn apply_plan(
        &self,
        session: &AndroidDeviceSession,
        plan: &AndroidQuickAppServicePlan,
        confirmation: &str,
        backups: &AndroidBackupProvider,
        cancellation: &CancellationToken,
    ) -> Result<AndroidQuickAppServiceResult, AppError> {
        if plan.requires_legacy_source() {
            return Err(AppError::new(
                "旧版快应用备份必须通过对应的恢复来源校验；未执行变更。",
            ));
        }
        if let Some(source_backup_id) = plan.source_backup_id() {
            let source = backups.verify_device(session, source_backup_id, cancellation)?;
            let source_enabled = source.entries.iter().find_map(|entry| match entry {
                AndroidBackupEntry::QuickAppService {
                    setting_key,
                    enabled,
                } if setting_key == ANDROID_QUICKAPP_SERVICE_SETTING_KEY => Some(*enabled),
                _ => None,
            });
            if source_enabled != Some(plan.desired_enabled()) {
                return Err(AppError::new(
                    "恢复备份与预览中的目标值不一致；请重新生成恢复计划。",
                ));
            }
        }
        self.apply_plan_after_source_validation(session, plan, confirmation, backups, cancellation)
    }

    /// Applies a legacy restore plan only with the exact validated source bytes used for preview.
    pub fn apply_legacy_plan(
        &self,
        session: &AndroidDeviceSession,
        plan: &AndroidQuickAppServicePlan,
        source: &AndroidLegacyQuickAppSettingBackup,
        confirmation: &str,
        backups: &AndroidBackupProvider,
        cancellation: &CancellationToken,
    ) -> Result<AndroidQuickAppServiceResult, AppError> {
        if plan.source_backup_id().is_some()
            || !plan.is_bound_to_legacy_source(source)
            || !source.is_bound_to_serial(session.serial())
        {
            return Err(AppError::new(
                "旧版快应用恢复来源与预览不一致；未执行变更。",
            ));
        }
        self.apply_plan_after_source_validation(session, plan, confirmation, backups, cancellation)
    }

    fn apply_plan_after_source_validation(
        &self,
        session: &AndroidDeviceSession,
        plan: &AndroidQuickAppServicePlan,
        confirmation: &str,
        backups: &AndroidBackupProvider,
        cancellation: &CancellationToken,
    ) -> Result<AndroidQuickAppServiceResult, AppError> {
        if cancellation.is_cancelled() {
            return Err(AppError::new("Android 快应用操作已取消；未执行变更。"));
        }
        if plan.requires_confirmation() && confirmation != ANDROID_QUICKAPP_SERVICE_CONFIRMATION {
            return Err(AppError::new("快应用服务变更尚未获得明确确认；未执行。"));
        }
        session.with_exclusive(|session| {
            if cancellation.is_cancelled() {
                return Err(AppError::new("Android 快应用操作已取消；未执行变更。"));
            }
            if !plan.is_bound_to(&device_digest(session)?) {
                return Err(AppError::new("设备与快应用预览不一致；未执行变更。"));
            }
            let state = read_service_state_locked(session)?;
            let current_enabled = state.enabled().ok_or_else(|| state_error(state))?;
            if current_enabled != plan.expected_enabled() {
                return Err(AppError::new(
                    "快应用服务状态已变化；请重新扫描并生成预览。",
                ));
            }
            if current_enabled == plan.desired_enabled() {
                return Ok(AndroidQuickAppServiceResult {
                    backup_id: None,
                    service_enabled: current_enabled,
                    force_stopped: None,
                });
            }

            let backup = backups.create_locked(
                session,
                vec![AndroidBackupEntry::QuickAppService {
                    setting_key: ANDROID_QUICKAPP_SERVICE_SETTING_KEY.to_owned(),
                    enabled: current_enabled,
                }],
            )?;
            let target = if plan.desired_enabled() { "1" } else { "0" };
            let write = session.run_shell_locked(&[
                "settings",
                "--user",
                "0",
                "put",
                "secure",
                ANDROID_QUICKAPP_SERVICE_SETTING_KEY,
                target,
            ])?;
            ensure_command_succeeded(&write, "写入 Vivo 快应用服务设置")?;
            let observed = read_service_state_locked(session)?
                .enabled()
                .ok_or_else(|| AppError::new("写入后无法读取快应用服务状态；备份已保留。"))?;
            if observed != plan.desired_enabled() {
                return Err(AppError::new("快应用服务状态复读不匹配；备份已保留。"));
            }

            let force_stopped = if plan.force_stop_required() {
                let output = session.run_shell_locked(&[
                    "am",
                    "force-stop",
                    "--user",
                    "0",
                    VIVO_QUICKAPP_PACKAGE,
                ]);
                Some(output.as_ref().is_ok_and(command_succeeded))
            } else {
                None
            };
            Ok(AndroidQuickAppServiceResult {
                backup_id: Some(backup.backup_id),
                service_enabled: observed,
                force_stopped,
            })
        })
    }
}

fn read_service_state_locked(
    session: &AndroidDeviceSession,
) -> Result<AndroidQuickAppServiceState, AppError> {
    let brand = run_read(session, &["getprop", "ro.product.brand"], "读取手机品牌")?;
    if !matches!(brand.trim().to_ascii_lowercase().as_str(), "vivo" | "iqoo") {
        return Ok(AndroidQuickAppServiceState::UnsupportedBrand);
    }
    let package = run_read(
        session,
        &["pm", "path", VIVO_QUICKAPP_PACKAGE],
        "检查 Vivo 快应用组件",
    )?;
    if !package
        .lines()
        .any(|line| line.trim().starts_with("package:"))
    {
        return Ok(AndroidQuickAppServiceState::ComponentNotInstalled);
    }
    let value = run_read(
        session,
        &[
            "settings",
            "--user",
            "0",
            "get",
            "secure",
            ANDROID_QUICKAPP_SERVICE_SETTING_KEY,
        ],
        "读取 Vivo 快应用服务状态",
    )?;
    Ok(match value.trim() {
        "1" => AndroidQuickAppServiceState::Enabled,
        "0" => AndroidQuickAppServiceState::Disabled,
        _ => AndroidQuickAppServiceState::Unknown,
    })
}

fn run_read(
    session: &AndroidDeviceSession,
    arguments: &[&str],
    stage: &str,
) -> Result<String, AppError> {
    let output = session.run_shell_locked(arguments)?;
    ensure_command_succeeded(&output, stage)?;
    if output.stdout_truncated {
        return Err(AppError::new("手机返回数据被截断；未执行后续动作。"));
    }
    Ok(output.stdout)
}

fn ensure_command_succeeded(
    output: &super::AndroidAdbCommandOutput,
    stage: &str,
) -> Result<(), AppError> {
    if output.cancelled {
        return Err(
            AppError::new("Android 快应用操作已取消；备份如已创建会保留。").at_stage(stage),
        );
    }
    if output.timed_out {
        return Err(AppError::new("Android 手机响应超时；未确认变更。").at_stage(stage));
    }
    if output.exit_code != Some(0) {
        return Err(AppError::new("Android 命令失败；未确认变更。").at_stage(stage));
    }
    Ok(())
}

fn command_succeeded(output: &super::AndroidAdbCommandOutput) -> bool {
    !output.cancelled && !output.timed_out && output.exit_code == Some(0)
}

fn device_digest(session: &AndroidDeviceSession) -> Result<String, AppError> {
    android_device_identity_digest(session.serial()).map_err(AppError::new)
}

fn state_error(state: AndroidQuickAppServiceState) -> AppError {
    AppError::new(format!(
        "{}；仅 Vivo/iQOO 且开关值可识别时允许操作。",
        state.label()
    ))
}

fn parse_hap_handler_output(
    output: &str,
    allowed_quick_app_packages: &[String],
) -> AndroidQuickAppHandlerRecognition {
    let output = output
        .strip_suffix("\r\n")
        .or_else(|| output.strip_suffix('\n'))
        .unwrap_or(output);
    if output == "No activities found" {
        return AndroidQuickAppHandlerRecognition::NotRecognized;
    }
    if output.is_empty() || output.ends_with('\n') || output.ends_with('\r') {
        return AndroidQuickAppHandlerRecognition::Unknown;
    }
    let line_count = output.lines().count();
    if line_count > MAX_HAP_HANDLER_LINES {
        return AndroidQuickAppHandlerRecognition::Unknown;
    }
    let mut lines = output.lines().map(str::trim);
    let Some(declared_count) = lines.next().and_then(parse_hap_handler_count) else {
        return AndroidQuickAppHandlerRecognition::Unknown;
    };
    if declared_count == 0 || declared_count > MAX_HAP_HANDLER_ITEMS {
        return AndroidQuickAppHandlerRecognition::Unknown;
    }
    let mut recognized = false;
    for index in 0..declared_count {
        let Some(activity_header) = lines.next() else {
            return AndroidQuickAppHandlerRecognition::Unknown;
        };
        if activity_header != format!("Activity #{index}:") {
            return AndroidQuickAppHandlerRecognition::Unknown;
        }
        let Some(component) = lines.next() else {
            return AndroidQuickAppHandlerRecognition::Unknown;
        };
        let Some((package_name, activity_name)) = component.split_once('/') else {
            return AndroidQuickAppHandlerRecognition::Unknown;
        };
        if package_name.contains('/')
            || activity_name.contains('/')
            || !is_hap_package_name(package_name)
            || !is_hap_activity_name(activity_name)
        {
            return AndroidQuickAppHandlerRecognition::Unknown;
        }
        if allowed_quick_app_packages
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(package_name))
        {
            recognized = true;
        }
    }
    if lines.next().is_some() {
        return AndroidQuickAppHandlerRecognition::Unknown;
    }
    if recognized {
        AndroidQuickAppHandlerRecognition::Recognized
    } else {
        AndroidQuickAppHandlerRecognition::NotRecognized
    }
}

fn parse_hap_handler_count(header: &str) -> Option<usize> {
    header
        .strip_suffix(" activities found:")
        .or_else(|| header.strip_suffix(" activity found:"))?
        .parse()
        .ok()
}

fn is_hap_package_name(value: &str) -> bool {
    value.len() <= 255
        && value.split('.').count() >= 2
        && value.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })
}

fn is_hap_activity_name(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value.len() <= 512
        && !value.contains("..")
        && !value.ends_with('.')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'$'))
}
