use crate::android_backup_panel::{AndroidBackupAction, AndroidBackupPanel};
use crate::android_cleanup_panel::{AndroidCleanupPanel, AndroidCleanupPanelAction};
use crate::android_developer_shutdown_panel::{
    AndroidDeveloperShutdownAction, AndroidDeveloperShutdownPanel,
};
use crate::android_notification_panel::{AndroidNotificationPanel, AndroidNotificationPanelAction};
use crate::android_quickapp_panel::{AndroidQuickAppPanel, AndroidQuickAppPanelAction};
use crate::android_stay_awake_restore_panel::{
    AndroidStayAwakeRestorePanel, AndroidStayAwakeRestorePanelAction,
};
use app_core::android_accessibility_service_summary::AndroidAccessibilityServiceSummary;
use app_core::android_app_update::AndroidAppUpdateStatus;
use app_core::android_device::{AndroidConnectionState, AndroidDeviceInfo};
use app_core::android_diagnostics::{
    AndroidDeviceCheckSummary, AndroidDeviceLockState, AndroidUiScanSummary,
    MAX_ANDROID_UI_SCAN_PAGES,
};
use app_core::android_status::{
    AndroidStatusBuildMatch, AndroidStatusRecipeImplementation, AndroidStatusRecipeMatch,
};
use app_core::android_ui_scan_failure_kind::AndroidUiScanFailureKind;
use app_core::cancellation::CancellationToken;
use app_integration::AndroidCleanAdPlan;
use app_integration::{
    classify_android_ui_scan_failure, validate_adb_path_with_cancellation, AndroidAdbCandidate,
    AndroidAdbProvider, AndroidAdbSource, AndroidCleanAdUpdateReceipt, AndroidCleanAdUpdateService,
    AndroidCleanAdUpdateSource, AndroidDeviceSession, AndroidDiagnosticsProvider,
};
use app_material::ThemeMode;
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[cfg(windows)]
type AndroidAdbSettingsStore = app_platform_windows::WindowsAndroidAdbSettingsStore;
#[cfg(not(windows))]
type AndroidAdbSettingsStore = crate::android_adb_settings::AndroidAdbSettingsStore;

enum AndroidDeviceEvent {
    AdbPathValidated {
        path: PathBuf,
        result: Result<String, String>,
    },
    Candidates(Result<Vec<AndroidAdbCandidate>, String>),
    Devices(Result<AndroidDeviceList, String>),
    Status(Result<AndroidDeviceCheckSummary, String>),
    UiScan(Result<AndroidUiScanSummary, AndroidUiScanFailureKind>),
    AccessibilityServices(Result<AndroidAccessibilityServiceSummary, String>),
}

pub(super) enum AndroidUiScanOutcome {
    Complete,
    Partial,
    Failed,
}

enum AndroidVersionEvent {
    Checked(Result<AndroidCleanAdPlan, String>),
    Installed(Result<AndroidCleanAdUpdateReceipt, String>),
}

struct AndroidDeviceList {
    rows: Vec<AndroidDeviceRow>,
    total: usize,
}

struct AndroidDeviceRow {
    serial: Option<String>,
    label: String,
    connection_state: AndroidConnectionState,
}

#[derive(Default)]
pub(super) struct AndroidDevicePanel {
    app_root: PathBuf,
    adb_settings_store: AndroidAdbSettingsStore,
    configured_adb_path: Option<PathBuf>,
    adb_path_input: String,
    adb_path_error: Option<String>,
    adb_path_validated_version: Option<String>,
    candidates: Vec<AndroidAdbCandidate>,
    selected_candidate: Option<usize>,
    selected_device: Option<usize>,
    devices: Vec<AndroidDeviceRow>,
    devices_total: usize,
    devices_loaded: bool,
    pending: Option<Receiver<AndroidDeviceEvent>>,
    active_cancellation: Option<CancellationToken>,
    upstream_pending: Option<Receiver<AndroidVersionEvent>>,
    upstream_cancellation: Option<CancellationToken>,
    upstream_check: Option<Result<AndroidCleanAdPlan, String>>,
    upstream_history_event: Option<bool>,
    cleanad_update_history_event: Option<bool>,
    cleanad_update_install_result: Option<Result<AndroidCleanAdUpdateReceipt, String>>,
    cleanad_update_source: AndroidCleanAdUpdateSource,
    cleanad_update_confirmation_open: bool,
    cleanad_update_installing: bool,
    device_check: Option<Result<AndroidDeviceCheckSummary, String>>,
    cleanup_panel: AndroidCleanupPanel,
    backup_panel: AndroidBackupPanel,
    notification_panel: AndroidNotificationPanel,
    quickapp_panel: AndroidQuickAppPanel,
    stay_awake_restore_panel: AndroidStayAwakeRestorePanel,
    developer_shutdown_panel: AndroidDeveloperShutdownPanel,
    #[cfg(windows)]
    platform_tools_panel: crate::android_platform_tools_panel::AndroidPlatformToolsPanel,
    #[cfg(windows)]
    usb_panel: crate::android_usb_panel::AndroidUsbPanel,
    ui_scan_result: Option<Result<AndroidUiScanSummary, AndroidUiScanFailureKind>>,
    ui_scan_history_event: Option<(AndroidUiScanOutcome, usize, usize)>,
    ui_scan_running: bool,
    accessibility_services_result: Option<Result<AndroidAccessibilityServiceSummary, String>>,
    accessibility_services_running: bool,
    page_visible: bool,
    notice: Option<Result<(), String>>,
    busy_message: Option<&'static str>,
}

