use app_core::android_accessibility_service_summary::{
    parse_android_accessibility_service_summary, AndroidAccessibilityServiceSummary,
    MAX_ANDROID_ACCESSIBILITY_SERVICE_SETTING_BYTES,
};
use app_core::android_adaptation::normalize_brand_family;
use app_core::android_device::{AndroidConnectionState, AndroidDeviceInfo};
use app_core::android_diagnostics::{
    parse_android_device_lock_state, AndroidDeviceCheckSummary, AndroidDeviceLockState,
    AndroidInputInjectionStatus, AndroidUiCheckSummary, AndroidUiContentSummary,
    AndroidUiScanSummary, AndroidUiTextEntry, AndroidUiToggleEntry, MAX_ANDROID_UI_SCAN_PAGES,
};
use app_core::android_recipe::{
    select_android_recipe, AndroidBuildMatch, AndroidRecipeImplementationStatus,
    AndroidRecipeMatchKind,
};
use app_core::android_status::parse_stay_on_while_plugged_in;
use app_core::android_status::{
    AndroidStatusBuildMatch, AndroidStatusRecipeImplementation, AndroidStatusRecipeMatch,
    AndroidStatusScreenSize, AndroidStatusUnconfirmedField,
};
use app_core::android_ui_scan_failure_kind::AndroidUiScanFailureKind;
use app_core::android_window_identity::{
    parse_android_window_identity, AndroidWindowIdentitySnapshot, AndroidWindowOwnerObservation,
};
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use std::collections::HashSet;
use std::thread;
use std::time::{Duration, Instant};

use crate::android_ui_hierarchy::{AndroidScreenSize, AndroidUiHierarchy, AndroidUiNode};
use crate::{AndroidDeviceSession, AndroidRecipeCatalogProvider};

const MAX_DEVICE_TEXT_BYTES: usize = 256;
const MAX_UI_LIST_ITEMS: usize = 128;
const MAX_UI_LIST_TEXT_BYTES: usize = 20 * 1024;
const MAX_UI_LIST_TOGGLE_BYTES: usize = 12 * 1024;
const UI_SCAN_SWIPE_DURATION_MS: &str = "450";
const UI_SCAN_SETTLE_TIMEOUT: Duration = Duration::from_millis(350);
const ACCESSIBILITY_SETTINGS_PROBE_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_ACCESSIBILITY_SETTINGS_STDOUT_BYTES: usize =
    MAX_ANDROID_ACCESSIBILITY_SERVICE_SETTING_BYTES;
const MAX_ACCESSIBILITY_SETTINGS_STDERR_BYTES: usize = 4 * 1024;

#[derive(Clone, Copy, Debug, Default)]
pub struct AndroidDiagnosticsProvider;

impl AndroidDiagnosticsProvider {
    /// Reads global accessibility state for the explicitly selected serial.
    /// A single monotonic deadline covers the device lock wait and both settings commands.
    /// Service component names are validated but only their unique count is returned.
    pub fn inspect_accessibility_service_summary(
        &self,
        session: &AndroidDeviceSession,
        selected_serial: &str,
        cancellation: &CancellationToken,
    ) -> Result<AndroidAccessibilityServiceSummary, AppError> {
        if selected_serial.is_empty() || selected_serial != session.serial() {
            return Err(AppError::new(
                "Android 无障碍检查必须绑定当前明确选择的设备。",
            ));
        }
        let deadline = Instant::now() + ACCESSIBILITY_SETTINGS_PROBE_TIMEOUT;
        session.with_exclusive_until(deadline, |session| {
            ensure_not_cancelled(cancellation)?;
            let enabled_setting = read_accessibility_secure_setting(
                session,
                "accessibility_enabled",
                deadline,
                cancellation,
            )?;
            let services_setting = read_accessibility_secure_setting(
                session,
                "enabled_accessibility_services",
                deadline,
                cancellation,
            )?;
            let summary =
                parse_android_accessibility_service_summary(&enabled_setting, &services_setting)
                    .map_err(AppError::new)?;
            ensure_not_cancelled(cancellation)?;
            if Instant::now() >= deadline {
                return Err(AppError::new("Android 无障碍状态检查超过三秒；状态未知。"));
            }
            Ok(summary)
        })
    }

    /// Probes Xiaomi-family ADB input permission with Android's KEYCODE_UNKNOWN, which does not
    /// activate a user-facing key action. This reports only the explicit INJECT_EVENTS denial.
    pub fn inspect_xiaomi_input_injection(
        &self,
        session: &AndroidDeviceSession,
        cancellation: &CancellationToken,
    ) -> Result<AndroidInputInjectionStatus, AppError> {
        session.with_exclusive(|session| {
            ensure_not_cancelled(cancellation)?;
            let output = session.run_shell_locked(&["input", "keyevent", "0"])?;
            ensure_not_cancelled(cancellation)?;
            if output.timed_out
                || output.cancelled
                || output.exit_code.is_none()
                || output.stdout_truncated
                || output.stderr_truncated
                || output.stdout.len() > 64 * 1024
                || output.stderr.len() > 64 * 1024
            {
                return Ok(AndroidInputInjectionStatus::Unknown);
            }
            let combined = format!("{}\n{}", output.stdout, output.stderr);
            if combined.contains("INJECT_EVENTS") {
                Ok(AndroidInputInjectionStatus::Blocked)
            } else if output.exit_code == Some(0) {
                Ok(AndroidInputInjectionStatus::NoDenialObserved)
            } else {
                Ok(AndroidInputInjectionStatus::Unknown)
            }
        })
    }

    /// Reads an explicit tri-state keyguard signal for another bounded status DTO.
    /// Missing, conflicting, malformed, truncated, or unsupported OEM output remains Unknown.
    pub fn inspect_lock_state(
        &self,
        session: &AndroidDeviceSession,
        cancellation: &CancellationToken,
    ) -> Result<AndroidDeviceLockState, AppError> {
        session.with_exclusive(|session| read_lock_state(session, cancellation))
    }

    /// Reads the fixed global setting without exposing the raw Android command output.
    pub fn inspect_stay_on_while_plugged_in(
        &self,
        session: &AndroidDeviceSession,
        cancellation: &CancellationToken,
    ) -> Result<Option<u8>, AppError> {
        session.with_exclusive(|session| read_stay_on_while_plugged_in(session, cancellation))
    }

    /// Reads only the explicit global developer-options setting; unknown output stays unknown.
    pub fn inspect_developer_options_enabled(
        &self,
        session: &AndroidDeviceSession,
        cancellation: &CancellationToken,
    ) -> Result<Option<bool>, AppError> {
        session.with_exclusive(|session| read_developer_options_enabled(session, cancellation))
    }

