use app_core::android_device::AndroidConnectionState;
use app_core::android_quickapps::{
    AndroidLegacyQuickAppSettingBackup, AndroidQuickAppHandlerRecognition,
    AndroidQuickAppServicePlan, AndroidQuickAppServiceResult, AndroidQuickAppServiceState,
    AndroidQuickAppUsageReport, ANDROID_QUICKAPP_SERVICE_CONFIRMATION,
};
use app_core::cancellation::CancellationToken;
use app_integration::{
    AndroidAdbCandidate, AndroidAdbProvider, AndroidBackupProvider, AndroidCleanupScanner,
    AndroidDeviceSession, AndroidQuickAppServiceProvider,
};
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Clone, Copy, Eq, PartialEq)]
enum QuickAppJob {
    Inspect,
    Usage,
    PreviewDisable,
    PreviewRestore,
    #[cfg(windows)]
    PreviewLegacyRestore,
    Apply,
}

enum QuickAppEvent {
    Inspected(
        Result<
            (
                AndroidQuickAppServiceState,
                AndroidQuickAppHandlerRecognition,
            ),
            String,
        >,
    ),
    Usage(Result<AndroidQuickAppUsageReport, String>),
    Plan {
        result: Result<AndroidQuickAppServicePlan, String>,
        source_backup_id: Option<String>,
        legacy_source: Option<AndroidLegacyQuickAppSettingBackup>,
    },
    Applied {
        result: Result<AndroidQuickAppServiceResult, String>,
        state: Result<AndroidQuickAppServiceState, String>,
    },
}

#[derive(Clone, Eq, PartialEq)]
pub(super) enum AndroidQuickAppPanelAction {
    Inspect,
    ReadUsage,
    PreviewDisable,
    Apply,
    RestorePreview(String),
    #[cfg(windows)]
    LegacyRestorePreview(PathBuf),
}

#[derive(Default)]
pub(super) struct AndroidQuickAppPanel {
    pending: Option<Receiver<QuickAppEvent>>,
    cancellation: Option<CancellationToken>,
    running: Option<QuickAppJob>,
    service_state: Option<Result<AndroidQuickAppServiceState, String>>,
    handler: Option<AndroidQuickAppHandlerRecognition>,
    usage: Option<Result<AndroidQuickAppUsageReport, String>>,
    plan: Option<AndroidQuickAppServicePlan>,
    source_backup_id: Option<String>,
    legacy_source: Option<AndroidLegacyQuickAppSettingBackup>,
    confirmed: bool,
    result: Option<Result<AndroidQuickAppServiceResult, String>>,
    refreshed_state: Option<Result<AndroidQuickAppServiceState, String>>,
    backup_refresh_requested: bool,
}