impl AndroidDevicePanel {
    pub(super) fn new() -> Self {
        let app_root = std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));
        let adb_settings_store = AndroidAdbSettingsStore::default();
        let (configured_adb_path, adb_path_error) = match adb_settings_store.load() {
            Ok(path) => (path, None),
            Err(_) => (None, Some("android_error_adb_settings_invalid".to_owned())),
        };
        let adb_path_input = configured_adb_path
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();
        #[cfg(windows)]
        let platform_tools_panel =
            crate::android_platform_tools_panel::AndroidPlatformToolsPanel::new(app_root.clone());
        #[cfg(windows)]
        let usb_panel = crate::android_usb_panel::AndroidUsbPanel::new(app_root.clone());
        Self {
            app_root,
            adb_settings_store,
            configured_adb_path,
            adb_path_input,
            adb_path_error,
            #[cfg(windows)]
            platform_tools_panel,
            #[cfg(windows)]
            usb_panel,
            ..Self::default()
        }
    }

    pub(super) fn poll(&mut self, context: &egui::Context) {
        self.cleanup_panel.poll(context);
        self.backup_panel.poll(context);
        self.notification_panel.poll(context);
        self.quickapp_panel.poll(context);
        self.stay_awake_restore_panel.poll(context);
        self.developer_shutdown_panel.poll(context);
        #[cfg(windows)]
        let platform_tools_installed = self.platform_tools_panel.poll(context);
        #[cfg(not(windows))]
        let platform_tools_installed = false;
        #[cfg(windows)]
        self.usb_panel.poll(context);
        if self.quickapp_panel.take_backup_refresh_requested() {
            if let (Some(candidate), Some(serial)) =
                (self.selected_candidate(), self.selected_serial())
            {
                self.backup_panel
                    .start_load(self.app_root.clone(), candidate, serial);
            }
        }
        match self.upstream_pending.as_ref().map(Receiver::try_recv) {
            Some(Ok(AndroidVersionEvent::Checked(result))) => {
                self.upstream_history_event = Some(result.is_ok());
                self.upstream_check = Some(result);
                self.upstream_pending = None;
                self.upstream_cancellation = None;
                self.cleanad_update_installing = false;
            }
            Some(Ok(AndroidVersionEvent::Installed(result))) => {
                self.cleanad_update_history_event = Some(result.is_ok());
                self.cleanad_update_install_result = Some(result.clone());
                self.upstream_check = result.err().map(Err);
                self.upstream_pending = None;
                self.upstream_cancellation = None;
                self.cleanad_update_installing = false;
            }
            Some(Err(TryRecvError::Disconnected)) => {
                if self.cleanad_update_installing {
                    self.cleanad_update_history_event = Some(false);
                    self.cleanad_update_install_result = Some(Err(
                        "Android CleanAD 更新任务已中断；请重新检查设备版本。".to_owned(),
                    ));
                    self.upstream_check = Some(Err(
                        "Android CleanAD 更新任务已中断；请重新检查设备版本。".to_owned(),
                    ));
                } else {
                    self.upstream_history_event = Some(false);
                    self.upstream_check =
                        Some(Err("Android CleanAD 更新检查任务已中断。".to_owned()));
                }
                self.upstream_pending = None;
                self.upstream_cancellation = None;
                self.cleanad_update_installing = false;
            }
            Some(Err(TryRecvError::Empty)) => {
                context.request_repaint_after(std::time::Duration::from_millis(100));
            }
            None => {}
        }

        let Some(receiver) = &self.pending else {
            return;
        };
        let mut rescan_after_adb_config = false;
        match receiver.try_recv() {
            Ok(AndroidDeviceEvent::AdbPathValidated { path, result }) => {
                self.pending = None;
                self.active_cancellation = None;
                self.busy_message = None;
                match result {
                    Ok(version) => {
                        self.configured_adb_path = Some(path.clone());
                        self.adb_path_input = path.to_string_lossy().into_owned();
                        self.adb_path_error = None;
                        self.adb_path_validated_version = Some(version);
                        self.notice = Some(Ok(()));
                        rescan_after_adb_config = true;
                    }
                    Err(error) => {
                        self.adb_path_error = Some(error);
                        self.adb_path_validated_version = None;
                    }
                }
            }
            Ok(AndroidDeviceEvent::Candidates(Ok(candidates))) => {
                self.candidates = candidates;
                self.selected_candidate = None;
                self.selected_device = None;
                self.devices.clear();
                self.devices_loaded = false;
                self.device_check = None;
                self.notice = Some(Ok(()));
                self.pending = None;
                self.active_cancellation = None;
                self.busy_message = None;
            }
            Ok(AndroidDeviceEvent::Candidates(Err(error))) => {
                self.candidates.clear();
                self.selected_candidate = None;
                self.clear_device_results();
                self.notice = Some(Err(error));
                self.pending = None;
                self.active_cancellation = None;
                self.busy_message = None;
            }
            Ok(AndroidDeviceEvent::Devices(Ok(devices))) => {
                self.devices = devices.rows;
                self.devices_total = devices.total;
                self.devices_loaded = true;
                self.selected_device = None;
                self.device_check = None;
                self.notice = Some(Ok(()));
                self.pending = None;
                self.active_cancellation = None;
                self.busy_message = None;
            }
            Ok(AndroidDeviceEvent::Devices(Err(error))) => {
                self.devices.clear();
                self.devices_loaded = false;
                self.selected_device = None;
                self.device_check = None;
                self.notice = Some(Err(error));
                self.pending = None;
                self.active_cancellation = None;
                self.busy_message = None;
            }
            Ok(AndroidDeviceEvent::Status(Ok(summary))) => {
                self.device_check = Some(Ok(summary));
                self.pending = None;
                self.active_cancellation = None;
                self.busy_message = None;
            }
            Ok(AndroidDeviceEvent::Status(Err(error))) => {
                self.device_check = Some(Err(error));
                self.pending = None;
                self.active_cancellation = None;
                self.busy_message = None;
            }
            Ok(AndroidDeviceEvent::UiScan(result)) => {
                let (outcome, pages, toggles) = match &result {
                    Ok(summary) => (
                        if summary.reached_end && !summary.output_truncated {
                            AndroidUiScanOutcome::Complete
                        } else {
                            AndroidUiScanOutcome::Partial
                        },
                        summary.pages_scanned,
                        summary.toggles.len(),
                    ),
                    Err(_) => (AndroidUiScanOutcome::Failed, 0, 0),
                };
                self.ui_scan_history_event = Some((outcome, pages, toggles));
                self.ui_scan_result = Some(result);
                self.ui_scan_running = false;
                self.pending = None;
                self.active_cancellation = None;
                self.busy_message = None;
            }
            Ok(AndroidDeviceEvent::AccessibilityServices(result)) => {
                self.accessibility_services_result = Some(result);
                self.accessibility_services_running = false;
                self.pending = None;
                self.active_cancellation = None;
                self.busy_message = None;
            }
            Err(TryRecvError::Disconnected) => {
                if self.ui_scan_running {
                    self.ui_scan_history_event = Some((AndroidUiScanOutcome::Failed, 0, 0));
                    self.ui_scan_result = Some(Err(AndroidUiScanFailureKind::Other));
                    self.ui_scan_running = false;
                } else if self.accessibility_services_running {
                    self.accessibility_services_result =
                        Some(Err("android_accessibility_probe_unavailable".to_owned()));
                    self.accessibility_services_running = false;
                } else {
                    self.notice = Some(Err("android_error_background".to_owned()));
                }
                self.pending = None;
                self.active_cancellation = None;
                self.busy_message = None;
            }
            Err(TryRecvError::Empty) => {
                context.request_repaint_after(std::time::Duration::from_millis(100))
            }
        }
        if rescan_after_adb_config {
            self.start_candidate_scan();
        }
        if platform_tools_installed && self.page_visible {
            self.start_candidate_scan();
        }
    }

    pub(super) fn clear_if_inactive(&mut self) {
        self.page_visible = false;
        if self.ui_scan_running {
            self.ui_scan_history_event = Some((AndroidUiScanOutcome::Failed, 0, 0));
        }
        if let Some(cancellation) = self.active_cancellation.take() {
            cancellation.cancel();
        }
        if let Some(cancellation) = self.upstream_cancellation.take() {
            cancellation.cancel();
        }
        self.pending = None;
        self.upstream_pending = None;
        self.upstream_check = None;
        self.cleanad_update_install_result = None;
        self.cleanad_update_confirmation_open = false;
        self.cleanad_update_installing = false;
        self.ui_scan_result = None;
        self.ui_scan_running = false;
        self.accessibility_services_result = None;
        self.accessibility_services_running = false;
        self.cleanup_panel.clear();
        self.backup_panel.clear();
        self.notification_panel.clear();
        self.quickapp_panel.clear();
        self.stay_awake_restore_panel.clear();
        self.developer_shutdown_panel.clear();
        #[cfg(windows)]
        self.platform_tools_panel.clear_if_inactive();
        #[cfg(windows)]
        self.usb_panel.clear_if_inactive();
        self.candidates.clear();
        self.selected_candidate = None;
        self.notice = None;
        self.busy_message = None;
        self.clear_device_results();
    }

    pub(super) fn take_upstream_history_event(&mut self) -> Option<bool> {
        self.upstream_history_event.take()
    }

    pub(super) fn take_cleanad_update_history_event(&mut self) -> Option<bool> {
        self.cleanad_update_history_event.take()
    }

    pub(super) fn take_ui_scan_history_event(
        &mut self,
    ) -> Option<(AndroidUiScanOutcome, usize, usize)> {
        self.ui_scan_history_event.take()
    }

    pub(super) fn take_developer_shutdown_history_event(
        &mut self,
    ) -> Option<crate::android_developer_shutdown_panel::AndroidDeveloperShutdownOutcome> {
        self.developer_shutdown_panel.take_history_event()
    }

    #[cfg(windows)]
    pub(super) fn take_platform_tools_history_event(&mut self) -> Option<bool> {
        self.platform_tools_panel.take_history_event()
    }

    #[cfg(windows)]
    pub(super) fn take_usb_history_event(&mut self) -> Option<bool> {
        self.usb_panel.take_history_event()
    }

    #[cfg(windows)]
    pub(super) fn take_usb_preflight_history_event(&mut self) -> Option<bool> {
        self.usb_panel.take_preflight_history_event()
    }

    #[cfg(windows)]
    pub(super) fn take_usb_install_history_event(&mut self) -> Option<bool> {
        self.usb_panel.take_install_history_event()
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
        self.page_visible = true;
        egui::ScrollArea::vertical()
            .id_salt("android_devices_page")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                crate::material_card(ui, theme, |ui| self.show_content(ui, language));
            });
    }

    fn show_content(&mut self, ui: &mut egui::Ui, language: crate::language::Language) {
        ui.heading(crate::language::text(language, "android_devices_title"));
        ui.label(crate::language::text(
            language,
            "android_devices_disclaimer",
        ));
        ui.add_space(12.0);

        ui.separator();
        ui.strong(crate::language::text(
            language,
            "android_cleanad_update_title",
        ));
        ui.label(crate::language::text(
            language,
            "android_cleanad_update_privacy",
        ));
        let selected_device_label = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .map(|device| device.label.as_str());
        ui.label(selected_device_label.map_or_else(
            || crate::language::text(language, "android_cleanad_select_device").to_owned(),
            |label| {
                crate::language::text(language, "android_cleanad_target_device")
                    .replace("{device}", label)
            },
        ));
        let can_check_update = self.pending.is_none()
            && self.upstream_pending.is_none()
            && !self.device_task_busy()
            && self.selected_candidate().is_some()
            && self.selected_serial().is_some();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    can_check_update,
                    egui::Button::new(crate::language::text(
                        language,
                        "android_cleanad_check_update",
                    )),
                )
                .clicked()
            {
                self.start_upstream_version_check();
            }
            if let Some(cancellation) = &self.upstream_cancellation {
                if ui
                    .button(crate::language::text(language, "android_cancel_task"))
                    .clicked()
                {
                    cancellation.cancel();
                }
            }
        });
        if self.upstream_pending.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::language::text(
                    language,
                    if self.cleanad_update_installing {
                        "android_cleanad_installing_update"
                    } else {
                        "android_cleanad_checking_version"
                    },
                ));
            });
        }
        if let Some(result) = &self.upstream_check {
            match result {
                Ok(plan) => {
                    let result = plan.check();
                    ui.label(format!(
                        "{}: {}",
                        crate::language::text(language, "android_cleanad_device_version"),
                        result.current_version
                    ));
                    ui.label(format!(
                        "{}: {}",
                        crate::language::text(language, "android_cleanad_official_version"),
                        result.latest_version
                    ));
                    match result.status {
                        AndroidAppUpdateStatus::UpdateAvailable => {
                            ui.label(crate::language::text(
                                language,
                                "android_cleanad_update_available",
                            ));
                            if let Some(url) = result.release_url.as_deref() {
                                ui.hyperlink_to(
                                    crate::language::text(
                                        language,
                                        "android_upstream_release_page",
                                    ),
                                    url,
                                );
                            }
                            ui.horizontal_wrapped(|ui| {
                                egui::ComboBox::from_id_salt("cleanad_update_source")
                                    .selected_text(crate::language::text(
                                        language,
                                        match self.cleanad_update_source {
                                            AndroidCleanAdUpdateSource::Gitee => {
                                                "android_cleanad_source_gitee"
                                            }
                                            AndroidCleanAdUpdateSource::GitHub => {
                                                "android_cleanad_source_github"
                                            }
                                        },
                                    ))
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut self.cleanad_update_source,
                                            AndroidCleanAdUpdateSource::Gitee,
                                            crate::language::text(
                                                language,
                                                "android_cleanad_source_gitee",
                                            ),
                                        );
                                        ui.selectable_value(
                                            &mut self.cleanad_update_source,
                                            AndroidCleanAdUpdateSource::GitHub,
                                            crate::language::text(
                                                language,
                                                "android_cleanad_source_github",
                                            ),
                                        );
                                    });
                                if ui
                                    .add_enabled(
                                        can_check_update,
                                        egui::Button::new(crate::language::text(
                                            language,
                                            "android_cleanad_install_update",
                                        )),
                                    )
                                    .clicked()
                                {
                                    self.cleanad_update_confirmation_open = true;
                                }
                            });
                        }
                        AndroidAppUpdateStatus::UpToDate => {
                            ui.label(crate::language::text(
                                language,
                                "android_cleanad_up_to_date",
                            ));
                        }
                    }
                }
                Err(error) => {
                    ui.colored_label(app_material::error(), error);
                }
            }
        }
        if let Some(Ok(receipt)) = &self.cleanad_update_install_result {
            let source = crate::language::text(
                language,
                match receipt.source {
                    AndroidCleanAdUpdateSource::Gitee => "android_cleanad_source_gitee",
                    AndroidCleanAdUpdateSource::GitHub => "android_cleanad_source_github",
                },
            );
            ui.colored_label(
                app_material::success(),
                crate::language::text(language, "android_cleanad_update_installed")
                    .replace("{version}", &receipt.installed_version)
                    .replace("{source}", source),
            );
        }
        if self.cleanad_update_confirmation_open {
            self.show_cleanad_update_confirmation(ui.ctx(), language);
        }

        self.show_adb_settings(ui, language);
        #[cfg(windows)]
        {
            let can_install_platform_tools = self.pending.is_none() && !self.device_task_busy();
            self.platform_tools_panel
                .show(ui, language, can_install_platform_tools);
            let can_scan_usb = self.pending.is_none() && !self.device_task_busy();
            self.usb_panel.show(ui, language, can_scan_usb);
        }
        #[cfg(not(windows))]
        ui.small(crate::language::text(language, "android_usb_windows_only"));

        ui.add_space(12.0);
        ui.separator();

        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.pending.is_none() && !self.device_task_busy(),
                    egui::Button::new(crate::language::text(language, "android_scan_adb")),
                )
                .clicked()
            {
                self.start_candidate_scan();
            }

            let selected_candidate = self
                .selected_candidate
                .and_then(|index| self.candidates.get(index));
            let can_list_devices = self.pending.is_none()
                && !self.device_task_busy()
                && selected_candidate.is_some_and(|candidate| candidate.usable);
            if ui
                .add_enabled(
                    can_list_devices,
                    egui::Button::new(crate::language::text(language, "android_read_devices")),
                )
                .clicked()
            {
                self.start_device_scan();
            }

            let can_check_device = self.pending.is_none()
                && !self.device_task_busy()
                && self
                    .selected_device
                    .and_then(|index| self.devices.get(index))
                    .is_some_and(|device| device.serial.is_some());
            if ui
                .add_enabled(
                    can_check_device,
                    egui::Button::new(crate::language::text(language, "android_check_device")),
                )
                .clicked()
            {
                self.start_device_check();
            }

            if let Some(cancellation) = &self.active_cancellation {
                if ui
                    .button(crate::language::text(language, "android_cancel_task"))
                    .clicked()
                {
                    cancellation.cancel();
                }
            }
        });

        if let Some(message) = self.busy_message {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::language::text(language, message));
            });
        }

        ui.add_space(12.0);
        ui.strong(crate::language::text(language, "android_adb_candidates"));
        let mut adb_candidate_changed = false;
        if self.candidates.is_empty() {
            ui.label(crate::language::text(language, "android_not_scanned"));
        } else {
            egui::ScrollArea::vertical()
                .id_salt("android_adb_candidates")
                .max_height(190.0)
                .show(ui, |ui| {
                    for (index, candidate) in self.candidates.iter().enumerate() {
                        let label = candidate.version.as_deref().map_or_else(
                            || {
                                format!(
                                    "{} · {}",
                                    adb_source_label(language, candidate.source),
                                    crate::language::text(language, "android_candidate_unusable")
                                )
                            },
                            |version| {
                                let status = if candidate.usable {
                                    crate::language::text(language, "android_candidate_usable")
                                } else {
                                    crate::language::text(language, "android_candidate_unusable")
                                };
                                format!(
                                    "{} · {version} · {status}",
                                    adb_source_label(language, candidate.source)
                                )
                            },
                        );
                        adb_candidate_changed |= ui
                            .add_enabled_ui(
                                candidate.usable
                                    && self.pending.is_none()
                                    && !self.device_task_busy(),
                                |ui| {
                                    ui.radio_value(&mut self.selected_candidate, Some(index), label)
                                },
                            )
                            .inner
                            .changed();
                    }
                });
            ui.small(crate::language::text(
                language,
                "android_candidate_privacy_note",
            ));
        }
        if adb_candidate_changed {
            self.clear_device_results();
        }

        let mut device_selection_changed = false;
        if let Some(result) = &self.notice {
            match result {
                Ok(()) if self.devices_loaded && !self.devices.is_empty() => {
                    ui.add_space(12.0);
                    let device_count = device_count_label(language, self.devices_total);
                    ui.strong(device_count);
                    let can_select_device = self.pending.is_none() && !self.device_task_busy();
                    for (index, device) in self.devices.iter().enumerate() {
                        let label = format!(
                            "{}. {} · {}",
                            index + 1,
                            device.label,
                            connection_state_label(language, device.connection_state)
                        );
                        ui.horizontal(|ui| {
                            if device.serial.is_some() {
                                device_selection_changed |= ui
                                    .add_enabled_ui(can_select_device, |ui| {
                                        ui.radio_value(
                                            &mut self.selected_device,
                                            Some(index),
                                            label,
                                        )
                                    })
                                    .inner
                                    .changed();
                            } else {
                                ui.label(label);
                            }
                        });
                    }
                    ui.small(crate::language::text(
                        language,
                        "android_device_serial_privacy_note",
                    ));
                }
                Ok(()) if self.devices_loaded => {
                    ui.add_space(12.0);
                    ui.label(crate::language::text(
                        language,
                        "android_no_connected_devices",
                    ));
                }
                Ok(()) if self.candidates.is_empty() && self.pending.is_none() => {
                    ui.add_space(8.0);
                    ui.label(crate::language::text(language, "android_no_adb"));
                }
                Err(error) => {
                    ui.add_space(8.0);
                    ui.colored_label(
                        app_material::error(),
                        crate::language::text(language, error),
                    );
                }
                _ => {}
            }
        }
        if device_selection_changed {
            self.upstream_check = None;
            self.cleanad_update_install_result = None;
            self.cleanad_update_confirmation_open = false;
            self.device_check = None;
            self.ui_scan_result = None;
            self.accessibility_services_result = None;
            self.accessibility_services_running = false;
            self.cleanup_panel.clear();
            self.backup_panel.clear();
            self.notification_panel.clear();
            self.quickapp_panel.clear();
            self.stay_awake_restore_panel.clear();
            self.developer_shutdown_panel.clear();
        }

        if let Some(result) = &self.device_check {
            ui.add_space(12.0);
            ui.separator();
            ui.strong(crate::language::text(language, "android_status_summary"));
            match result {
                Ok(summary) => render_device_check(ui, summary, language),
                Err(error) => {
                    ui.colored_label(
                        app_material::error(),
                        crate::language::text(language, error),
                    );
                }
            }
        }

        ui.add_space(12.0);
        ui.separator();
        ui.strong(crate::language::text(language, "android_ui_scan_title"));
        ui.small(crate::language::text(language, "android_ui_scan_privacy"));
        let can_scan_page = self.pending.is_none()
            && self
                .selected_candidate
                .and_then(|index| self.candidates.get(index))
                .is_some_and(|candidate| candidate.usable)
            && self
                .selected_device
                .and_then(|index| self.devices.get(index))
                .is_some_and(|device| device.serial.is_some())
            && !self.device_task_busy();
        if ui
            .add_enabled(
                can_scan_page,
                egui::Button::new(crate::language::text(language, "android_ui_scan_start")),
            )
            .clicked()
        {
            self.start_ui_scan();
        }
        let mut request_accessibility_probe = false;
        if let Some(result) = &self.ui_scan_result {
            match result {
                Ok(summary) => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!(
                            "{}: {}",
                            crate::language::text(language, "android_ui_scan_pages"),
                            summary.pages_scanned
                        ));
                        ui.label(format!(
                            "{}: {}",
                            crate::language::text(language, "android_ui_scan_toggle_count"),
                            summary.toggles.len()
                        ));
                        ui.label(crate::language::text(
                            language,
                            if summary.reached_end {
                                "android_ui_scan_reached_end"
                            } else {
                                "android_ui_scan_page_limit"
                            },
                        ));
                    });
                    if summary.output_truncated {
                        ui.colored_label(
                            app_material::warning(),
                            crate::language::text(language, "android_ui_scan_truncated"),
                        );
                    }
                    if summary.toggles.is_empty() {
                        ui.small(crate::language::text(language, "android_ui_scan_empty"));
                    } else {
                        egui::ScrollArea::vertical()
                            .id_salt("android_ui_scan_results")
                            .max_height(180.0)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                for toggle in &summary.toggles {
                                    let label =
                                        toggle.label.as_deref().unwrap_or(crate::language::text(
                                            language,
                                            "android_ui_scan_unlabeled",
                                        ));
                                    let state = match toggle.checked {
                                        Some(true) => crate::language::text(
                                            language,
                                            "android_ui_scan_enabled",
                                        ),
                                        Some(false) => crate::language::text(
                                            language,
                                            "android_ui_scan_disabled",
                                        ),
                                        None => crate::language::text(
                                            language,
                                            "android_ui_scan_unknown",
                                        ),
                                    };
                                    let operability = crate::language::text(
                                        language,
                                        if toggle.enabled {
                                            "android_ui_scan_operable"
                                        } else {
                                            "android_ui_scan_not_operable"
                                        },
                                    );
                                    ui.small(format!("{label} · {state} · {operability}"));
                                }
                            });
                    }
                }
                Err(failure) => {
                    ui.colored_label(
                        app_material::error(),
                        crate::language::text(language, "android_error_ui_scan"),
                    );
                    if let Some(recovery_key) = ui_scan_recovery_key(*failure) {
                        ui.small(crate::language::text(language, recovery_key));
                    }
                    if matches!(failure, AndroidUiScanFailureKind::ScreenReaderUnavailable) {
                        if ui
                            .add_enabled(
                                self.pending.is_none() && !self.device_task_busy(),
                                egui::Button::new(crate::language::text(
                                    language,
                                    "android_accessibility_probe_start",
                                )),
                            )
                            .clicked()
                        {
                            request_accessibility_probe = true;
                        }
                        if self.accessibility_services_running {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.weak(crate::language::text(
                                    language,
                                    "android_accessibility_probe_busy",
                                ));
                            });
                        }
                        if let Some(result) = &self.accessibility_services_result {
                            match result {
                                Ok(summary) => {
                                    let status_key = if summary.accessibility_enabled {
                                        "android_accessibility_probe_enabled"
                                    } else {
                                        "android_accessibility_probe_disabled"
                                    };
                                    ui.small(crate::language::text(language, status_key).replace(
                                        "{count}",
                                        &summary.configured_service_count.to_string(),
                                    ));
                                    ui.small(crate::language::text(
                                        language,
                                        "android_accessibility_probe_privacy",
                                    ));
                                }
                                Err(error) => {
                                    ui.colored_label(
                                        app_material::warning(),
                                        crate::language::text(language, error),
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
        if request_accessibility_probe {
            self.start_accessibility_service_probe();
        }

        let cleanup_actions_enabled = self.pending.is_none()
            && can_scan_page
            && !self.backup_panel.is_busy()
            && !self.notification_panel.is_busy()
            && !self.quickapp_panel.is_busy()
            && !self.stay_awake_restore_panel.is_busy()
            && !self.developer_shutdown_panel.is_busy();
        if let Some(action) = self
            .cleanup_panel
            .show(ui, language, cleanup_actions_enabled)
        {
            let candidate = self
                .selected_candidate
                .and_then(|index| self.candidates.get(index))
                .filter(|candidate| candidate.usable)
                .cloned();
            let serial = self
                .selected_device
                .and_then(|index| self.devices.get(index))
                .and_then(|device| device.serial.clone());
            if let (Some(candidate), Some(serial)) = (candidate, serial) {
                match action {
                    AndroidCleanupPanelAction::Scan => {
                        self.cleanup_panel
                            .start_scan(self.app_root.clone(), candidate, serial)
                    }
                    AndroidCleanupPanelAction::Preview => {
                        let packages = self.cleanup_panel.selected_packages();
                        self.cleanup_panel.start_preview(
                            self.app_root.clone(),
                            candidate,
                            serial,
                            packages,
                        )
                    }
                    AndroidCleanupPanelAction::Apply => {
                        self.cleanup_panel
                            .start_apply(self.app_root.clone(), candidate, serial)
                    }
                }
            }
        }

        let notification_actions_enabled = self.pending.is_none()
            && can_scan_page
            && !self.cleanup_panel.is_busy()
            && !self.backup_panel.is_busy()
            && !self.quickapp_panel.is_busy()
            && !self.stay_awake_restore_panel.is_busy()
            && !self.developer_shutdown_panel.is_busy();
        if let Some(action) =
            self.notification_panel
                .show(ui, language, notification_actions_enabled)
        {
            let candidate = self
                .selected_candidate
                .and_then(|index| self.candidates.get(index))
                .filter(|candidate| candidate.usable)
                .cloned();
            let serial = self
                .selected_device
                .and_then(|index| self.devices.get(index))
                .and_then(|device| device.serial.clone());
            if let (Some(candidate), Some(serial)) = (candidate, serial) {
                self.notification_panel.apply_action(
                    action,
                    self.app_root.clone(),
                    candidate,
                    serial,
                );
            }
        }

        let quickapp_actions_enabled = self.pending.is_none()
            && can_scan_page
            && !self.cleanup_panel.is_busy()
            && !self.backup_panel.is_busy()
            && !self.notification_panel.is_busy()
            && !self.stay_awake_restore_panel.is_busy()
            && !self.developer_shutdown_panel.is_busy();
        if let Some(action) = self
            .quickapp_panel
            .show(ui, language, quickapp_actions_enabled)
        {
            if let (Some(candidate), Some(serial)) =
                (self.selected_candidate(), self.selected_serial())
            {
                self.quickapp_panel
                    .apply_action(action, self.app_root.clone(), candidate, serial);
            }
        }

        if let Some(action) = self.backup_panel.show(
            ui,
            language,
            can_scan_page
                && self.pending.is_none()
                && !self.cleanup_panel.is_busy()
                && !self.notification_panel.is_busy()
                && !self.quickapp_panel.is_busy()
                && !self.stay_awake_restore_panel.is_busy()
                && !self.developer_shutdown_panel.is_busy(),
        ) {
            let candidate = self
                .selected_candidate
                .and_then(|index| self.candidates.get(index))
                .filter(|candidate| candidate.usable)
                .cloned();
            let serial = self
                .selected_device
                .and_then(|index| self.devices.get(index))
                .and_then(|device| device.serial.clone());
            if let (Some(candidate), Some(serial)) = (candidate, serial) {
                match action {
                    AndroidBackupAction::Create => {
                        self.backup_panel
                            .start_create(self.app_root.clone(), candidate, serial)
                    }
                    AndroidBackupAction::Load => {
                        self.backup_panel
                            .start_load(self.app_root.clone(), candidate, serial)
                    }
                    AndroidBackupAction::RestorePreview(backup_id) => self
                        .cleanup_panel
                        .start_restore_preview(self.app_root.clone(), candidate, serial, backup_id),
                    AndroidBackupAction::StayAwakeRestorePreview(backup_id) => self
                        .stay_awake_restore_panel
                        .start_preview(self.app_root.clone(), candidate, serial, backup_id),
                    AndroidBackupAction::NotificationRestorePreview(backup_id) => {
                        self.notification_panel.apply_action(
                            AndroidNotificationPanelAction::RestorePreview(backup_id),
                            self.app_root.clone(),
                            candidate,
                            serial,
                        )
                    }
                    AndroidBackupAction::QuickAppRestorePreview(backup_id) => {
                        self.quickapp_panel.apply_action(
                            AndroidQuickAppPanelAction::RestorePreview(backup_id),
                            self.app_root.clone(),
                            candidate,
                            serial,
                        )
                    }
                    #[cfg(windows)]
                    AndroidBackupAction::LegacySuspendedRestorePreview(path) => {
                        self.cleanup_panel.start_legacy_restore_preview(
                            self.app_root.clone(),
                            candidate,
                            serial,
                            path,
                        )
                    }
                }
            }
        }

        let stay_awake_actions_enabled = self.pending.is_none()
            && self
                .selected_candidate
                .and_then(|index| self.candidates.get(index))
                .is_some_and(|candidate| candidate.usable)
            && self
                .selected_device
                .and_then(|index| self.devices.get(index))
                .is_some_and(|device| {
                    device.serial.is_some()
                        && device.connection_state == AndroidConnectionState::Device
                })
            && !self.cleanup_panel.is_busy()
            && !self.backup_panel.is_busy()
            && !self.notification_panel.is_busy();
        let stay_awake_actions_enabled =
            stay_awake_actions_enabled && !self.quickapp_panel.is_busy();
        if let Some(AndroidStayAwakeRestorePanelAction::Apply) =
            self.stay_awake_restore_panel
                .show(ui, language, stay_awake_actions_enabled)
        {
            let candidate = self
                .selected_candidate
                .and_then(|index| self.candidates.get(index))
                .filter(|candidate| candidate.usable)
                .cloned();
            let serial = self
                .selected_device
                .and_then(|index| self.devices.get(index))
                .and_then(|device| device.serial.clone());
            if let (Some(candidate), Some(serial)) = (candidate, serial) {
                self.stay_awake_restore_panel
                    .start_apply(self.app_root.clone(), candidate, serial);
            }
        }

        let developer_shutdown_actions_enabled = self.pending.is_none()
            && self.selected_candidate().is_some()
            && self.selected_serial().is_some()
            && !self.cleanup_panel.is_busy()
            && !self.backup_panel.is_busy()
            && !self.notification_panel.is_busy()
            && !self.quickapp_panel.is_busy()
            && !self.stay_awake_restore_panel.is_busy();
        #[cfg(windows)]
        let developer_shutdown_actions_enabled = developer_shutdown_actions_enabled
            && !self.platform_tools_panel.is_busy()
            && !self.usb_panel.is_busy();
        if let Some(action) =
            self.developer_shutdown_panel
                .show(ui, language, developer_shutdown_actions_enabled)
        {
            if let (Some(candidate), Some(serial)) =
                (self.selected_candidate(), self.selected_serial())
            {
                match action {
                    AndroidDeveloperShutdownAction::Preview => self
                        .developer_shutdown_panel
                        .start_preview(self.app_root.clone(), candidate, serial),
                    AndroidDeveloperShutdownAction::Apply => self
                        .developer_shutdown_panel
                        .start_apply(self.app_root.clone(), candidate, serial),
                }
            }
        }
    }

    fn show_adb_settings(&mut self, ui: &mut egui::Ui, language: crate::language::Language) {
        ui.separator();
        ui.strong(crate::language::text(language, "android_adb_manual_title"));
        ui.small(crate::language::text(language, "android_adb_manual_scope"));
        let actions_enabled = self.pending.is_none() && !self.device_task_busy();
        let mut choose_file = false;
        let mut choose_folder = false;
        let mut save = false;
        let mut clear = false;
        ui.horizontal_wrapped(|ui| {
            let response = ui.add_enabled(
                actions_enabled,
                egui::TextEdit::singleline(&mut self.adb_path_input)
                    .desired_width(320.0)
                    .hint_text(crate::language::text(
                        language,
                        "android_adb_manual_path_hint",
                    )),
            );
            if response.changed() {
                self.adb_path_error = None;
                self.adb_path_validated_version = None;
            }
            choose_file = ui
                .add_enabled(
                    actions_enabled,
                    egui::Button::new(crate::language::text(
                        language,
                        "android_adb_manual_choose_file",
                    )),
                )
                .clicked();
            choose_folder = ui
                .add_enabled(
                    actions_enabled,
                    egui::Button::new(crate::language::text(
                        language,
                        "android_adb_manual_choose_folder",
                    )),
                )
                .clicked();
            save = ui
                .add_enabled(
                    actions_enabled,
                    egui::Button::new(crate::language::text(
                        language,
                        "android_adb_manual_validate_save",
                    )),
                )
                .clicked();
            clear = ui
                .add_enabled(
                    actions_enabled
                        && (self.configured_adb_path.is_some() || self.adb_path_error.is_some()),
                    egui::Button::new(crate::language::text(language, "android_adb_manual_clear")),
                )
                .clicked();
        });
        if let Some(path) = &self.configured_adb_path {
            ui.small(format!(
                "{}: {}",
                crate::language::text(language, "android_adb_manual_current"),
                path.display()
            ));
        }
        if let Some(version) = &self.adb_path_validated_version {
            ui.small(format!(
                "{}: {version}",
                crate::language::text(language, "android_adb_manual_validated")
            ));
        }
        if let Some(error) = &self.adb_path_error {
            ui.colored_label(
                app_material::warning(),
                crate::language::text(language, error),
            );
        }
        if self.busy_message == Some("android_busy_validate_adb_path") {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::language::text(
                    language,
                    "android_adb_manual_validating",
                ));
            });
        }
        if choose_file {
            #[cfg(windows)]
            let dialog = rfd::FileDialog::new().add_filter("adb.exe", &["exe"]);
            #[cfg(not(windows))]
            let dialog = rfd::FileDialog::new();
            if let Some(path) = dialog.pick_file() {
                self.adb_path_input = path.to_string_lossy().into_owned();
                self.adb_path_error = None;
                self.adb_path_validated_version = None;
            }
        }
        if choose_folder {
            if let Some(path) = rfd::FileDialog::new().pick_folder() {
                self.adb_path_input = path.to_string_lossy().into_owned();
                self.adb_path_error = None;
                self.adb_path_validated_version = None;
            }
        }
        if save {
            self.start_configure_adb_path();
        }
        if clear {
            self.clear_configured_adb_path();
        }
    }

    fn start_configure_adb_path(&mut self) {
        if self.pending.is_some() || self.device_task_busy() {
            return;
        }
        let raw_path = self.adb_path_input.trim();
        if raw_path.is_empty() {
            self.adb_path_error = Some("android_error_adb_path_empty".to_owned());
            return;
        }
        let supplied_path = PathBuf::from(raw_path);
        if !supplied_path.is_absolute() {
            self.adb_path_error = Some("android_error_adb_path_absolute".to_owned());
            return;
        }
        let adb_path = if supplied_path.is_dir() {
            supplied_path.join(android_adb_binary_name())
        } else {
            supplied_path
        };
        let settings_store = self.adb_settings_store;
        let worker_path = adb_path.clone();
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = validate_adb_path_with_cancellation(&worker_path, &worker_cancellation)
                .map_err(|_| "android_error_adb_path_validation".to_owned())
                .and_then(|version| {
                    if worker_cancellation.is_cancelled() {
                        return Err("android_error_adb_path_cancelled".to_owned());
                    }
                    settings_store
                        .save(&worker_path)
                        .map(|()| version)
                        .map_err(|_| "android_error_adb_settings_write".to_owned())
                });
            let _ = sender.send(AndroidDeviceEvent::AdbPathValidated {
                path: worker_path,
                result,
            });
        });
        self.pending = Some(receiver);
        self.active_cancellation = Some(cancellation);
        self.busy_message = Some("android_busy_validate_adb_path");
        self.adb_path_error = None;
        self.adb_path_validated_version = None;
    }

    fn clear_configured_adb_path(&mut self) {
        if self.pending.is_some() || self.device_task_busy() {
            return;
        }
        match self.adb_settings_store.clear() {
            Ok(()) => {
                self.configured_adb_path = None;
                self.adb_path_input.clear();
                self.adb_path_error = None;
                self.adb_path_validated_version = None;
                self.start_candidate_scan();
            }
            Err(_) => {
                self.adb_path_error = Some("android_error_adb_settings_write".to_owned());
            }
        }
    }

    fn start_candidate_scan(&mut self) {
        if self.pending.is_some() || self.device_task_busy() {
            return;
        }
        let app_root = self.app_root.clone();
        let configured_adb_path = self.configured_adb_path.clone();
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = AndroidAdbProvider::new(app_root, configured_adb_path)
                .resolve_candidates_with_cancellation(&worker_cancellation)
                .map_err(|_| "android_error_scan_cancelled".to_owned());
            let _ = sender.send(AndroidDeviceEvent::Candidates(result));
        });
        self.pending = Some(receiver);
        self.active_cancellation = Some(cancellation);
        self.notice = None;
        self.devices.clear();
        self.selected_device = None;
        self.devices_loaded = false;
        self.device_check = None;
        self.ui_scan_result = None;
        self.ui_scan_running = false;
        self.accessibility_services_result = None;
        self.accessibility_services_running = false;
        self.cleanup_panel.clear();
        self.backup_panel.clear();
        self.notification_panel.clear();
        self.quickapp_panel.clear();
        self.stay_awake_restore_panel.clear();
        self.developer_shutdown_panel.clear();
        self.busy_message = Some("android_busy_scan_adb");
    }

    fn start_upstream_version_check(&mut self) {
        if self.upstream_pending.is_some() || self.pending.is_some() || self.device_task_busy() {
            return;
        }
        let Some(candidate) = self.selected_candidate() else {
            self.upstream_check = Some(Err("请先选择可用的 ADB 工具。".to_owned()));
            return;
        };
        let Some(serial) = self.selected_serial() else {
            self.upstream_check = Some(Err("请先选择已连接的 Android 设备。".to_owned()));
            return;
        };
        let app_root = self.app_root.clone();
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = make_cleanad_update_session(
                app_root,
                candidate.path,
                serial,
                worker_cancellation.clone(),
            )
            .and_then(|session| {
                AndroidCleanAdUpdateService.check_device(&session, &worker_cancellation)
            })
            .map_err(|error| error.to_string());
            let _ = sender.send(AndroidVersionEvent::Checked(result));
        });
        self.upstream_pending = Some(receiver);
        self.upstream_cancellation = Some(cancellation);
        self.upstream_check = None;
        self.cleanad_update_install_result = None;
        self.cleanad_update_installing = false;
    }

    fn start_cleanad_update(&mut self) {
        if self.upstream_pending.is_some() || self.pending.is_some() || self.device_task_busy() {
            return;
        }
        let Some(candidate) = self.selected_candidate() else {
            self.upstream_check = Some(Err("请先选择可用的 ADB 工具。".to_owned()));
            return;
        };
        let Some(serial) = self.selected_serial() else {
            self.upstream_check = Some(Err("请先选择已连接的 Android 设备。".to_owned()));
            return;
        };
        let app_root = self.app_root.clone();
        let Some(Ok(plan)) = self.upstream_check.as_ref().cloned() else {
            return;
        };
        let source = self.cleanad_update_source;
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = make_cleanad_update_session(
                app_root,
                candidate.path,
                serial,
                worker_cancellation.clone(),
            )
            .and_then(|session| {
                AndroidCleanAdUpdateService.update_device(
                    &session,
                    &plan,
                    source,
                    &worker_cancellation,
                )
            })
            .map_err(|error| error.to_string());
            let _ = sender.send(AndroidVersionEvent::Installed(result));
        });
        self.upstream_pending = Some(receiver);
        self.upstream_cancellation = Some(cancellation);
        self.upstream_check = None;
        self.cleanad_update_install_result = None;
        self.cleanad_update_confirmation_open = false;
        self.cleanad_update_installing = true;
    }

    fn show_cleanad_update_confirmation(
        &mut self,
        context: &egui::Context,
        language: crate::language::Language,
    ) {
        let Some(Ok(check)) = self.upstream_check.as_ref() else {
            self.cleanad_update_confirmation_open = false;
            return;
        };
        let check = check.check();
        let current_version = check.current_version.clone();
        let latest_version = check.latest_version.clone();
        let device = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .map(|device| device.label.clone())
            .unwrap_or_else(|| {
                crate::language::text(language, "android_cleanad_no_device").to_owned()
            });
        let source = crate::language::text(
            language,
            match self.cleanad_update_source {
                AndroidCleanAdUpdateSource::Gitee => "android_cleanad_source_gitee",
                AndroidCleanAdUpdateSource::GitHub => "android_cleanad_source_github",
            },
        );
        let mut open = true;
        egui::Window::new(crate::language::text(
            language,
            "android_cleanad_confirm_title",
        ))
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(context, |ui| {
            ui.label(
                crate::language::text(language, "android_cleanad_confirm_prompt")
                    .replace("{device}", &device)
                    .replace("{current}", &current_version)
                    .replace("{latest}", &latest_version),
            );
            ui.label(crate::language::text(
                language,
                "android_cleanad_confirm_note",
            ));
            ui.small(
                crate::language::text(language, "android_cleanad_confirm_source")
                    .replace("{source}", source),
            );
            ui.horizontal(|ui| {
                if ui
                    .button(crate::language::text(language, "cancel"))
                    .clicked()
                {
                    self.cleanad_update_confirmation_open = false;
                }
                if ui
                    .add_enabled(
                        self.pending.is_none()
                            && self.upstream_pending.is_none()
                            && !self.device_task_busy()
                            && self.selected_candidate().is_some()
                            && self.selected_serial().is_some(),
                        egui::Button::new(crate::language::text(
                            language,
                            "android_cleanad_confirm_install",
                        )),
                    )
                    .clicked()
                {
                    self.start_cleanad_update();
                }
            });
        });
        if !open {
            self.cleanad_update_confirmation_open = false;
        }
    }

    fn clear_device_results(&mut self) {
        self.notice = None;
        self.devices.clear();
        self.devices_total = 0;
        self.devices_loaded = false;
        self.selected_device = None;
        self.device_check = None;
        self.ui_scan_result = None;
        self.ui_scan_running = false;
        self.accessibility_services_result = None;
        self.accessibility_services_running = false;
        self.upstream_check = None;
        self.cleanad_update_install_result = None;
        self.cleanad_update_confirmation_open = false;
        self.cleanup_panel.clear();
        self.backup_panel.clear();
        self.notification_panel.clear();
        self.quickapp_panel.clear();
        self.stay_awake_restore_panel.clear();
        self.developer_shutdown_panel.clear();
    }

    fn start_device_scan(&mut self) {
        if self.pending.is_some() || self.device_task_busy() {
            return;
        }
        let Some(candidate) = self
            .selected_candidate
            .and_then(|index| self.candidates.get(index))
            .filter(|candidate| candidate.usable)
            .cloned()
        else {
            return;
        };
        let app_root = self.app_root.clone();
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let provider = AndroidAdbProvider::new(app_root, None);
            let result = provider
                .list_devices_with_path(&candidate.path, &worker_cancellation)
                .map(|devices| {
                    let total = devices.len();
                    let rows = devices
                        .into_iter()
                        .take(256)
                        .map(|device: AndroidDeviceInfo| {
                            let label = device.redacted_label().chars().take(96).collect();
                            let serial = (device.connection_state
                                == AndroidConnectionState::Device)
                                .then_some(device.serial);
                            AndroidDeviceRow {
                                serial,
                                label,
                                connection_state: device.connection_state,
                            }
                        })
                        .collect();
                    AndroidDeviceList { rows, total }
                })
                .map_err(|_| "android_error_read_devices".to_owned());
            let _ = sender.send(AndroidDeviceEvent::Devices(result));
        });
        self.pending = Some(receiver);
        self.active_cancellation = Some(cancellation);
        self.notice = None;
        self.devices.clear();
        self.selected_device = None;
        self.devices_loaded = false;
        self.upstream_check = None;
        self.cleanad_update_install_result = None;
        self.cleanad_update_confirmation_open = false;
        self.device_check = None;
        self.ui_scan_result = None;
        self.ui_scan_running = false;
        self.accessibility_services_result = None;
        self.accessibility_services_running = false;
        self.cleanup_panel.clear();
        self.backup_panel.clear();
        self.notification_panel.clear();
        self.quickapp_panel.clear();
        self.stay_awake_restore_panel.clear();
        self.developer_shutdown_panel.clear();
        self.busy_message = Some("android_busy_read_devices");
    }

    fn start_device_check(&mut self) {
        if self.pending.is_some() || self.device_task_busy() {
            return;
        }
        let Some(candidate) = self
            .selected_candidate
            .and_then(|index| self.candidates.get(index))
            .filter(|candidate| candidate.usable)
            .cloned()
        else {
            return;
        };
        let Some(serial) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .and_then(|device| device.serial.clone())
        else {
            return;
        };
        let app_root = self.app_root.clone();
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let adb = AndroidAdbProvider::new_with_explicit_path(app_root, candidate.path);
            let result = adb
                .list_devices(&worker_cancellation)
                .and_then(|devices| {
                    let device = devices
                        .into_iter()
                        .find(|device| {
                            device.serial == serial
                                && device.connection_state == AndroidConnectionState::Device
                        })
                        .ok_or_else(|| {
                            app_core::error::AppError::new(
                                "The selected Android device is disconnected or unauthorized.",
                            )
                        })?;
                    let session =
                        AndroidDeviceSession::new(adb, serial, worker_cancellation.clone())?;
                    AndroidDiagnosticsProvider.check(&session, &device, &worker_cancellation)
                })
                .map_err(|_| "android_error_device_status".to_owned());
            let _ = sender.send(AndroidDeviceEvent::Status(result));
        });
        self.pending = Some(receiver);
        self.active_cancellation = Some(cancellation);
        self.device_check = None;
        self.busy_message = Some("android_busy_check_device");
    }

    fn start_ui_scan(&mut self) {
        if self.pending.is_some() || self.device_task_busy() {
            return;
        }
        let Some(candidate) = self
            .selected_candidate
            .and_then(|index| self.candidates.get(index))
            .filter(|candidate| candidate.usable)
            .cloned()
        else {
            return;
        };
        let Some(serial) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .and_then(|device| device.serial.clone())
        else {
            return;
        };
        let app_root = self.app_root.clone();
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let adb = AndroidAdbProvider::new_with_explicit_path(app_root, candidate.path);
            let result = adb
                .list_devices(&worker_cancellation)
                .and_then(|devices| {
                    devices
                        .into_iter()
                        .any(|device| {
                            device.serial == serial
                                && device.connection_state == AndroidConnectionState::Device
                        })
                        .then_some(())
                        .ok_or_else(|| {
                            app_core::error::AppError::new(
                                "The selected Android device is disconnected or unauthorized.",
                            )
                        })?;
                    let session =
                        AndroidDeviceSession::new(adb, serial, worker_cancellation.clone())?;
                    AndroidDiagnosticsProvider.ui_scan(
                        &session,
                        &worker_cancellation,
                        MAX_ANDROID_UI_SCAN_PAGES,
                    )
                })
                .map_err(|error| classify_android_ui_scan_failure(&error));
            let _ = sender.send(AndroidDeviceEvent::UiScan(result));
        });
        self.pending = Some(receiver);
        self.active_cancellation = Some(cancellation);
        self.ui_scan_result = None;
        self.ui_scan_running = true;
        self.accessibility_services_result = None;
        self.accessibility_services_running = false;
        self.busy_message = Some("android_busy_ui_scan");
    }

    fn start_accessibility_service_probe(&mut self) {
        if self.pending.is_some() || self.device_task_busy() {
            return;
        }
        let Some(candidate) = self
            .selected_candidate
            .and_then(|index| self.candidates.get(index))
            .filter(|candidate| candidate.usable)
            .cloned()
        else {
            return;
        };
        let Some(serial) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .filter(|device| device.connection_state == AndroidConnectionState::Device)
            .and_then(|device| device.serial.clone())
        else {
            return;
        };
        let app_root = self.app_root.clone();
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let adb = AndroidAdbProvider::new_with_explicit_path(app_root, candidate.path);
            let result =
                AndroidDeviceSession::new(adb, serial.clone(), worker_cancellation.clone())
                    .and_then(|session| {
                        AndroidDiagnosticsProvider.inspect_accessibility_service_summary(
                            &session,
                            &serial,
                            &worker_cancellation,
                        )
                    })
                    .map_err(|_| "android_accessibility_probe_unavailable".to_owned());
            let _ = sender.send(AndroidDeviceEvent::AccessibilityServices(result));
        });
        self.pending = Some(receiver);
        self.active_cancellation = Some(cancellation);
        self.accessibility_services_result = None;
        self.accessibility_services_running = true;
        self.busy_message = Some("android_accessibility_probe_busy");
    }

    fn device_task_busy(&self) -> bool {
        let panels_busy = self.upstream_pending.is_some()
            || self.cleanup_panel.is_busy()
            || self.backup_panel.is_busy()
            || self.notification_panel.is_busy()
            || self.quickapp_panel.is_busy()
            || self.stay_awake_restore_panel.is_busy()
            || self.developer_shutdown_panel.is_busy();
        #[cfg(windows)]
        {
            panels_busy || self.platform_tools_panel.is_busy() || self.usb_panel.is_busy()
        }
        #[cfg(not(windows))]
        {
            panels_busy
        }
    }

    fn selected_candidate(&self) -> Option<AndroidAdbCandidate> {
        self.selected_candidate
            .and_then(|index| self.candidates.get(index))
            .filter(|candidate| candidate.usable)
            .cloned()
    }

    fn selected_serial(&self) -> Option<String> {
        self.selected_device
            .and_then(|index| self.devices.get(index))
            .and_then(|device| device.serial.clone())
    }
}