    /// Reads bounded device properties and the matching local recipe for one explicit device.
    /// This method performs no device changes and never returns the selected serial.
    pub fn check(
        &self,
        session: &AndroidDeviceSession,
        selected_device: &AndroidDeviceInfo,
        cancellation: &CancellationToken,
    ) -> Result<AndroidDeviceCheckSummary, AppError> {
        ensure_not_cancelled(cancellation)?;
        if selected_device.connection_state != AndroidConnectionState::Device
            || selected_device.serial.is_empty()
            || selected_device.serial != session.serial()
        {
            return Err(AppError::new(
                "Android 检查必须绑定当前明确选择且已连接的设备。",
            ));
        }

        let device = session.with_exclusive(|session| {
            let brand = read_property(session, "ro.product.brand", cancellation)?
                .or_else(|| nonempty_bounded(&selected_device.brand, 64));
            let model = read_property(session, "ro.product.model", cancellation)?
                .or_else(|| nonempty_bounded(&selected_device.model, 128));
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
            .or_else(|| nonempty_bounded(&selected_device.android_release, 64));
            let build = read_first_property(
                session,
                &["ro.build.display.id", "ro.build.id"],
                cancellation,
            )?
            .or_else(|| nonempty_bounded(&selected_device.build, MAX_DEVICE_TEXT_BYTES));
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
            .or_else(|| {
                nonempty_bounded(&selected_device.vendor_os_version, MAX_DEVICE_TEXT_BYTES)
            });

            let recipe_device = AndroidDeviceInfo {
                serial: selected_device.serial.clone(),
                brand: brand.clone().unwrap_or_default(),
                model: model.clone().unwrap_or_default(),
                android_release: android_release.clone().unwrap_or_default(),
                build: build.clone().unwrap_or_default(),
                vendor_os_version: vendor_os_version.clone().unwrap_or_default(),
                connection_state: AndroidConnectionState::Device,
            };
            let lock_state = read_lock_state(session, cancellation)?;
            let stay_on_while_plugged_in =
                match read_stay_on_while_plugged_in(session, cancellation) {
                    Ok(value) => value,
                    Err(_error) if cancellation.is_cancelled() => return Err(cancelled()),
                    Err(_) => None,
                };
            let developer_options_enabled =
                match read_developer_options_enabled(session, cancellation) {
                    Ok(value) => value,
                    Err(_error) if cancellation.is_cancelled() => return Err(cancelled()),
                    Err(_) => None,
                };
            let screen_size = match session.read_screen_size_locked() {
                Ok(screen) => Some(AndroidStatusScreenSize {
                    width: screen.width,
                    height: screen.height,
                }),
                Err(_error) if cancellation.is_cancelled() => return Err(cancelled()),
                Err(_) => None,
            };
            Ok((
                recipe_device,
                brand,
                model,
                android_release,
                build,
                vendor_os_version,
                lock_state,
                stay_on_while_plugged_in,
                developer_options_enabled,
                screen_size,
            ))
        })?;

        ensure_not_cancelled(cancellation)?;
        let mut recipe_coverage = None;
        let (
            recipe_catalog_available,
            recipe_match,
            build_match,
            implementation,
            step_count,
            action_count,
            safe_mode,
        ) = match AndroidRecipeCatalogProvider.load() {
            Ok(catalog) => {
                let selection = select_android_recipe(&device.0, &catalog);
                if let Some(recipe) = &selection.recipe {
                    recipe_coverage = Some(crate::AndroidRecipeRunner::preview_source_semantics(
                        &catalog, &recipe.id,
                    )?);
                }
                let (implementation, step_count, action_count) = selection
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
                    true,
                    match selection.match_kind {
                        AndroidRecipeMatchKind::ExactModel => AndroidStatusRecipeMatch::ExactModel,
                        AndroidRecipeMatchKind::SameBrandFallback => {
                            AndroidStatusRecipeMatch::SameBrandFallback
                        }
                        AndroidRecipeMatchKind::Unsupported => {
                            AndroidStatusRecipeMatch::Unsupported
                        }
                    },
                    match selection.build_match {
                        AndroidBuildMatch::Unspecified => AndroidStatusBuildMatch::Unspecified,
                        AndroidBuildMatch::Matched => AndroidStatusBuildMatch::Matched,
                        AndroidBuildMatch::Mismatch => AndroidStatusBuildMatch::Mismatch,
                        AndroidBuildMatch::DeviceVersionUnavailable => {
                            AndroidStatusBuildMatch::DeviceVersionUnavailable
                        }
                    },
                    implementation,
                    step_count,
                    action_count,
                    selection.safe_mode,
                )
            }
            Err(_) => (
                false,
                AndroidStatusRecipeMatch::Unsupported,
                AndroidStatusBuildMatch::DeviceVersionUnavailable,
                None,
                0,
                0,
                true,
            ),
        };

        let input_injection_status =
            if normalize_brand_family(device.1.as_deref().unwrap_or("")) == Some("xiaomi") {
                match self.inspect_xiaomi_input_injection(session, cancellation) {
                    Ok(status) => status,
                    Err(_error) if cancellation.is_cancelled() => return Err(cancelled()),
                    Err(_) => AndroidInputInjectionStatus::Unknown,
                }
            } else {
                AndroidInputInjectionStatus::NotApplicable
            };
        let unconfirmed_fields = if input_injection_status == AndroidInputInjectionStatus::Unknown {
            vec![AndroidStatusUnconfirmedField::InputBlocked]
        } else {
            Vec::new()
        };

