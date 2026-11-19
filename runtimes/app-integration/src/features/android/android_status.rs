use app_core::android_adaptation::normalize_brand_family;
use app_core::android_backup::AndroidBackupAvailability;
use app_core::android_cleanup::{
    AndroidCleanupComponent, AndroidCleanupComponentKind, AndroidObservedState,
};
use app_core::android_device::{AndroidConnectionState, AndroidDeviceInfo};
use app_core::android_diagnostics::{AndroidDeviceLockState, AndroidInputInjectionStatus};
use app_core::android_notification_channels::AndroidNotificationChannelScan;
use app_core::android_quickapps::AndroidQuickAppServiceState;
use app_core::android_recipe::{
    select_android_recipe, AndroidBuildMatch, AndroidRecipeImplementationStatus,
    AndroidRecipeMatchKind,
};
use app_core::android_status::{
    AndroidStatusBuildMatch, AndroidStatusComponent, AndroidStatusComponentKind,
    AndroidStatusComponentState, AndroidStatusConnectionState, AndroidStatusLockState,
    AndroidStatusNotificationChannels, AndroidStatusQuickAppService,
    AndroidStatusRecipeImplementation, AndroidStatusRecipeMatch, AndroidStatusRecipeSummary,
    AndroidStatusScreenSize, AndroidStatusSnapshot, AndroidStatusUnavailableSection,
    AndroidStatusUnconfirmedField,
};
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;

use crate::{
    AndroidBackupProvider, AndroidCleanupScanner, AndroidDeviceSession, AndroidDiagnosticsProvider,
    AndroidNotificationChannelScanner, AndroidQuickAppServiceProvider,
    AndroidRecipeCatalogProvider,
};

const MAX_DEVICE_TEXT_BYTES: usize = 256;

#[derive(Clone, Copy, Debug, Default)]
pub struct AndroidStatusSnapshotProvider;