fn make_cleanad_update_session(
    app_root: PathBuf,
    adb_path: PathBuf,
    serial: String,
    cancellation: CancellationToken,
) -> Result<AndroidDeviceSession, app_core::error::AppError> {
    let adb = AndroidAdbProvider::new_with_explicit_path(app_root, adb_path);
    AndroidDeviceSession::new(adb, serial, cancellation)
}

fn render_device_check(
    ui: &mut egui::Ui,
    summary: &AndroidDeviceCheckSummary,
    language: crate::language::Language,
) {
    ui.label(format!(
        "{}: {} {}",
        crate::language::text(language, "android_device"),
        summary
            .brand
            .as_deref()
            .unwrap_or(crate::language::text(language, "android_brand_unknown")),
        summary
            .model
            .as_deref()
            .unwrap_or(crate::language::text(language, "android_model_unknown"))
    ));
    ui.label(format!(
        "{}: {} · {}: {} · {}: {}",
        crate::language::text(language, "android_version"),
        summary
            .android_release
            .as_deref()
            .unwrap_or(crate::language::text(language, "android_unknown")),
        crate::language::text(language, "android_build"),
        summary
            .build
            .as_deref()
            .unwrap_or(crate::language::text(language, "android_unknown")),
        crate::language::text(language, "android_vendor_os"),
        summary
            .vendor_os_version
            .as_deref()
            .unwrap_or(crate::language::text(language, "android_unknown"))
    ));
    ui.label(format!(
        "{}: {}",
        crate::language::text(language, "android_lock_state"),
        lock_state_label(language, summary.lock_state)
    ));
    let screen_details = summary.screen_size.map_or_else(
        || crate::language::text(language, "android_unknown").to_owned(),
        |screen| {
            format!(
                "{} × {} · {}",
                screen.width,
                screen.height,
                crate::language::text(
                    language,
                    if screen.fold_open_likely() {
                        "android_fold_open_likely"
                    } else {
                        "android_fold_not_open_likely"
                    }
                )
            )
        },
    );
    ui.label(format!(
        "{}: {screen_details}",
        crate::language::text(language, "android_fold_state_estimate")
    ));
    ui.label(format!(
        "{}: {}",
        crate::language::text(language, "android_input_injection_status"),
        input_injection_status_label(language, summary.input_injection_status)
    ));
    ui.label(format!(
        "{}: {} · {}: {}",
        crate::language::text(language, "android_developer_options"),
        summary.developer_options_enabled.map_or_else(
            || crate::language::text(language, "android_unknown"),
            |enabled| {
                crate::language::text(language, if enabled { "enabled" } else { "disabled" })
            },
        ),
        crate::language::text(language, "android_stay_awake"),
        summary.stay_on_while_plugged_in.map_or_else(
            || crate::language::text(language, "android_unknown").to_owned(),
            |value| value.to_string(),
        )
    ));
    ui.label(format!(
        "{}: {} · {}: {} · {}: {}",
        crate::language::text(language, "android_recipe_match"),
        recipe_match_label(language, summary.recipe_match),
        crate::language::text(language, "android_build_match"),
        build_match_label(language, summary.build_match),
        crate::language::text(language, "android_implementation"),
        summary.implementation.map_or_else(
            || crate::language::text(language, "android_no_matching_recipe"),
            |value| recipe_implementation_label(language, value),
        )
    ));
    ui.label(format!(
        "{}: {} · {}: {} · {}: {}",
        crate::language::text(language, "android_source_steps"),
        summary.source_step_count,
        crate::language::text(language, "android_mapped_actions"),
        summary.mapped_action_count,
        crate::language::text(language, "android_safe_mode"),
        if summary.safe_mode {
            crate::language::text(language, "enabled")
        } else {
            crate::language::text(language, "disabled")
        }
    ));
    if let Some(report) = &summary.recipe_coverage {
        ui.collapsing(crate::language::text(language, "android_recipe_preview"), |ui| {
            ui.label(format!("{} · {}", report.recipe_id, report.source_revision));
            for step in &report.steps {
                let status = match step.execution_status {
                    app_core::android_recipe::AndroidRecipeStepExecutionStatus::Unsupported => "android_recipe_unsupported",
                    app_core::android_recipe::AndroidRecipeStepExecutionStatus::Executable => "android_executable",
                };
                ui.label(format!("{}. {} · {}", step.index + 1, step.source_label, crate::language::text(language, status)));
            }
        });
    }
    ui.small(crate::language::text(language, "android_read_only_note"));
}