        let summary = AndroidDeviceCheckSummary {
            brand: device.1,
            model: device.2,
            android_release: device.3,
            build: device.4,
            vendor_os_version: device.5,
            lock_state: device.6,
            screen_size: device.9,
            input_injection_status,
            recipe_catalog_available,
            recipe_match,
            build_match,
            implementation,
            source_step_count: step_count,
            mapped_action_count: action_count,
            recipe_coverage,
            safe_mode,
            unconfirmed_fields,
            stay_on_while_plugged_in: device.7,
            developer_options_enabled: device.8,
        };
        summary
            .validate()
            .map_err(|_| AppError::new("Android 检查摘要无效；未返回部分设备数据。"))?;
        Ok(summary)
    }

    /// Parses the currently displayed UI and returns aggregate geometry/count information only.
    /// The session's hierarchy reader uses a unique temporary device file and attempts to remove
    /// it before returning; raw XML and UI text are not returned or persisted by this provider.
    /// The cancellation token should be the same token used to create the session.
    pub fn ui_check(
        &self,
        session: &AndroidDeviceSession,
        cancellation: &CancellationToken,
    ) -> Result<AndroidUiCheckSummary, AppError> {
        session.with_exclusive(|session| {
            ensure_not_cancelled(cancellation)?;
            match read_lock_state(session, cancellation)? {
                AndroidDeviceLockState::Unlocked => {}
                AndroidDeviceLockState::Locked => {
                    return Err(AppError::new("Android 设备已锁定；请解锁后重新检查。"));
                }
                AndroidDeviceLockState::Unknown => {
                    return Err(AppError::new(
                        "无法确认 Android 设备已解锁；为避免误判，未继续读取页面。",
                    ));
                }
            }

            let hierarchy = session.read_hierarchy_locked()?;
            ensure_not_cancelled(cancellation)?;

            let node_count = hierarchy.nodes.len();
            let visible_node_count = hierarchy.nodes.iter().filter(|node| node.visible).count();
            let enabled_node_count = hierarchy.nodes.iter().filter(|node| node.enabled).count();
            let toggle_like_node_count = hierarchy
                .nodes
                .iter()
                .filter(|node| node.visible && is_toggle_like_class(&node.class_name))
                .count();
            let summary = AndroidUiCheckSummary {
                screen_width: hierarchy.screen.width,
                screen_height: hierarchy.screen.height,
                node_count,
                visible_node_count,
                enabled_node_count,
                toggle_like_node_count,
            };
            summary
                .validate()
                .map_err(|_| AppError::new("Android 页面检查摘要无效；未返回页面内容。"))?;
            Ok(summary)
        })
    }

    /// Returns bounded visible labels and standard toggle state only for an explicit CLI request.
    /// The caller controls whether System UI and unattributed labels are included.
    /// The hierarchy and labels are held in memory for this call and are never persisted here.
    pub fn ui_content(
        &self,
        session: &AndroidDeviceSession,
        cancellation: &CancellationToken,
        include_system_ui: bool,
    ) -> Result<AndroidUiContentSummary, AppError> {
        session.with_exclusive(|session| {
            ensure_not_cancelled(cancellation)?;
            match read_lock_state(session, cancellation)? {
                AndroidDeviceLockState::Unlocked => {}
                AndroidDeviceLockState::Locked => {
                    return Err(AppError::new("Android 设备已锁定；请解锁后重新检查。"));
                }
                AndroidDeviceLockState::Unknown => {
                    return Err(AppError::new(
                        "无法确认 Android 设备已解锁；为避免误判，未继续读取页面。",
                    ));
                }
            }

            let hierarchy = session.read_hierarchy_locked()?;
            ensure_not_cancelled(cancellation)?;
            let summary = build_ui_content_summary(&hierarchy, include_system_ui);
            summary
                .validate()
                .map_err(|_| AppError::new("Android 页面内容摘要无效；未返回页面文字。"))?;
            Ok(summary)
        })
    }

    /// Scans standard toggles across the current page's recognized vertical scroll container.
    /// It may scroll the visible page, but never taps controls, changes settings, or persists labels.
    pub fn ui_scan(
        &self,
        session: &AndroidDeviceSession,
        cancellation: &CancellationToken,
        max_pages: usize,
    ) -> Result<AndroidUiScanSummary, AppError> {
        if max_pages == 0 || max_pages > MAX_ANDROID_UI_SCAN_PAGES {
            return Err(AppError::new("页面扫描上限必须在 1 到 60 屏之间。"));
        }
        session.with_exclusive(|session| {
            match read_lock_state(session, cancellation)? {
                AndroidDeviceLockState::Unlocked => {}
                AndroidDeviceLockState::Locked => {
                    return Err(AppError::new("Android 设备已锁定；请解锁后重新扫描。"));
                }
                AndroidDeviceLockState::Unknown => {
                    return Err(AppError::new(
                        "无法确认 Android 设备已解锁；为避免误操作，未滚动页面。",
                    ));
                }
            }

            let owner = read_ui_scan_window_identity(session, cancellation)?;
            let owner_package = focused_package(&owner)
                .ok_or_else(|| AppError::new("无法确认当前页面归属；未滚动页面。"))?
                .to_owned();
            let mut hierarchy = session.read_hierarchy_locked()?;
            if read_ui_scan_window_identity(session, cancellation)? != owner {
                return Err(AppError::new(
                    "读取页面时 Android 窗口归属发生变化；未开始扫描。",
                ));
            }

            let mut pages_scanned = 0usize;
            let mut reached_end = false;
            let mut output_truncated = false;
            let mut toggles = Vec::new();
            let mut seen_labels = HashSet::new();
            let mut toggle_bytes = 0usize;

            loop {
                ensure_not_cancelled(cancellation)?;
                pages_scanned = pages_scanned.saturating_add(1);
                let page =
                    build_ui_content_summary_for_package(&hierarchy, false, Some(&owner_package));
                output_truncated |= page.omitted_toggle_count > 0;
                for toggle in page.toggles {
                    let Some(label) = toggle.label.as_ref() else {
                        output_truncated = true;
                        continue;
                    };
                    if !seen_labels.insert(label.clone()) {
                        continue;
                    }
                    if toggles.len() >= 128 || toggle_bytes.saturating_add(label.len()) > 32 * 1024
                    {
                        output_truncated = true;
                        continue;
                    }
                    toggle_bytes = toggle_bytes.saturating_add(label.len());
                    toggles.push(toggle);
                }

                if pages_scanned >= max_pages {
                    break;
                }

                let Some(scroll_target) = find_ui_scan_scroll_target(&hierarchy, &owner_package)?
                else {
                    reached_end = true;
                    break;
                };
                let current_owner = read_ui_scan_window_identity(session, cancellation)?;
                if current_owner != owner {
                    return Err(AppError::new(
                        "滑动前 Android 窗口归属发生变化；已停止扫描。",
                    ));
                }
                let live_hierarchy = session.read_hierarchy_locked()?;
                if live_hierarchy.screen != hierarchy.screen
                    || visible_text_set(&live_hierarchy, false, Some(&owner_package))
                        != visible_text_set(&hierarchy, false, Some(&owner_package))
                {
                    return Err(AppError::new(
                        "滑动前页面内容或屏幕尺寸发生变化；为避免使用旧区域，已停止扫描。",
                    ));
                }
                let confirmed_target = find_ui_scan_scroll_target(&live_hierarchy, &owner_package)?;
                let Some(confirmed_target) = confirmed_target else {
                    reached_end = true;
                    break;
                };
                if !same_ui_scan_scroll_target(scroll_target, confirmed_target) {
                    return Err(AppError::new(
                        "滑动前可滚动区域已变化；为避免使用旧坐标，已停止扫描。",
                    ));
                }
                let Some((x, from_y, to_y)) =
                    ui_scan_swipe_points(confirmed_target, live_hierarchy.screen)
                else {
                    return Err(AppError::new(
                        "当前可滚动区域尺寸不足以安全翻页；已停止扫描。",
                    ));
                };
                if has_ui_scan_adjustable_control(&live_hierarchy, confirmed_target) {
                    return Err(AppError::new(
                        "当前可滚动区域含有滑块或可调节控件；为避免改变其值，已停止扫描。",
                    ));
                }

                ensure_not_cancelled(cancellation)?;
                let x = x.to_string();
                let from_y = from_y.to_string();
                let to_y = to_y.to_string();
                let swipe = session.run_shell_locked(&[
                    "input",
                    "swipe",
                    &x,
                    &from_y,
                    &x,
                    &to_y,
                    UI_SCAN_SWIPE_DURATION_MS,
                ])?;
                ensure_ui_scan_swipe_succeeded(&swipe)?;
                wait_for_ui_scan_settle(cancellation)?;

                match read_lock_state(session, cancellation)? {
                    AndroidDeviceLockState::Unlocked => {}
                    AndroidDeviceLockState::Locked | AndroidDeviceLockState::Unknown => {
                        return Err(AppError::new(
                            "滚动后无法确认 Android 设备仍处于解锁状态；已停止扫描。",
                        ));
                    }
                }
                if read_ui_scan_window_identity(session, cancellation)? != owner {
                    return Err(AppError::new(
                        "翻页期间 Android 窗口归属发生变化；已停止扫描。",
                    ));
                }
                let next_hierarchy = session.read_hierarchy_locked()?;
                if next_hierarchy.screen != hierarchy.screen
                    || read_ui_scan_window_identity(session, cancellation)? != owner
                {
                    return Err(AppError::new(
                        "翻页期间屏幕尺寸或窗口归属发生变化；已停止扫描。",
                    ));
                }
                let current_text = visible_text_set(&hierarchy, false, Some(&owner_package));
                let next_text = visible_text_set(&next_hierarchy, false, Some(&owner_package));
                if next_text.is_subset(&current_text) {
                    reached_end = true;
                    break;
                }
                let next_scroll_target =
                    find_ui_scan_scroll_target(&next_hierarchy, &owner_package)?;
                if !next_scroll_target
                    .is_some_and(|next| same_ui_scan_scroll_target(confirmed_target, next))
                {
                    return Err(AppError::new("翻页后未找到相同的可滚动区域；已停止扫描。"));
                }
                hierarchy = next_hierarchy;
            }

            let summary = AndroidUiScanSummary {
                pages_scanned,
                reached_end,
                output_truncated,
                toggles,
            };
            summary
                .validate()
                .map_err(|_| AppError::new("Android 页面扫描摘要无效；未返回页面文字。"))?;
            Ok(summary)
        })
    }
}