impl AndroidQuickAppPanel {
    pub(super) fn poll(&mut self, context: &egui::Context) {
        let Some(receiver) = &self.pending else {
            return;
        };
        match receiver.try_recv() {
            Ok(QuickAppEvent::Inspected(result)) => {
                match result {
                    Ok((state, handler)) => {
                        self.service_state = Some(Ok(state));
                        self.handler = Some(handler);
                    }
                    Err(error) => {
                        self.service_state = Some(Err(error));
                        self.handler = None;
                    }
                }
                self.pending = None;
                self.cancellation = None;
                self.running = None;
            }
            Ok(QuickAppEvent::Usage(result)) => {
                self.usage = Some(result);
                self.pending = None;
                self.cancellation = None;
                self.running = None;
            }
            Ok(QuickAppEvent::Plan {
                result,
                source_backup_id,
                legacy_source,
            }) => {
                match result {
                    Ok(plan)
                        if plan.requires_legacy_source() == legacy_source.is_some()
                            && plan.source_backup_id() == source_backup_id.as_deref() =>
                    {
                        self.service_state = Some(Ok(if plan.expected_enabled() {
                            AndroidQuickAppServiceState::Enabled
                        } else {
                            AndroidQuickAppServiceState::Disabled
                        }));
                        self.plan = Some(plan);
                        self.source_backup_id = source_backup_id;
                        self.legacy_source = legacy_source;
                        self.confirmed = false;
                        self.result = None;
                    }
                    Ok(_) => {
                        self.plan = None;
                        self.source_backup_id = None;
                        self.legacy_source = None;
                        self.result = Some(Err(quick_app_error_key(self.running).to_owned()));
                        self.confirmed = false;
                    }
                    Err(error) => {
                        self.plan = None;
                        self.source_backup_id = None;
                        self.legacy_source = None;
                        self.result = Some(Err(error));
                        self.confirmed = false;
                    }
                }
                self.pending = None;
                self.cancellation = None;
                self.running = None;
            }
            Ok(QuickAppEvent::Applied { result, state }) => {
                self.result = Some(result);
                self.refreshed_state = Some(state.clone());
                self.service_state = Some(state);
                self.plan = None;
                self.source_backup_id = None;
                self.legacy_source = None;
                self.confirmed = false;
                self.backup_refresh_requested = true;
                self.pending = None;
                self.cancellation = None;
                self.running = None;
            }
            Err(TryRecvError::Disconnected) => {
                match self.running {
                    Some(QuickAppJob::Inspect) => {
                        self.service_state = Some(Err("android_error_quickapp_inspect".to_owned()));
                        self.handler = None;
                    }
                    Some(QuickAppJob::Usage) => {
                        self.usage = Some(Err("android_error_quickapp_usage".to_owned()));
                    }
                    Some(
                        QuickAppJob::PreviewDisable
                        | QuickAppJob::PreviewRestore
                        | QuickAppJob::Apply,
                    ) => {
                        self.result = Some(Err(quick_app_error_key(self.running).to_owned()));
                        self.plan = None;
                        self.source_backup_id = None;
                        self.legacy_source = None;
                        self.confirmed = false;
                        if self.running == Some(QuickAppJob::Apply) {
                            self.service_state =
                                Some(Err("android_error_quickapp_inspect".to_owned()));
                            self.backup_refresh_requested = true;
                        }
                    }
                    #[cfg(windows)]
                    Some(QuickAppJob::PreviewLegacyRestore) => {
                        self.result = Some(Err("android_error_quickapp_legacy_plan".to_owned()));
                        self.plan = None;
                        self.source_backup_id = None;
                        self.legacy_source = None;
                        self.confirmed = false;
                    }
                    None => {}
                }
                self.pending = None;
                self.cancellation = None;
                self.running = None;
            }
            Err(TryRecvError::Empty) => {
                context.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
    }

    pub(super) fn clear(&mut self) {
        if let Some(cancellation) = self.cancellation.take() {
            cancellation.cancel();
        }
        self.pending = None;
        self.running = None;
        self.service_state = None;
        self.handler = None;
        self.usage = None;
        self.plan = None;
        self.source_backup_id = None;
        self.legacy_source = None;
        self.confirmed = false;
        self.result = None;
        self.refreshed_state = None;
        self.backup_refresh_requested = false;
    }

    pub(super) fn is_busy(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn take_backup_refresh_requested(&mut self) -> bool {
        std::mem::take(&mut self.backup_refresh_requested)
    }

    fn start_inspect(&mut self, app_root: PathBuf, candidate: AndroidAdbCandidate, serial: String) {
        if self.pending.is_some() {
            return;
        }
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result =
                selected_device_session(app_root, candidate.path, serial, &worker_cancellation)
                    .and_then(|session| {
                        let provider = AndroidQuickAppServiceProvider;
                        let state = provider.inspect(&session)?;
                        let scanner = AndroidCleanupScanner;
                        let packages = scanner.quick_app_policy_package_names()?;
                        let handler = provider.inspect_hap_handler(&session, &packages);
                        Ok((state, handler))
                    })
                    .map_err(|_| "android_error_quickapp_inspect".to_owned());
            let _ = sender.send(QuickAppEvent::Inspected(result));
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.running = Some(QuickAppJob::Inspect);
        self.service_state = None;
        self.handler = None;
        self.plan = None;
        self.source_backup_id = None;
        self.legacy_source = None;
        self.confirmed = false;
        self.result = None;
        self.refreshed_state = None;
    }

    fn start_usage(&mut self, app_root: PathBuf, candidate: AndroidAdbCandidate, serial: String) {
        if self.pending.is_some() {
            return;
        }
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result =
                selected_device_session(app_root, candidate.path, serial, &worker_cancellation)
                    .and_then(|session| {
                        AndroidCleanupScanner
                            .inspect_quick_app_usage(&session, &worker_cancellation)
                    })
                    .map_err(|_| "android_error_quickapp_usage".to_owned());
            let _ = sender.send(QuickAppEvent::Usage(result));
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.running = Some(QuickAppJob::Usage);
        self.usage = None;
    }

    fn start_plan(
        &mut self,
        app_root: PathBuf,
        candidate: AndroidAdbCandidate,
        serial: String,
        source_backup_id: String,
    ) {
        if self.pending.is_some() {
            return;
        }
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        let worker_backup_id = source_backup_id.clone();
        std::thread::spawn(move || {
            let result =
                selected_device_session(app_root, candidate.path, serial, &worker_cancellation)
                    .and_then(|session| {
                        AndroidQuickAppServiceProvider.plan_restore(
                            &session,
                            &worker_backup_id,
                            &AndroidBackupProvider::new(),
                            &worker_cancellation,
                        )
                    })
                    .map_err(|_| "android_error_quickapp_restore_plan".to_owned());
            let _ = sender.send(QuickAppEvent::Plan {
                result,
                source_backup_id: Some(source_backup_id),
                legacy_source: None,
            });
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.running = Some(QuickAppJob::PreviewRestore);
        self.plan = None;
        self.source_backup_id = None;
        self.legacy_source = None;
        self.confirmed = false;
        self.result = None;
        self.service_state = None;
        self.handler = None;
    }

    fn start_disable_preview(
        &mut self,
        app_root: PathBuf,
        candidate: AndroidAdbCandidate,
        serial: String,
    ) {
        if self.pending.is_some() {
            return;
        }
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result =
                selected_device_session(app_root, candidate.path, serial, &worker_cancellation)
                    .and_then(|session| {
                        AndroidQuickAppServiceProvider.plan_disable(&session, &worker_cancellation)
                    })
                    .map_err(|_| "android_error_quickapp_plan".to_owned());
            let _ = sender.send(QuickAppEvent::Plan {
                result,
                source_backup_id: None,
                legacy_source: None,
            });
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.running = Some(QuickAppJob::PreviewDisable);
        self.plan = None;
        self.source_backup_id = None;
        self.legacy_source = None;
        self.confirmed = false;
        self.result = None;
        self.service_state = None;
        self.handler = None;
    }

    #[cfg(windows)]
    fn start_legacy_preview(
        &mut self,
        app_root: PathBuf,
        candidate: AndroidAdbCandidate,
        serial: String,
        selected_path: PathBuf,
    ) {
        if self.pending.is_some() {
            return;
        }
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        let worker_serial = serial.clone();
        std::thread::spawn(move || {
            let backups = AndroidBackupProvider::new();
            let source = backups.read_legacy_quickapp_setting_backup(
                &selected_path,
                &worker_serial,
                &worker_cancellation,
            );
            let result = source.and_then(|source| {
                selected_device_session(app_root, candidate.path, serial, &worker_cancellation)
                    .and_then(|session| {
                        AndroidQuickAppServiceProvider
                            .plan_restore_legacy(&session, &source, &worker_cancellation)
                            .map(|plan| (plan, source))
                    })
            });
            let (result, legacy_source) = match result {
                Ok((plan, source)) => (Ok(plan), Some(source)),
                Err(_) => (Err("android_error_quickapp_legacy_plan".to_owned()), None),
            };
            let _ = sender.send(QuickAppEvent::Plan {
                result,
                source_backup_id: None,
                legacy_source,
            });
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.running = Some(QuickAppJob::PreviewLegacyRestore);
        self.plan = None;
        self.source_backup_id = None;
        self.legacy_source = None;
        self.confirmed = false;
        self.result = None;
        self.service_state = None;
        self.handler = None;
    }

    fn start_apply(&mut self, app_root: PathBuf, candidate: AndroidAdbCandidate, serial: String) {
        if self.pending.is_some() || !self.confirmed {
            return;
        }
        let Some(plan) = self.plan.clone() else {
            return;
        };
        if !plan.requires_confirmation() {
            return;
        }
        let source_backup_id = self.source_backup_id.clone();
        let legacy_source = self.legacy_source.clone();
        if plan.requires_legacy_source() != legacy_source.is_some()
            || plan.source_backup_id() != source_backup_id.as_deref()
        {
            return;
        }
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let backups = AndroidBackupProvider::new();
            let inspect_app_root = app_root.clone();
            let inspect_adb_path = candidate.path.clone();
            let inspect_serial = serial.clone();
            let result =
                selected_device_session(app_root, candidate.path, serial, &worker_cancellation)
                    .and_then(|session| match legacy_source.as_ref() {
                        Some(source) => AndroidQuickAppServiceProvider.apply_legacy_plan(
                            &session,
                            &plan,
                            source,
                            ANDROID_QUICKAPP_SERVICE_CONFIRMATION,
                            &backups,
                            &worker_cancellation,
                        ),
                        None => AndroidQuickAppServiceProvider.apply_plan(
                            &session,
                            &plan,
                            ANDROID_QUICKAPP_SERVICE_CONFIRMATION,
                            &backups,
                            &worker_cancellation,
                        ),
                    })
                    .map_err(|_| "android_error_quickapp_apply".to_owned());
            let state = selected_device_session(
                inspect_app_root,
                inspect_adb_path,
                inspect_serial,
                &worker_cancellation,
            )
            .and_then(|session| AndroidQuickAppServiceProvider.inspect(&session))
            .map_err(|_| "android_error_quickapp_inspect".to_owned());
            let _ = sender.send(QuickAppEvent::Applied { result, state });
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.running = Some(QuickAppJob::Apply);
        self.plan = None;
        self.source_backup_id = None;
        self.legacy_source = None;
        self.confirmed = false;
        self.result = None;
        self.refreshed_state = None;
        self.handler = None;
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        language: crate::language::Language,
        actions_enabled: bool,
    ) -> Option<AndroidQuickAppPanelAction> {
        ui.add_space(12.0);
        ui.separator();
        ui.strong(crate::language::text(language, "android_quickapp_title"));
        ui.small(crate::language::text(language, "android_quickapp_privacy"));
        let busy = self.pending.is_some();
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    actions_enabled && !busy,
                    egui::Button::new(crate::language::text(language, "android_quickapp_inspect")),
                )
                .clicked()
            {
                action = Some(AndroidQuickAppPanelAction::Inspect);
            }
            if ui
                .add_enabled(
                    actions_enabled && !busy,
                    egui::Button::new(crate::language::text(
                        language,
                        "android_quickapp_usage_read",
                    )),
                )
                .clicked()
            {
                action = Some(AndroidQuickAppPanelAction::ReadUsage);
            }
            if let Some(cancellation) = &self.cancellation {
                if ui
                    .button(crate::language::text(language, "android_cancel_task"))
                    .clicked()
                {
                    cancellation.cancel();
                }
            }
        });
        if let Some(job) = self.running {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::language::text(language, quick_app_loading_key(job)));
            });
        }
        if let Some(state) = &self.service_state {
            match state {
                Ok(state) => {
                    ui.label(format!(
                        "{}: {}",
                        crate::language::text(language, "android_quickapp_service_state"),
                        crate::language::text(language, quick_app_state_key(*state))
                    ));
                    if let Some(handler) = self.handler {
                        ui.label(format!(
                            "{}: {}",
                            crate::language::text(language, "android_quickapp_handler"),
                            crate::language::text(language, quick_app_handler_key(handler))
                        ));
                    }
                }
                Err(error) => {
                    ui.colored_label(
                        app_material::warning(),
                        crate::language::text(language, error),
                    );
                }
            }
        } else {
            ui.small(crate::language::text(
                language,
                "android_quickapp_not_inspected",
            ));
        }
        ui.small(crate::language::text(
            language,
            "android_quickapp_handler_scope",
        ));

        if let Some(usage) = &self.usage {
            match usage {
                Ok(report) => {
                    ui.separator();
                    ui.strong(crate::language::text(
                        language,
                        "android_quickapp_usage_title",
                    ));
                    for item in &report.items {
                        let name = crate::android_cleanup_panel::component_name_for_package(
                            &item.package_name,
                            language,
                        )
                        .unwrap_or_else(|| item.package_name.clone());
                        let value = match item.activity_resumed_count {
                            Some(count) => format!(
                                "{name}: {} {count}",
                                crate::language::text(
                                    language,
                                    "android_quickapp_usage_event_count"
                                )
                            ),
                            None => format!(
                                "{name}: {}",
                                crate::language::text(language, "android_quickapp_usage_unknown")
                            ),
                        };
                        ui.small(value);
                    }
                    if !report.has_observed_events() {
                        ui.small(crate::language::text(
                            language,
                            "android_quickapp_usage_no_events",
                        ));
                    }
                }
                Err(error) => {
                    ui.colored_label(
                        app_material::warning(),
                        crate::language::text(language, error),
                    );
                }
            }
        }

        let can_disable = self
            .service_state
            .as_ref()
            .and_then(|state| state.as_ref().ok())
            .is_some_and(|state| *state == AndroidQuickAppServiceState::Enabled);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    actions_enabled && !busy && can_disable,
                    egui::Button::new(crate::language::text(
                        language,
                        "android_quickapp_preview_disable",
                    )),
                )
                .clicked()
            {
                action = Some(AndroidQuickAppPanelAction::PreviewDisable);
            }
            #[cfg(windows)]
            if ui
                .add_enabled(
                    actions_enabled && !busy,
                    egui::Button::new(crate::language::text(
                        language,
                        "android_quickapp_legacy_restore",
                    )),
                )
                .clicked()
            {
                let legacy_root = std::env::var_os("APPDATA")
                    .map(PathBuf::from)
                    .map(|path| path.join("AndroidAdCleaner").join("backups"))
                    .filter(|path| path.is_dir());
                let mut dialog =
                    rfd::FileDialog::new().add_filter("quickapp-setting.json", &["json"]);
                if let Some(root) = legacy_root {
                    dialog = dialog.set_directory(root);
                }
                if let Some(path) = dialog.pick_file() {
                    action = Some(AndroidQuickAppPanelAction::LegacyRestorePreview(path));
                }
            }
        });

        if let Some(plan) = &self.plan {
            ui.separator();
            ui.strong(crate::language::text(
                language,
                "android_quickapp_plan_title",
            ));
            ui.label(format!(
                "{}: {} → {}",
                crate::language::text(language, "android_quickapp_target_state"),
                crate::language::text(
                    language,
                    if plan.expected_enabled() {
                        "android_quickapp_state_enabled"
                    } else {
                        "android_quickapp_state_disabled"
                    }
                ),
                crate::language::text(
                    language,
                    if plan.desired_enabled() {
                        "android_quickapp_state_enabled"
                    } else {
                        "android_quickapp_state_disabled"
                    }
                )
            ));
            if let Some(backup_id) = &self.source_backup_id {
                ui.small(format!(
                    "{}: {backup_id}",
                    crate::language::text(language, "android_quickapp_source_backup")
                ));
            } else if self.legacy_source.is_some() {
                ui.small(crate::language::text(
                    language,
                    "android_quickapp_legacy_source",
                ));
            }
            if plan.force_stop_required() {
                ui.colored_label(
                    app_material::warning(),
                    crate::language::text(language, "android_quickapp_force_stop_warning"),
                );
            }
            if !plan.requires_confirmation() {
                ui.small(crate::language::text(
                    language,
                    "android_quickapp_no_changes",
                ));
            } else {
                ui.add_enabled_ui(!busy, |ui| {
                    ui.checkbox(
                        &mut self.confirmed,
                        crate::language::text(language, "android_quickapp_confirm"),
                    )
                });
                if ui
                    .add_enabled(
                        actions_enabled && !busy && self.confirmed,
                        egui::Button::new(crate::language::text(
                            language,
                            "android_quickapp_apply",
                        )),
                    )
                    .clicked()
                {
                    action = Some(AndroidQuickAppPanelAction::Apply);
                }
            }
        }

        if let Some(result) = &self.result {
            match result {
                Ok(result) => {
                    let severity = if result.force_stopped == Some(false) {
                        app_material::warning()
                    } else {
                        app_material::success()
                    };
                    ui.colored_label(
                        severity,
                        format!(
                            "{}: {} · {}: {}",
                            crate::language::text(language, "android_quickapp_apply_result"),
                            crate::language::text(
                                language,
                                if result.service_enabled {
                                    "android_quickapp_state_enabled"
                                } else {
                                    "android_quickapp_state_disabled"
                                }
                            ),
                            crate::language::text(language, "android_quickapp_backup"),
                            result
                                .backup_id
                                .as_deref()
                                .map(str::to_owned)
                                .unwrap_or_else(|| {
                                    crate::language::text(
                                        language,
                                        "android_quickapp_no_backup_needed",
                                    )
                                    .to_owned()
                                })
                        ),
                    );
                    if result.force_stopped == Some(false) {
                        ui.colored_label(
                            app_material::warning(),
                            crate::language::text(language, "android_quickapp_force_stop_failed"),
                        );
                    }
                }
                Err(error) => {
                    ui.colored_label(
                        app_material::error(),
                        crate::language::text(language, error),
                    );
                }
            }
            if let Some(state) = &self.refreshed_state {
                if let Err(error) = state {
                    ui.colored_label(
                        app_material::warning(),
                        crate::language::text(language, error),
                    );
                }
            }
        }
        action
    }

    pub(super) fn apply_action(
        &mut self,
        action: AndroidQuickAppPanelAction,
        app_root: PathBuf,
        candidate: AndroidAdbCandidate,
        serial: String,
    ) {
        match action {
            AndroidQuickAppPanelAction::Inspect => self.start_inspect(app_root, candidate, serial),
            AndroidQuickAppPanelAction::ReadUsage => self.start_usage(app_root, candidate, serial),
            AndroidQuickAppPanelAction::PreviewDisable => {
                self.start_disable_preview(app_root, candidate, serial)
            }
            AndroidQuickAppPanelAction::Apply => self.start_apply(app_root, candidate, serial),
            AndroidQuickAppPanelAction::RestorePreview(backup_id) => {
                self.start_plan(app_root, candidate, serial, backup_id)
            }
            #[cfg(windows)]
            AndroidQuickAppPanelAction::LegacyRestorePreview(path) => {
                self.start_legacy_preview(app_root, candidate, serial, path)
            }
        }
    }
}