fn lock_state_label(
    language: crate::language::Language,
    state: AndroidDeviceLockState,
) -> &'static str {
    match state {
        AndroidDeviceLockState::Locked => crate::language::text(language, "android_lock_locked"),
        AndroidDeviceLockState::Unlocked => {
            crate::language::text(language, "android_lock_unlocked")
        }
        AndroidDeviceLockState::Unknown => crate::language::text(language, "android_unknown"),
    }
}

fn input_injection_status_label(
    language: crate::language::Language,
    status: app_core::android_diagnostics::AndroidInputInjectionStatus,
) -> &'static str {
    let key = match status {
        app_core::android_diagnostics::AndroidInputInjectionStatus::NotApplicable => {
            "android_input_injection_not_applicable"
        }
        app_core::android_diagnostics::AndroidInputInjectionStatus::NoDenialObserved => {
            "android_input_injection_no_denial"
        }
        app_core::android_diagnostics::AndroidInputInjectionStatus::Blocked => {
            "android_input_injection_blocked"
        }
        app_core::android_diagnostics::AndroidInputInjectionStatus::Unknown => {
            "android_input_injection_unknown"
        }
    };
    crate::language::text(language, key)
}

fn ui_scan_recovery_key(failure: AndroidUiScanFailureKind) -> Option<&'static str> {
    let key = match failure {
        AndroidUiScanFailureKind::DeviceLocked => "android_ui_scan_recovery_locked",
        AndroidUiScanFailureKind::DeviceLockUnverified => {
            "android_ui_scan_recovery_lock_unverified"
        }
        AndroidUiScanFailureKind::PageOwnerUnverified => "android_ui_scan_recovery_page_owner",
        AndroidUiScanFailureKind::PageChanged => "android_ui_scan_recovery_page_changed",
        AndroidUiScanFailureKind::UnsafeScrollRegion => "android_ui_scan_recovery_scroll_region",
        AndroidUiScanFailureKind::InputInjectionBlocked => "android_ui_scan_recovery_input_blocked",
        AndroidUiScanFailureKind::ScreenReaderUnavailable => {
            "android_ui_scan_recovery_screen_reader"
        }
        AndroidUiScanFailureKind::Cancelled => return None,
        AndroidUiScanFailureKind::Other => "android_ui_scan_recovery_generic",
    };
    Some(key)
}