/// Maps only known Rust page-scan errors to safe recovery categories.
/// Raw ADB text and Python-specific uiautomator2 errors remain private and unclassified.
pub fn classify_android_ui_scan_failure(error: &AppError) -> AndroidUiScanFailureKind {
    let message = error.message.as_str();
    if message.contains("取消") {
        return AndroidUiScanFailureKind::Cancelled;
    }
    if message.contains("无法确认 Android 设备已解锁")
        || message.contains("滚动后无法确认 Android 设备仍处于解锁状态")
    {
        return AndroidUiScanFailureKind::DeviceLockUnverified;
    }
    if message.contains("Android 设备已锁定") {
        return AndroidUiScanFailureKind::DeviceLocked;
    }
    if message.contains("INJECT_EVENTS") {
        return AndroidUiScanFailureKind::InputInjectionBlocked;
    }
    if message.contains("发生变化") || message.contains("已变化") {
        return AndroidUiScanFailureKind::PageChanged;
    }
    if message.contains("窗口归属") || message.contains("页面归属") {
        return AndroidUiScanFailureKind::PageOwnerUnverified;
    }
    if message.contains("可滚动区域")
        || message.contains("滑块或可调节控件")
        || message.contains("安全翻页")
        || message.contains("翻页后未找到相同")
    {
        return AndroidUiScanFailureKind::UnsafeScrollRegion;
    }
    if matches!(
        error.stage.as_deref(),
        Some("读取 Android 页面结构" | "解析 Android 页面结构" | "读取 Android 屏幕尺寸")
    ) || message.contains("Android 页面结构输出被截断")
        || message.contains("无法安全识别 Android 屏幕尺寸")
    {
        return AndroidUiScanFailureKind::ScreenReaderUnavailable;
    }
    AndroidUiScanFailureKind::Other
}

fn read_accessibility_secure_setting(
    session: &AndroidDeviceSession,
    key: &str,
    deadline: Instant,
    cancellation: &CancellationToken,
) -> Result<String, AppError> {
    ensure_not_cancelled(cancellation)?;
    let output = session.run_shell_locked_until(&["settings", "get", "secure", key], deadline)?;
    ensure_not_cancelled(cancellation)?;
    if output.cancelled {
        return Err(AppError::new("Android 无障碍状态检查已取消。"));
    }
    if output.timed_out || Instant::now() >= deadline {
        return Err(AppError::new("Android 无障碍状态检查超过三秒；状态未知。"));
    }
    if output.exit_code != Some(0)
        || output.stdout_truncated
        || output.stderr_truncated
        || output.stdout.len() > MAX_ACCESSIBILITY_SETTINGS_STDOUT_BYTES
        || output.stderr.len() > MAX_ACCESSIBILITY_SETTINGS_STDERR_BYTES
    {
        return Err(AppError::new("Android 无障碍状态输出无效；状态未知。"));
    }
    Ok(output.stdout)
}

fn read_ui_scan_window_identity(
    session: &AndroidDeviceSession,
    cancellation: &CancellationToken,
) -> Result<AndroidWindowIdentitySnapshot, AppError> {
    ensure_not_cancelled(cancellation)?;
    let output = session.run_shell_locked(&["dumpsys", "window"])?;
    if output.cancelled || cancellation.is_cancelled() {
        return Err(AppError::new("Android 页面扫描已取消。"));
    }
    if output.timed_out || output.exit_code != Some(0) || output.stdout_truncated {
        return Err(AppError::new(
            "无法稳定读取 Android 窗口归属；为避免滑动到其他页面，已停止扫描。",
        ));
    }
    let snapshot = parse_android_window_identity(&output.stdout);
    if focused_package(&snapshot).is_none() {
        return Err(AppError::new(
            "当前窗口归属不明确或属于 System UI；为避免误触，未滚动页面。",
        ));
    }
    Ok(snapshot)
}

fn focused_package(snapshot: &AndroidWindowIdentitySnapshot) -> Option<&str> {
    let AndroidWindowOwnerObservation::Observed(focus) = &snapshot.current_focus else {
        return None;
    };
    let AndroidWindowOwnerObservation::Observed(app) = &snapshot.focused_app else {
        return None;
    };
    if focus.package_name != app.package_name
        || focus
            .package_name
            .eq_ignore_ascii_case("com.android.systemui")
    {
        return None;
    }
    Some(focus.package_name.as_str())
}