impl AndroidStatusSnapshotProvider {
    /// Collects a read-only, bounded status summary for the explicitly selected device.
    ///
    /// Section-level failures are represented by `None` plus a safe section name. Raw command
    /// output, notification details, serials, package names and accessibility-tree content are
    /// never copied into the returned DTO. The cancellation token must be the same shared token
    /// used to create the session so it can also interrupt an in-flight ADB command.
    pub fn collect(
        &self,
        session: &AndroidDeviceSession,
        selected_device: &AndroidDeviceInfo,
        cancellation: &CancellationToken,
    ) -> Result<AndroidStatusSnapshot, AppError> {
        ensure_not_cancelled(cancellation)?;
        if selected_device.connection_state != AndroidConnectionState::Device
            || selected_device.serial.is_empty()
            || selected_device.serial != session.serial()
        {
            return Err(AppError::new(
                "Android 状态摘要必须绑定当前明确选择且已连接的设备。",
            ));
        }

        let device = match read_device_properties(session, selected_device, cancellation) {
            Ok(device) => device,
            Err(_) if cancellation.is_cancelled() => return Err(cancelled()),
            Err(_) => {
                return Err(AppError::new(
                    "无法安全读取 Android 设备摘要；未返回部分设备数据。",
                ));
            }
        };

        ensure_not_cancelled(cancellation)?;
        let input_blocked = if normalize_brand_family(&device.brand) == Some("xiaomi") {
            match AndroidDiagnosticsProvider.inspect_xiaomi_input_injection(session, cancellation) {
                Ok(AndroidInputInjectionStatus::Blocked) => Some(true),
                Ok(AndroidInputInjectionStatus::NoDenialObserved) => Some(false),
                Ok(
                    AndroidInputInjectionStatus::NotApplicable
                    | AndroidInputInjectionStatus::Unknown,
                ) => None,
                Err(_error) if cancellation.is_cancelled() => return Err(cancelled()),
                Err(_) => None,
            }
        } else {
            Some(false)
        };

        let cleanup_scanner = AndroidCleanupScanner;
        let components = match cleanup_scanner.scan_components(session, cancellation) {
            Ok(items) => Some(items.iter().map(status_component).collect()),
            Err(_error) if cancellation.is_cancelled() => return Err(cancelled()),
            Err(_) => None,
        };

        ensure_not_cancelled(cancellation)?;
        let quick_app_service = match AndroidQuickAppServiceProvider.inspect(session) {
            Ok(state) => Some(status_quick_app(state)),
            Err(_error) if cancellation.is_cancelled() => return Err(cancelled()),
            Err(_) => None,
        };

        ensure_not_cancelled(cancellation)?;
        let channel_scan = match AndroidNotificationChannelScanner.scan(session, cancellation) {
            Ok(scan) => Some(scan),
            Err(_error) if cancellation.is_cancelled() => return Err(cancelled()),
            Err(_) => None,
        };

        ensure_not_cancelled(cancellation)?;
        let (recipe, recipe_unavailable) = recipe_summary(&device);

        let screen = match session.with_exclusive(|session| {
            ensure_not_cancelled(cancellation)?;
            session.read_screen_size_locked()
        }) {
            Ok(size) => Some(AndroidStatusScreenSize {
                width: size.width,
                height: size.height,
            }),
            Err(_error) if cancellation.is_cancelled() => return Err(cancelled()),
            Err(_) => None,
        };

        let lock_state = match AndroidDiagnosticsProvider.inspect_lock_state(session, cancellation)
        {
            Ok(AndroidDeviceLockState::Locked) => AndroidStatusLockState::Locked,
            Ok(AndroidDeviceLockState::Unlocked) => AndroidStatusLockState::Unlocked,
            Ok(AndroidDeviceLockState::Unknown) => AndroidStatusLockState::Unknown,
            Err(_error) if cancellation.is_cancelled() => return Err(cancelled()),
            Err(_) => AndroidStatusLockState::Unknown,
        };

        let stay_on_while_plugged_in = match AndroidDiagnosticsProvider
            .inspect_stay_on_while_plugged_in(session, cancellation)
        {
            Ok(value) => value,
            Err(_error) if cancellation.is_cancelled() => return Err(cancelled()),
            Err(_) => None,
        };
        let developer_options_enabled = match AndroidDiagnosticsProvider
            .inspect_developer_options_enabled(session, cancellation)
        {
            Ok(value) => value,
            Err(_error) if cancellation.is_cancelled() => return Err(cancelled()),
            Err(_) => None,
        };

        ensure_not_cancelled(cancellation)?;
        let backup_availability = match AndroidBackupProvider::new().latest_for_device_model_status(
            session,
            Some(&device.model),
            cancellation,
        ) {
            Ok(availability) => availability,
            Err(_error) if cancellation.is_cancelled() => return Err(cancelled()),
            Err(_) => AndroidBackupAvailability::Unknown,
        };

        let notification_channels = channel_scan.as_ref().map(status_channels);
        let mut unavailable_sections = Vec::with_capacity(8);
        if components.is_none() {
            unavailable_sections.push(AndroidStatusUnavailableSection::Components);
        }
        if quick_app_service.is_none() {
            unavailable_sections.push(AndroidStatusUnavailableSection::QuickAppService);
        }
        if notification_channels.is_none() {
            unavailable_sections.push(AndroidStatusUnavailableSection::NotificationChannels);
        }
        if screen.is_none() {
            unavailable_sections.push(AndroidStatusUnavailableSection::Screen);
        }
        if recipe_unavailable {
            unavailable_sections.push(AndroidStatusUnavailableSection::Recipe);
        }
        if stay_on_while_plugged_in.is_none() {
            unavailable_sections.push(AndroidStatusUnavailableSection::StayAwake);
        }
        if developer_options_enabled.is_none() {
            unavailable_sections.push(AndroidStatusUnavailableSection::DeveloperOptions);
        }
        if backup_availability == AndroidBackupAvailability::Unknown {
            unavailable_sections.push(AndroidStatusUnavailableSection::BackupAvailability);
        }
        let fold_open_likely = screen.map(AndroidStatusScreenSize::fold_open_likely);
        let unconfirmed_fields = if input_blocked.is_none() {
            vec![AndroidStatusUnconfirmedField::InputBlocked]
        } else {
            Vec::new()
        };

        let snapshot = AndroidStatusSnapshot {
            schema_version: app_core::android_status::ANDROID_STATUS_SCHEMA_VERSION,
            brand: device.brand,
            model: device.model,
            android_release: device.android_release,
            connection_state: AndroidStatusConnectionState::Device,
            recipe,
            components,
            quick_app_service,
            notification_channels,
            screen,
            fold_open_likely,
            lock_state,
            stay_on_while_plugged_in,
            developer_options_enabled,
            backup_availability,
            input_blocked,
            unavailable_sections,
            unconfirmed_fields,
        };
        snapshot
            .validate()
            .map_err(|_| AppError::new("Android 状态摘要超出受限 JSON 格式；未返回部分数据。"))?;
        Ok(snapshot)
    }
}