fn recipe_match_label(
    language: crate::language::Language,
    value: AndroidStatusRecipeMatch,
) -> &'static str {
    match value {
        AndroidStatusRecipeMatch::ExactModel => {
            crate::language::text(language, "android_recipe_exact")
        }
        AndroidStatusRecipeMatch::SameBrandFallback => {
            crate::language::text(language, "android_recipe_brand_fallback")
        }
        AndroidStatusRecipeMatch::Unsupported => {
            crate::language::text(language, "android_recipe_unsupported")
        }
    }
}

fn build_match_label(
    language: crate::language::Language,
    value: AndroidStatusBuildMatch,
) -> &'static str {
    match value {
        AndroidStatusBuildMatch::Unspecified => {
            crate::language::text(language, "android_build_unspecified")
        }
        AndroidStatusBuildMatch::Matched => {
            crate::language::text(language, "android_build_matched")
        }
        AndroidStatusBuildMatch::Mismatch => {
            crate::language::text(language, "android_build_mismatch")
        }
        AndroidStatusBuildMatch::DeviceVersionUnavailable => {
            crate::language::text(language, "android_device_version_unknown")
        }
    }
}

fn recipe_implementation_label(
    language: crate::language::Language,
    value: AndroidStatusRecipeImplementation,
) -> &'static str {
    match value {
        AndroidStatusRecipeImplementation::DiagnosticOnly => {
            crate::language::text(language, "android_diagnostic_only")
        }
        AndroidStatusRecipeImplementation::PartiallyMigrated => {
            crate::language::text(language, "android_partially_migrated")
        }
        AndroidStatusRecipeImplementation::Executable => {
            crate::language::text(language, "android_executable")
        }
    }
}