fn find_ui_scan_scroll_target<'a>(
    hierarchy: &'a AndroidUiHierarchy,
    owner_package: &str,
) -> Result<Option<&'a AndroidUiNode>, AppError> {
    let visible_scrollables = hierarchy
        .nodes
        .iter()
        .filter(|node| node.scrollable && node.visible && node.bounds.within(hierarchy.screen))
        .collect::<Vec<_>>();
    if visible_scrollables.is_empty() {
        return Ok(None);
    }

    let candidates = visible_scrollables
        .iter()
        .copied()
        .filter(|node| {
            node.enabled
                && node.package_name.eq_ignore_ascii_case(owner_package)
                && is_supported_vertical_scan_container(&node.class_name)
                && node.bounds.bottom - node.bounds.top >= 200
                && node.bounds.right - node.bounds.left >= 80
        })
        .collect::<Vec<_>>();
    if candidates.is_empty() {
        return Err(AppError::new(
            "当前页面的可滚动区域类型或应用归属无法安全确认；未执行滑动。",
        ));
    }

    let largest_area = candidates
        .iter()
        .map(|node| ui_node_area(node))
        .max()
        .unwrap_or_default();
    let largest = candidates
        .into_iter()
        .filter(|node| ui_node_area(node) == largest_area)
        .collect::<Vec<_>>();
    let Some(target) = largest.first().copied() else {
        return Ok(None);
    };
    if largest
        .iter()
        .skip(1)
        .any(|candidate| !same_ui_scan_scroll_target(target, candidate))
    {
        return Err(AppError::new(
            "当前页面有多个同等大小的可滚动区域；为避免滑错区域，已停止扫描。",
        ));
    }
    Ok(Some(target))
}

fn is_supported_vertical_scan_container(class_name: &str) -> bool {
    let class = class_name.to_ascii_lowercase();
    [
        "android.widget.scrollview",
        "android.widget.listview",
        "android.widget.gridview",
        "androidx.core.widget.nestedscrollview",
        "androidx.recyclerview.widget.recyclerview",
        "android.webkit.webview",
    ]
    .iter()
    .any(|suffix| class.ends_with(suffix))
}

fn ui_node_area(node: &AndroidUiNode) -> i64 {
    i64::from(node.bounds.right - node.bounds.left)
        .saturating_mul(i64::from(node.bounds.bottom - node.bounds.top))
}

fn same_ui_scan_scroll_target(left: &AndroidUiNode, right: &AndroidUiNode) -> bool {
    left.parent_index == right.parent_index
        && left.package_name == right.package_name
        && left.resource_id == right.resource_id
        && left.class_name == right.class_name
        && left.bounds == right.bounds
}

fn ui_scan_swipe_points(
    node: &AndroidUiNode,
    screen: AndroidScreenSize,
) -> Option<(i32, i32, i32)> {
    let height = node.bounds.bottom.checked_sub(node.bounds.top)?;
    let x = node.bounds.left + (node.bounds.right - node.bounds.left) / 2;
    let from_y = node.bounds.top + height.saturating_mul(4) / 5;
    let to_y = node.bounds.top + height / 5;
    (height >= 200
        && x >= 0
        && x < screen.width as i32
        && from_y >= 0
        && from_y < screen.height as i32
        && to_y >= 0
        && to_y < screen.height as i32
        && from_y > to_y)
        .then_some((x, from_y, to_y))
}

fn has_ui_scan_adjustable_control(
    hierarchy: &AndroidUiHierarchy,
    scroll_target: &AndroidUiNode,
) -> bool {
    let Some(target_index) = hierarchy
        .nodes
        .iter()
        .position(|node| same_ui_scan_scroll_target(node, scroll_target))
    else {
        return true;
    };
    hierarchy.nodes.iter().enumerate().any(|(index, node)| {
        if !node.visible
            || !node.bounds.within(hierarchy.screen)
            || !bounds_contained(scroll_target.bounds, node.bounds)
            || !is_ui_descendant_or_self(hierarchy, index, target_index)
        {
            return false;
        }
        let class = node.class_name.to_ascii_lowercase();
        [
            "seekbar",
            "slider",
            "numberpicker",
            "ratingbar",
            "timepicker",
            "datepicker",
        ]
        .iter()
        .any(|kind| class.contains(kind))
    })
}

fn visible_text_set(
    hierarchy: &AndroidUiHierarchy,
    include_system_ui: bool,
    package_filter: Option<&str>,
) -> HashSet<String> {
    hierarchy
        .nodes
        .iter()
        .filter(|node| node.visible && node.bounds.within(hierarchy.screen))
        .filter(|node| {
            package_filter.map_or(true, |package| {
                node.package_name.eq_ignore_ascii_case(package)
            })
        })
        .filter(|node| {
            include_system_ui
                || (!node.package_name.trim().is_empty()
                    && !node
                        .package_name
                        .eq_ignore_ascii_case("com.android.systemui"))
        })
        .filter_map(visible_node_label)
        .collect()
}

fn ensure_ui_scan_swipe_succeeded(
    output: &crate::android_adb::AndroidAdbCommandOutput,
) -> Result<(), AppError> {
    if output.cancelled {
        return Err(AppError::new("Android 页面扫描已取消；滑动结果可能未知。"));
    }
    if output.timed_out {
        return Err(AppError::new("Android 页面滑动超时；已停止扫描。"));
    }
    if output.stdout.contains("INJECT_EVENTS") || output.stderr.contains("INJECT_EVENTS") {
        return Err(AppError::new(
            "Android 页面滑动被系统拒绝 INJECT_EVENTS；已停止扫描。",
        ));
    }
    if output.exit_code != Some(0) {
        return Err(AppError::new("Android 页面滑动失败；已停止扫描。"));
    }
    Ok(())
}

fn wait_for_ui_scan_settle(cancellation: &CancellationToken) -> Result<(), AppError> {
    let mut remaining = UI_SCAN_SETTLE_TIMEOUT;
    let interval = Duration::from_millis(25);
    while !remaining.is_zero() {
        ensure_not_cancelled(cancellation)?;
        let sleep = interval.min(remaining);
        thread::sleep(sleep);
        remaining = remaining.saturating_sub(sleep);
    }
    Ok(())
}

fn build_ui_content_summary(
    hierarchy: &AndroidUiHierarchy,
    include_system_ui: bool,
) -> AndroidUiContentSummary {
    build_ui_content_summary_for_package(hierarchy, include_system_ui, None)
}