fn read_device_properties(
    session: &AndroidDeviceSession,
    selected_device: &AndroidDeviceInfo,
    cancellation: &CancellationToken,
) -> Result<AndroidDeviceInfo, AppError> {
    session.with_exclusive(|session| {
        ensure_not_cancelled(cancellation)?;
        let brand = read_property(session, "ro.product.brand", cancellation)?
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| selected_device.brand.clone());
        let model = read_property(session, "ro.product.model", cancellation)?
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| selected_device.model.clone());
        if model.trim().is_empty() {
            return Err(AppError::new("无法读取 Android 型号；未生成状态摘要。"));
        }

        let android_release = read_first_property(
            session,
            &[
                "ro.build.version.release",
                "ro.build.version.release_or_codename",
                "ro.system.build.version.release",
                "ro.product.build.version.release",
            ],
            cancellation,
        )?
        .unwrap_or_else(|| selected_device.android_release.clone());
        let build = read_first_property(
            session,
            &["ro.build.display.id", "ro.build.id"],
            cancellation,
        )?
        .unwrap_or_else(|| selected_device.build.clone());
        let vendor_os_version = read_first_property(
            session,
            &[
                "ro.build.version.opporom",
                "ro.miui.ui.version.name",
                "ro.vivo.os.version",
                "ro.build.version.incremental",
            ],
            cancellation,
        )?
        .unwrap_or_else(|| selected_device.vendor_os_version.clone());

        Ok(AndroidDeviceInfo {
            serial: String::new(),
            brand: bounded_device_text(brand, 64, "品牌")?,
            model: bounded_device_text(model, 128, "型号")?,
            android_release: bounded_device_text(android_release, 64, "Android 版本")?,
            build: bounded_device_text(build, MAX_DEVICE_TEXT_BYTES, "系统版本")?,
            vendor_os_version: bounded_device_text(
                vendor_os_version,
                MAX_DEVICE_TEXT_BYTES,
                "厂商系统版本",
            )?,
            connection_state: AndroidConnectionState::Device,
        })
    })
}

fn read_first_property(
    session: &AndroidDeviceSession,
    properties: &[&str],
    cancellation: &CancellationToken,
) -> Result<Option<String>, AppError> {
    for property in properties {
        ensure_not_cancelled(cancellation)?;
        if let Some(value) =
            read_property(session, property, cancellation)?.filter(|value| !value.is_empty())
        {
            return Ok(Some(value));
        }
    }
    Ok(None)
}

fn read_property(
    session: &AndroidDeviceSession,
    property: &str,
    cancellation: &CancellationToken,
) -> Result<Option<String>, AppError> {
    const ALLOWED_PROPERTIES: &[&str] = &[
        "ro.product.brand",
        "ro.product.model",
        "ro.build.version.release",
        "ro.build.version.release_or_codename",
        "ro.system.build.version.release",
        "ro.product.build.version.release",
        "ro.build.display.id",
        "ro.build.id",
        "ro.build.version.opporom",
        "ro.miui.ui.version.name",
        "ro.vivo.os.version",
        "ro.build.version.incremental",
    ];
    if !ALLOWED_PROPERTIES.contains(&property) {
        return Err(AppError::new("Android 状态属性不在固定读取清单中。"));
    }
    ensure_not_cancelled(cancellation)?;
    let output = session.run_shell_locked(&["getprop", property])?;
    if output.cancelled || cancellation.is_cancelled() {
        return Err(cancelled());
    }
    if output.timed_out || output.exit_code != Some(0) || output.stdout_truncated {
        return Ok(None);
    }
    let value = output.stdout.trim();
    if value.len() > MAX_DEVICE_TEXT_BYTES || value.chars().any(char::is_control) {
        return Ok(None);
    }
    Ok(Some(value.to_owned()))
}

fn bounded_device_text(value: String, max_bytes: usize, label: &str) -> Result<String, AppError> {
    if value.len() > max_bytes || value.chars().any(char::is_control) {
        return Err(AppError::new(format!(
            "Android {label}字段超出受限状态摘要格式。"
        )));
    }
    Ok(value)
}

fn status_component(component: &AndroidCleanupComponent) -> AndroidStatusComponent {
    AndroidStatusComponent {
        display_name: component.display_name.clone(),
        kind: match component.kind {
            AndroidCleanupComponentKind::SystemAds => AndroidStatusComponentKind::SystemAds,
            AndroidCleanupComponentKind::QuickApp => AndroidStatusComponentKind::QuickApp,
        },
        state: match component.state {
            AndroidObservedState::Enabled => AndroidStatusComponentState::Enabled,
            AndroidObservedState::Suspended => AndroidStatusComponentState::Suspended,
            AndroidObservedState::Disabled => AndroidStatusComponentState::Disabled,
            AndroidObservedState::Unknown => AndroidStatusComponentState::Unknown,
        },
        running: component.running,
        suspension_supported: component.suspension_supported,
    }
}