fn selected_device_session(
    app_root: PathBuf,
    adb_path: PathBuf,
    serial: String,
    cancellation: &CancellationToken,
) -> Result<AndroidDeviceSession, app_core::error::AppError> {
    let adb = AndroidAdbProvider::new_with_explicit_path(app_root, adb_path);
    let devices = adb.list_devices(cancellation)?;
    if !devices.iter().any(|device| {
        device.serial == serial && device.connection_state == AndroidConnectionState::Device
    }) {
        return Err(app_core::error::AppError::new(
            "The selected Android device is disconnected or unauthorized.",
        ));
    }
    AndroidDeviceSession::new(adb, serial, cancellation.clone())
}

fn quick_app_state_key(state: AndroidQuickAppServiceState) -> &'static str {
    match state {
        AndroidQuickAppServiceState::Enabled => "android_quickapp_state_enabled",
        AndroidQuickAppServiceState::Disabled => "android_quickapp_state_disabled",
        AndroidQuickAppServiceState::ComponentNotInstalled => {
            "android_quickapp_state_component_missing"
        }
        AndroidQuickAppServiceState::UnsupportedBrand => "android_quickapp_state_unsupported",
        AndroidQuickAppServiceState::Unknown => "android_quickapp_state_unknown",
    }
}

fn quick_app_handler_key(handler: AndroidQuickAppHandlerRecognition) -> &'static str {
    match handler {
        AndroidQuickAppHandlerRecognition::Recognized => "android_quickapp_handler_recognized",
        AndroidQuickAppHandlerRecognition::NotRecognized => {
            "android_quickapp_handler_not_recognized"
        }
        AndroidQuickAppHandlerRecognition::Unknown => "android_quickapp_handler_unknown",
    }
}

fn quick_app_loading_key(job: QuickAppJob) -> &'static str {
    match job {
        QuickAppJob::Inspect => "android_quickapp_inspecting",
        QuickAppJob::Usage => "android_quickapp_usage_loading",
        QuickAppJob::PreviewDisable => "android_quickapp_preview_loading",
        QuickAppJob::PreviewRestore => "android_quickapp_restore_loading",
        #[cfg(windows)]
        QuickAppJob::PreviewLegacyRestore => "android_quickapp_legacy_loading",
        QuickAppJob::Apply => "android_quickapp_apply_loading",
    }
}

fn quick_app_error_key(job: Option<QuickAppJob>) -> &'static str {
    match job {
        Some(QuickAppJob::Usage) => "android_error_quickapp_usage",
        Some(QuickAppJob::PreviewRestore) => "android_error_quickapp_restore_plan",
        #[cfg(windows)]
        Some(QuickAppJob::PreviewLegacyRestore) => "android_error_quickapp_legacy_plan",
        Some(QuickAppJob::Apply) => "android_error_quickapp_apply",
        Some(QuickAppJob::PreviewDisable) => "android_error_quickapp_plan",
        Some(QuickAppJob::Inspect) | None => "android_error_quickapp_inspect",
    }
}