fn build_ui_content_summary_for_package(
    hierarchy: &AndroidUiHierarchy,
    include_system_ui: bool,
    package_filter: Option<&str>,
) -> AndroidUiContentSummary {
    let mut summary = AndroidUiContentSummary {
        screen_width: hierarchy.screen.width,
        screen_height: hierarchy.screen.height,
        visible_text: Vec::new(),
        toggles: Vec::new(),
        hidden_system_ui_text_count: 0,
        hidden_unknown_package_text_count: 0,
        omitted_text_count: 0,
        omitted_toggle_count: 0,
    };
    let mut unique_nodes = HashSet::new();
    let mut seen_text = HashSet::new();
    let mut text_bytes = 0usize;
    let mut toggle_bytes = 0usize;

    for (index, node) in hierarchy.nodes.iter().enumerate() {
        if !node.visible || !node.bounds.within(hierarchy.screen) {
            continue;
        }
        if package_filter.is_some_and(|package| !node.package_name.eq_ignore_ascii_case(package)) {
            continue;
        }
        if !unique_nodes.insert(ui_node_identity(node)) {
            continue;
        }
        let label = visible_node_label(node);
        let system_ui = node
            .package_name
            .eq_ignore_ascii_case("com.android.systemui");
        let unknown_package = node.package_name.trim().is_empty();
        if (system_ui || unknown_package) && !include_system_ui {
            if label.is_some() {
                if system_ui {
                    summary.hidden_system_ui_text_count =
                        summary.hidden_system_ui_text_count.saturating_add(1);
                } else {
                    summary.hidden_unknown_package_text_count =
                        summary.hidden_unknown_package_text_count.saturating_add(1);
                }
            }
            continue;
        }

        if let Some(label) = label.as_ref() {
            if seen_text.insert(label.clone()) {
                if summary.visible_text.len() >= MAX_UI_LIST_ITEMS
                    || text_bytes.saturating_add(label.len()) > MAX_UI_LIST_TEXT_BYTES
                {
                    summary.omitted_text_count = summary.omitted_text_count.saturating_add(1);
                } else {
                    text_bytes = text_bytes.saturating_add(label.len());
                    summary.visible_text.push(AndroidUiTextEntry {
                        text: label.clone(),
                    });
                }
            }
        }

        if node.checkable && is_standard_toggle(&node.class_name) {
            if summary.toggles.len() >= MAX_UI_LIST_ITEMS {
                summary.omitted_toggle_count = summary.omitted_toggle_count.saturating_add(1);
                continue;
            }
            let toggle_label = label
                .or_else(|| visible_row_label(hierarchy, index, include_system_ui, package_filter));
            let label_bytes = toggle_label.as_ref().map_or(0, String::len);
            if toggle_bytes.saturating_add(label_bytes) > MAX_UI_LIST_TOGGLE_BYTES {
                summary.omitted_toggle_count = summary.omitted_toggle_count.saturating_add(1);
                continue;
            }
            toggle_bytes = toggle_bytes.saturating_add(label_bytes);
            summary.toggles.push(AndroidUiToggleEntry {
                label: toggle_label,
                checked: node.checked_known.then_some(node.checked),
                enabled: node.enabled,
            });
        }
    }

    summary
}

fn visible_node_label(node: &AndroidUiNode) -> Option<String> {
    let text = if node.text.trim().is_empty() {
        node.content_description.as_str()
    } else {
        node.text.as_str()
    };
    normalize_ui_label(text)
}

fn normalize_ui_label(value: &str) -> Option<String> {
    let mut label = String::new();
    for character in value.trim().chars() {
        if character.is_control() {
            if !label.ends_with(' ') {
                label.push(' ');
            }
            continue;
        }
        if label.len().saturating_add(character.len_utf8()) > 512 {
            break;
        }
        label.push(character);
    }
    let label = label.trim().to_owned();
    (!label.is_empty()).then_some(label)
}

fn visible_row_label(
    hierarchy: &AndroidUiHierarchy,
    toggle_index: usize,
    include_system_ui: bool,
    package_filter: Option<&str>,
) -> Option<String> {
    let toggle = hierarchy.nodes.get(toggle_index)?;
    let mut child_index = toggle_index;
    let mut parent_index = toggle.parent_index;
    let mut row_index = None;
    for _ in 0..64 {
        let index = parent_index?;
        let parent = hierarchy.nodes.get(index)?;
        if parent.clickable || parent.checkable {
            row_index = Some(index);
            break;
        }
        if is_ui_scroll_container(parent) {
            row_index = Some(child_index);
            break;
        }
        child_index = index;
        parent_index = parent.parent_index;
    }
    let row_index = row_index?;
    let row = hierarchy.nodes.get(row_index)?;
    if !row.visible || !row.bounds.within(hierarchy.screen) {
        return None;
    }
    let mut labels = Vec::new();
    for (index, node) in hierarchy.nodes.iter().enumerate() {
        if index == toggle_index
            || !node.visible
            || !node.bounds.within(hierarchy.screen)
            || !bounds_contained(row.bounds, node.bounds)
            || package_filter
                .is_some_and(|package| !node.package_name.eq_ignore_ascii_case(package))
            || (!include_system_ui
                && (node.package_name.trim().is_empty()
                    || node
                        .package_name
                        .eq_ignore_ascii_case("com.android.systemui")))
            || !is_ui_descendant_or_self(hierarchy, index, row_index)
        {
            continue;
        }
        if let Some(label) = visible_node_label(node) {
            if !labels.contains(&label) {
                labels.push(label);
            }
        }
    }
    (labels.len() == 1).then(|| labels.remove(0))
}

fn is_standard_toggle(class_name: &str) -> bool {
    let class = class_name.to_ascii_lowercase();
    !class.ends_with("radiobutton")
        && ["switch", "checkbox", "togglebutton", "compoundbutton"]
            .iter()
            .any(|suffix| class.ends_with(suffix))
}

fn is_ui_scroll_container(node: &AndroidUiNode) -> bool {
    let class = node.class_name.to_ascii_lowercase();
    node.scrollable
        || class.ends_with("listview")
        || class.ends_with("recyclerview")
        || class.ends_with("scrollview")
}

fn is_ui_descendant_or_self(
    hierarchy: &AndroidUiHierarchy,
    node_index: usize,
    ancestor_index: usize,
) -> bool {
    let mut current_index = Some(node_index);
    for _ in 0..=64 {
        let Some(index) = current_index else {
            return false;
        };
        if index == ancestor_index {
            return true;
        }
        current_index = hierarchy
            .nodes
            .get(index)
            .and_then(|node| node.parent_index);
    }
    false
}

fn bounds_contained(
    outer: crate::android_ui_hierarchy::AndroidUiBounds,
    inner: crate::android_ui_hierarchy::AndroidUiBounds,
) -> bool {
    inner.left >= outer.left
        && inner.top >= outer.top
        && inner.right <= outer.right
        && inner.bottom <= outer.bottom
}

fn ui_node_identity(
    node: &AndroidUiNode,
) -> (
    Option<usize>,
    (&str, &str, &str, &str, &str),
    (i32, i32, i32, i32),
    (bool, bool, bool, bool, bool, bool, bool),
) {
    (
        node.parent_index,
        (
            node.text.as_str(),
            node.content_description.as_str(),
            node.package_name.as_str(),
            node.resource_id.as_str(),
            node.class_name.as_str(),
        ),
        (
            node.bounds.left,
            node.bounds.top,
            node.bounds.right,
            node.bounds.bottom,
        ),
        (
            node.checked,
            node.checked_known,
            node.checkable,
            node.enabled,
            node.visible,
            node.clickable,
            node.scrollable,
        ),
    )
}