fn connection_state_label(
    language: crate::language::Language,
    state: AndroidConnectionState,
) -> &'static str {
    let key = match state {
        AndroidConnectionState::Device => "android_connection_connected",
        AndroidConnectionState::Unauthorized => "android_connection_authorization",
        AndroidConnectionState::Offline => "android_connection_offline",
        AndroidConnectionState::Missing => "android_connection_missing",
        AndroidConnectionState::Unknown => "android_connection_unknown",
    };
    crate::language::text(language, key)
}

fn adb_source_label(language: crate::language::Language, source: AndroidAdbSource) -> &'static str {
    let key = match source {
        AndroidAdbSource::UserConfigured => "android_adb_source_user",
        AndroidAdbSource::Environment => "android_adb_source_environment",
        AndroidAdbSource::AdbutilsEnvironment => "android_adb_source_adbutils",
        AndroidAdbSource::AndroidSdk => "android_adb_source_sdk",
        AndroidAdbSource::SystemPath => "android_adb_source_path",
        AndroidAdbSource::ManagedCopy => "android_adb_source_managed",
    };
    crate::language::text(language, key)
}

fn android_adb_binary_name() -> &'static str {
    #[cfg(windows)]
    {
        "adb.exe"
    }
    #[cfg(not(windows))]
    {
        "adb"
    }
}

fn device_count_label(language: crate::language::Language, count: usize) -> String {
    let title = crate::language::text(language, "android_device_list");
    match language.effective() {
        crate::language::Language::SimplifiedChinese
        | crate::language::Language::TraditionalChinese => format!("{title}（共 {count} 台）"),
        _ => format!(
            "{title} ({count} {})",
            crate::language::text(language, "android_devices_total")
        ),
    }
}