fn status_quick_app(state: AndroidQuickAppServiceState) -> AndroidStatusQuickAppService {
    match state {
        AndroidQuickAppServiceState::Enabled => AndroidStatusQuickAppService::Enabled,
        AndroidQuickAppServiceState::Disabled => AndroidStatusQuickAppService::Disabled,
        AndroidQuickAppServiceState::ComponentNotInstalled => {
            AndroidStatusQuickAppService::ComponentNotInstalled
        }
        AndroidQuickAppServiceState::UnsupportedBrand => {
            AndroidStatusQuickAppService::UnsupportedBrand
        }
        AndroidQuickAppServiceState::Unknown => AndroidStatusQuickAppService::Unknown,
    }
}

fn status_channels(scan: &AndroidNotificationChannelScan) -> AndroidStatusNotificationChannels {
    AndroidStatusNotificationChannels {
        candidate_count: scan.candidates.len(),
        skipped: app_core::android_status::AndroidStatusChannelSkipCounts {
            disabled: scan.skipped.disabled,
            deleted: scan.skipped.deleted,
            app_notifications_blocked: scan.skipped.app_notifications_blocked,
            not_marketing: scan.skipped.not_marketing,
            service_or_system: scan.skipped.service_or_system,
            protected: scan.skipped.protected,
            system_locked: scan.skipped.system_locked,
            foreground_service: scan.skipped.foreground_service,
            truncated_id: scan.skipped.truncated_id,
            unknown: scan.skipped.unknown,
        },
    }
}

fn recipe_summary(device: &AndroidDeviceInfo) -> (AndroidStatusRecipeSummary, bool) {
    let catalog = match AndroidRecipeCatalogProvider.load() {
        Ok(catalog) => catalog,
        Err(_) => {
            return (
                AndroidStatusRecipeSummary {
                    match_kind: AndroidStatusRecipeMatch::Unsupported,
                    build_match: AndroidStatusBuildMatch::DeviceVersionUnavailable,
                    implementation: None,
                    source_step_count: 0,
                    mapped_action_count: 0,
                    safe_mode: true,
                },
                true,
            );
        }
    };
    let selection = select_android_recipe(device, &catalog);
    let (implementation, source_step_count, mapped_action_count) = selection
        .recipe
        .as_ref()
        .map(|recipe| {
            (
                Some(match recipe.implementation_status {
                    AndroidRecipeImplementationStatus::DiagnosticOnly => {
                        AndroidStatusRecipeImplementation::DiagnosticOnly
                    }
                    AndroidRecipeImplementationStatus::PartiallyMigrated => {
                        AndroidStatusRecipeImplementation::PartiallyMigrated
                    }
                    AndroidRecipeImplementationStatus::Executable => {
                        AndroidStatusRecipeImplementation::Executable
                    }
                }),
                recipe.source_steps.len(),
                recipe.actions.len(),
            )
        })
        .unwrap_or((None, 0, 0));
    (
        AndroidStatusRecipeSummary {
            match_kind: match selection.match_kind {
                AndroidRecipeMatchKind::ExactModel => AndroidStatusRecipeMatch::ExactModel,
                AndroidRecipeMatchKind::SameBrandFallback => {
                    AndroidStatusRecipeMatch::SameBrandFallback
                }
                AndroidRecipeMatchKind::Unsupported => AndroidStatusRecipeMatch::Unsupported,
            },
            build_match: match selection.build_match {
                AndroidBuildMatch::Unspecified => AndroidStatusBuildMatch::Unspecified,
                AndroidBuildMatch::Matched => AndroidStatusBuildMatch::Matched,
                AndroidBuildMatch::Mismatch => AndroidStatusBuildMatch::Mismatch,
                AndroidBuildMatch::DeviceVersionUnavailable => {
                    AndroidStatusBuildMatch::DeviceVersionUnavailable
                }
            },
            implementation,
            source_step_count,
            mapped_action_count,
            safe_mode: selection.safe_mode,
        },
        false,
    )
}

fn ensure_not_cancelled(cancellation: &CancellationToken) -> Result<(), AppError> {
    if cancellation.is_cancelled() {
        Err(cancelled())
    } else {
        Ok(())
    }
}

fn cancelled() -> AppError {
    AppError::new("Android 状态摘要已取消；未返回部分设备数据。")
}