fn read_stay_on_while_plugged_in(
    session: &AndroidDeviceSession,
    cancellation: &CancellationToken,
) -> Result<Option<u8>, AppError> {
    Ok(
        read_global_setting(session, "stay_on_while_plugged_in", cancellation)?
            .as_deref()
            .and_then(parse_stay_on_while_plugged_in),
    )
}

fn read_developer_options_enabled(
    session: &AndroidDeviceSession,
    cancellation: &CancellationToken,
) -> Result<Option<bool>, AppError> {
    Ok(
        match read_global_setting(session, "development_settings_enabled", cancellation)?.as_deref()
        {
            Some("0") => Some(false),
            Some("1") => Some(true),
            _ => None,
        },
    )
}

fn read_global_setting(
    session: &AndroidDeviceSession,
    key: &str,
    cancellation: &CancellationToken,
) -> Result<Option<String>, AppError> {
    const ALLOWED_KEYS: [&str; 2] = ["stay_on_while_plugged_in", "development_settings_enabled"];
    if !ALLOWED_KEYS.contains(&key) {
        return Err(AppError::new("Android 状态设置不在固定读取清单中。"));
    }
    ensure_not_cancelled(cancellation)?;
    let output = session.run_shell_locked(&["settings", "get", "global", key])?;
    if output.cancelled || cancellation.is_cancelled() {
        return Err(cancelled());
    }
    if output.timed_out || output.exit_code != Some(0) || output.stdout_truncated {
        return Ok(None);
    }
    let value = output.stdout.trim();
    if value.is_empty() || value.len() > 16 || value.chars().any(char::is_control) {
        return Ok(None);
    }
    Ok(Some(value.to_owned()))
}

fn read_first_property(
    session: &AndroidDeviceSession,
    properties: &[&str],
    cancellation: &CancellationToken,
) -> Result<Option<String>, AppError> {
    for property in properties {
        ensure_not_cancelled(cancellation)?;
        if let Some(value) = read_property(session, property, cancellation)? {
            return Ok(Some(value));
        }
    }
    Ok(None)
}

fn read_lock_state(
    session: &AndroidDeviceSession,
    cancellation: &CancellationToken,
) -> Result<AndroidDeviceLockState, AppError> {
    ensure_not_cancelled(cancellation)?;
    let output = match session.run_shell_locked(&["dumpsys", "window", "policy"]) {
        Ok(output) => output,
        Err(_) if cancellation.is_cancelled() => return Err(cancelled()),
        Err(_) => return Ok(AndroidDeviceLockState::Unknown),
    };
    if output.cancelled || cancellation.is_cancelled() {
        return Err(cancelled());
    }
    if output.timed_out || output.exit_code != Some(0) || output.stdout_truncated {
        return Ok(AndroidDeviceLockState::Unknown);
    }
    Ok(parse_android_device_lock_state(&output.stdout))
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
        return Err(AppError::new("Android 检查属性不在固定读取清单中。"));
    }
    ensure_not_cancelled(cancellation)?;
    let output = match session.run_shell_locked(&["getprop", property]) {
        Ok(output) => output,
        Err(_) if cancellation.is_cancelled() => return Err(cancelled()),
        Err(_) => return Ok(None),
    };
    if output.cancelled || cancellation.is_cancelled() {
        return Err(cancelled());
    }
    if output.timed_out || output.exit_code != Some(0) || output.stdout_truncated {
        return Ok(None);
    }
    Ok(nonempty_bounded(
        output.stdout.trim(),
        MAX_DEVICE_TEXT_BYTES,
    ))
}

fn nonempty_bounded(value: &str, max_bytes: usize) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.len() > max_bytes || value.chars().any(char::is_control) {
        None
    } else {
        Some(value.to_owned())
    }
}

fn is_toggle_like_class(class_name: &str) -> bool {
    let class_name = class_name.to_ascii_lowercase();
    ["switch", "checkbox", "togglebutton", "radiobutton"]
        .iter()
        .any(|marker| class_name.ends_with(marker))
}

fn ensure_not_cancelled(cancellation: &CancellationToken) -> Result<(), AppError> {
    if cancellation.is_cancelled() {
        Err(cancelled())
    } else {
        Ok(())
    }
}

fn cancelled() -> AppError {
    AppError::new("Android 检查已取消；未返回部分设备数据。")
}

#[cfg(test)]
mod tests {
    use super::{
        build_ui_content_summary, build_ui_content_summary_for_package, find_ui_scan_scroll_target,
        focused_package, has_ui_scan_adjustable_control, ui_scan_swipe_points, visible_text_set,
    };
    use crate::android_ui_hierarchy::{
        AndroidScreenSize, AndroidUiBounds, AndroidUiHierarchy, AndroidUiNode,
    };
    use app_core::android_window_identity::{
        AndroidWindowIdentitySnapshot, AndroidWindowOwner, AndroidWindowOwnerObservation,
    };

    fn node(
        parent_index: Option<usize>,
        text: &str,
        package_name: &str,
        class_name: &str,
        bounds: AndroidUiBounds,
        checked: bool,
        checked_known: bool,
        checkable: bool,
        enabled: bool,
        visible: bool,
        clickable: bool,
    ) -> AndroidUiNode {
        AndroidUiNode {
            parent_index,
            text: text.to_owned(),
            content_description: String::new(),
            package_name: package_name.to_owned(),
            resource_id: String::new(),
            class_name: class_name.to_owned(),
            bounds,
            checked,
            checked_known,
            checkable,
            enabled,
            visible,
            clickable,
            scrollable: false,
        }
    }

    fn fixture() -> AndroidUiHierarchy {
        let row = AndroidUiBounds {
            left: 0,
            top: 100,
            right: 600,
            bottom: 200,
        };
        AndroidUiHierarchy {
            screen: AndroidScreenSize {
                width: 600,
                height: 1_000,
            },
            nodes: vec![
                node(
                    None,
                    "Wi-Fi",
                    "com.android.settings",
                    "android.widget.LinearLayout",
                    row,
                    false,
                    false,
                    false,
                    true,
                    true,
                    true,
                ),
                node(
                    Some(0),
                    "",
                    "com.android.settings",
                    "android.widget.Switch",
                    AndroidUiBounds {
                        left: 500,
                        top: 120,
                        right: 590,
                        bottom: 180,
                    },
                    true,
                    true,
                    true,
                    true,
                    true,
                    true,
                ),
                node(
                    None,
                    "Wi-Fi",
                    "com.android.settings",
                    "android.widget.LinearLayout",
                    row,
                    false,
                    false,
                    false,
                    true,
                    true,
                    true,
                ),
                node(
                    None,
                    "Notification preview",
                    "com.android.systemui",
                    "android.widget.TextView",
                    AndroidUiBounds {
                        left: 0,
                        top: 0,
                        right: 600,
                        bottom: 80,
                    },
                    false,
                    false,
                    false,
                    true,
                    true,
                    false,
                ),
                node(
                    None,
                    "Unknown source",
                    "",
                    "android.widget.TextView",
                    AndroidUiBounds {
                        left: 0,
                        top: 80,
                        right: 600,
                        bottom: 98,
                    },
                    false,
                    false,
                    false,
                    true,
                    true,
                    false,
                ),
                node(
                    None,
                    "Choose one",
                    "com.android.settings",
                    "android.widget.RadioButton",
                    AndroidUiBounds {
                        left: 0,
                        top: 220,
                        right: 500,
                        bottom: 280,
                    },
                    true,
                    true,
                    true,
                    true,
                    true,
                    true,
                ),
                node(
                    None,
                    "Mobile data",
                    "com.android.settings",
                    "android.widget.Switch",
                    AndroidUiBounds {
                        left: 0,
                        top: 300,
                        right: 600,
                        bottom: 380,
                    },
                    false,
                    false,
                    true,
                    false,
                    true,
                    true,
                ),
            ],
        }
    }

    #[test]
    fn ui_content_hides_system_ui_deduplicates_and_keeps_unknown_toggle_state() {
        let summary = build_ui_content_summary(&fixture(), false);

        assert!(summary.validate().is_ok());
        assert_eq!(summary.hidden_system_ui_text_count, 1);
        assert_eq!(summary.hidden_unknown_package_text_count, 1);
        assert!(!summary
            .visible_text
            .iter()
            .any(|entry| entry.text == "Notification preview"));
        assert!(!summary
            .visible_text
            .iter()
            .any(|entry| entry.text == "Unknown source"));
        assert_eq!(
            summary
                .visible_text
                .iter()
                .filter(|entry| entry.text == "Wi-Fi")
                .count(),
            1
        );
        assert_eq!(summary.toggles.len(), 2);
        assert_eq!(summary.toggles[0].label.as_deref(), Some("Wi-Fi"));
        assert_eq!(summary.toggles[0].checked, Some(true));
        assert_eq!(summary.toggles[1].checked, None);
        assert!(!summary.toggles[1].enabled);
        let debug = format!("{summary:?}");
        assert!(!debug.contains("Wi-Fi"));
        assert!(!debug.contains("Mobile data"));
        assert!(!debug.contains("Notification preview"));
    }

    #[test]
    fn ui_content_includes_system_ui_only_when_explicitly_requested() {
        let summary = build_ui_content_summary(&fixture(), true);

        assert_eq!(summary.hidden_system_ui_text_count, 0);
        assert_eq!(summary.hidden_unknown_package_text_count, 0);
        assert!(summary
            .visible_text
            .iter()
            .any(|entry| entry.text == "Notification preview"));
        assert!(summary
            .visible_text
            .iter()
            .any(|entry| entry.text == "Unknown source"));
    }

    fn scrollable(class_name: &str) -> AndroidUiNode {
        let mut node = node(
            None,
            "",
            "com.android.settings",
            class_name,
            AndroidUiBounds {
                left: 0,
                top: 80,
                right: 600,
                bottom: 920,
            },
            false,
            false,
            false,
            true,
            true,
            false,
        );
        node.resource_id = "com.android.settings:id/content".to_owned();
        node.scrollable = true;
        node
    }

    #[test]
    fn ui_scan_selects_only_a_recognized_scroll_container_from_the_focused_app() {
        let mut hierarchy = fixture();
        hierarchy
            .nodes
            .push(scrollable("android.widget.ScrollView"));
        let target = find_ui_scan_scroll_target(&hierarchy, "com.android.settings")
            .unwrap()
            .unwrap();

        assert_eq!(target.class_name, "android.widget.ScrollView");
        assert_eq!(
            ui_scan_swipe_points(target, hierarchy.screen),
            Some((300, 752, 248))
        );

        hierarchy.nodes[7].package_name = "com.android.systemui".to_owned();
        assert!(find_ui_scan_scroll_target(&hierarchy, "com.android.settings").is_err());
    }

    #[test]
    fn ui_scan_rejects_unknown_scroll_containers_and_adjustable_children() {
        let mut unknown = fixture();
        unknown
            .nodes
            .push(scrollable("com.vendor.SettingsScroller"));
        assert!(find_ui_scan_scroll_target(&unknown, "com.android.settings").is_err());

        let mut adjustable = fixture();
        adjustable
            .nodes
            .push(scrollable("android.widget.ScrollView"));
        adjustable.nodes.push(node(
            Some(7),
            "Brightness",
            "com.android.settings",
            "android.widget.SeekBar",
            AndroidUiBounds {
                left: 20,
                top: 300,
                right: 580,
                bottom: 360,
            },
            false,
            true,
            true,
            true,
            true,
            true,
        ));
        let target = find_ui_scan_scroll_target(&adjustable, "com.android.settings")
            .unwrap()
            .unwrap();
        assert!(has_ui_scan_adjustable_control(&adjustable, target));
    }

    #[test]
    fn ui_scan_text_progress_omits_system_and_unattributed_nodes() {
        let labels = visible_text_set(&fixture(), false, Some("com.android.settings"));
        assert!(labels.contains("Wi-Fi"));
        assert!(!labels.contains("Notification preview"));
        assert!(!labels.contains("Unknown source"));
    }

    #[test]
    fn ui_scan_requires_matching_non_system_window_owners() {
        let owner = |package: &str| {
            AndroidWindowOwnerObservation::Observed(AndroidWindowOwner {
                package_name: package.to_owned(),
                component_name: format!("{package}/.Settings"),
            })
        };
        let matched = AndroidWindowIdentitySnapshot {
            current_focus: owner("com.android.settings"),
            focused_app: owner("com.android.settings"),
        };
        assert_eq!(focused_package(&matched), Some("com.android.settings"));

        let mismatch = AndroidWindowIdentitySnapshot {
            current_focus: owner("com.android.settings"),
            focused_app: owner("com.example.overlay"),
        };
        assert_eq!(focused_package(&mismatch), None);

        let system_ui = AndroidWindowIdentitySnapshot {
            current_focus: owner("com.android.systemui"),
            focused_app: owner("com.android.systemui"),
        };
        assert_eq!(focused_package(&system_ui), None);
    }

    #[test]
    fn ui_scan_only_returns_toggles_from_the_focused_package() {
        let mut hierarchy = fixture();
        hierarchy.nodes.push(node(
            None,
            "Profile sync",
            "com.example.profile",
            "android.widget.Switch",
            AndroidUiBounds {
                left: 0,
                top: 400,
                right: 600,
                bottom: 480,
            },
            true,
            true,
            true,
            true,
            true,
            true,
        ));

        let summary =
            build_ui_content_summary_for_package(&hierarchy, false, Some("com.android.settings"));
        assert_eq!(summary.toggles.len(), 2);
        assert!(!summary
            .toggles
            .iter()
            .any(|toggle| toggle.label.as_deref() == Some("Profile sync")));
    }
}
