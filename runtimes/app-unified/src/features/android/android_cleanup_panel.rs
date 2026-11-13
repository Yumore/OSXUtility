use app_core::android_cleanup::{
    AndroidCleanupActionResult, AndroidCleanupComponent, AndroidCleanupComponentKind,
    AndroidCleanupPlan, AndroidCleanupSkipReason, AndroidCleanupSkippedRecordKind,
    AndroidObservedState,
};
use app_core::cancellation::CancellationToken;
use app_integration::{
    AndroidAdbCandidate, AndroidAdbProvider, AndroidBackupProvider, AndroidCleanupScanner,
    AndroidDeviceSession,
};
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

enum AndroidCleanupEvent {
    Components(Result<Vec<AndroidCleanupComponent>, String>),
    Plan(Result<AndroidCleanupPlan, String>),
    Applied {
        result: Result<AndroidCleanupActionResult, String>,
        components: Option<Result<Vec<AndroidCleanupComponent>, String>>,
    },
}

#[derive(Clone, Eq, PartialEq)]
pub(super) enum AndroidCleanupPanelAction {
    Scan,
    Preview,
    Apply,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum AndroidCleanupJob {
    Scan,
    Preview,
    RestorePreview,
    #[cfg(windows)]
    LegacyRestorePreview,
    Apply,
}

#[derive(Default)]
pub(super) struct AndroidCleanupPanel {
    pending: Option<Receiver<AndroidCleanupEvent>>,
    cancellation: Option<CancellationToken>,
    result: Option<Result<Vec<AndroidCleanupComponent>, String>>,
    selected_packages: std::collections::BTreeSet<String>,
    pending_plan: Option<AndroidCleanupPlan>,
    confirmed: bool,
    action_result: Option<Result<AndroidCleanupActionResult, String>>,
    running_action: Option<AndroidCleanupJob>,
    plan_is_restore: bool,
}

impl AndroidCleanupPanel {
    pub(super) fn poll(&mut self, context: &egui::Context) {
        let Some(receiver) = &self.pending else {
            return;
        };
        match receiver.try_recv() {
            Ok(AndroidCleanupEvent::Components(result)) => {
                self.result = Some(result);
                self.pending = None;
                self.cancellation = None;
                self.running_action = None;
            }
            Ok(AndroidCleanupEvent::Plan(result)) => {
                self.pending_plan = result.ok();
                if self.pending_plan.is_none() {
                    self.action_result = Some(Err(match self.running_action {
                        Some(AndroidCleanupJob::RestorePreview) => {
                            "android_error_cleanup_restore_plan".to_owned()
                        }
                        #[cfg(windows)]
                        Some(AndroidCleanupJob::LegacyRestorePreview) => {
                            "android_error_cleanup_legacy_restore_plan".to_owned()
                        }
                        _ => "android_error_cleanup_plan".to_owned(),
                    }));
                }
                self.plan_is_restore =
                    self.running_action == Some(AndroidCleanupJob::RestorePreview);
                #[cfg(windows)]
                {
                    self.plan_is_restore |=
                        self.running_action == Some(AndroidCleanupJob::LegacyRestorePreview);
                }
                self.confirmed = false;
                self.pending = None;
                self.cancellation = None;
                self.running_action = None;
            }
            Ok(AndroidCleanupEvent::Applied { result, components }) => {
                if let Some(components) = components {
                    self.result = Some(components);
                }
                self.action_result = Some(result);
                self.selected_packages.clear();
                self.pending_plan = None;
                self.confirmed = false;
                self.plan_is_restore = false;
                self.pending = None;
                self.cancellation = None;
                self.running_action = None;
            }
            Err(TryRecvError::Disconnected) => {
                self.action_result = Some(Err(match self.running_action {
                    Some(AndroidCleanupJob::Preview) => "android_error_cleanup_plan".to_owned(),
                    Some(AndroidCleanupJob::RestorePreview) => {
                        "android_error_cleanup_restore_plan".to_owned()
                    }
                    #[cfg(windows)]
                    Some(AndroidCleanupJob::LegacyRestorePreview) => {
                        "android_error_cleanup_legacy_restore_plan".to_owned()
                    }
                    Some(AndroidCleanupJob::Apply) => "android_error_cleanup_apply".to_owned(),
                    _ => "android_error_component_scan".to_owned(),
                }));
                if self.running_action == Some(AndroidCleanupJob::Scan)
                    || self.running_action.is_none()
                {
                    self.result = Some(Err("android_error_component_scan".to_owned()));
                }
                self.pending_plan = None;
                self.confirmed = false;
                self.pending = None;
                self.cancellation = None;
                self.running_action = None;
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
        self.result = None;
        self.selected_packages.clear();
        self.pending_plan = None;
        self.confirmed = false;
        self.action_result = None;
        self.running_action = None;
        self.plan_is_restore = false;
    }

    pub(super) fn is_busy(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn start_scan(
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
            let adb = AndroidAdbProvider::new_with_explicit_path(app_root, candidate.path);
            let result = adb
                .list_devices(&worker_cancellation)
                .and_then(|devices| {
                    devices
                        .into_iter()
                        .any(|device| {
                            device.serial == serial
                                && device.connection_state
                                    == app_core::android_device::AndroidConnectionState::Device
                        })
                        .then_some(())
                        .ok_or_else(|| {
                            app_core::error::AppError::new(
                                "The selected Android device is disconnected or unauthorized.",
                            )
                        })?;
                    let session =
                        AndroidDeviceSession::new(adb, serial, worker_cancellation.clone())?;
                    AndroidCleanupScanner.scan_components(&session, &worker_cancellation)
                })
                .map_err(|_| "android_error_component_scan".to_owned());
            let _ = sender.send(AndroidCleanupEvent::Components(result));
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.result = None;
        self.selected_packages.clear();
        self.pending_plan = None;
        self.confirmed = false;
        self.action_result = None;
        self.running_action = Some(AndroidCleanupJob::Scan);
        self.plan_is_restore = false;
    }

    pub(super) fn selected_packages(&self) -> Vec<String> {
        self.selected_packages.iter().cloned().collect()
    }

    pub(super) fn start_preview(
        &mut self,
        app_root: PathBuf,
        candidate: AndroidAdbCandidate,
        serial: String,
        package_names: Vec<String>,
    ) {
        if self.pending.is_some() || package_names.is_empty() {
            return;
        }
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result =
                selected_device_session(app_root, candidate.path, serial, &worker_cancellation)
                    .and_then(|session| {
                        AndroidCleanupScanner.plan_suspend(
                            &session,
                            &package_names,
                            &worker_cancellation,
                        )
                    })
                    .map_err(|_| "android_error_cleanup_plan".to_owned());
            let _ = sender.send(AndroidCleanupEvent::Plan(result));
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.running_action = Some(AndroidCleanupJob::Preview);
        self.pending_plan = None;
        self.confirmed = false;
        self.action_result = None;
        self.plan_is_restore = false;
    }

    pub(super) fn start_restore_preview(
        &mut self,
        app_root: PathBuf,
        candidate: AndroidAdbCandidate,
        serial: String,
        backup_id: String,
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
                        AndroidCleanupScanner.plan_restore(
                            &session,
                            &backup_id,
                            &AndroidBackupProvider::new(),
                            &worker_cancellation,
                        )
                    })
                    .map_err(|_| "android_error_cleanup_restore_plan".to_owned());
            let _ = sender.send(AndroidCleanupEvent::Plan(result));
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.running_action = Some(AndroidCleanupJob::RestorePreview);
        self.pending_plan = None;
        self.confirmed = false;
        self.action_result = None;
        self.plan_is_restore = true;
    }

    #[cfg(windows)]
    pub(super) fn start_legacy_restore_preview(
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
        std::thread::spawn(move || {
            let result =
                selected_device_session(app_root, candidate.path, serial, &worker_cancellation)
                    .and_then(|session| {
                        let provider = AndroidBackupProvider::new();
                        let source = provider
                            .read_legacy_suspended_backup(&selected_path, &worker_cancellation)?;
                        AndroidCleanupScanner.plan_restore_legacy(
                            &session,
                            &source,
                            &worker_cancellation,
                        )
                    })
                    .map_err(|_| "android_error_cleanup_legacy_restore_plan".to_owned());
            let _ = sender.send(AndroidCleanupEvent::Plan(result));
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.running_action = Some(AndroidCleanupJob::LegacyRestorePreview);
        self.pending_plan = None;
        self.confirmed = false;
        self.action_result = None;
        self.plan_is_restore = true;
    }

    pub(super) fn start_apply(
        &mut self,
        app_root: PathBuf,
        candidate: AndroidAdbCandidate,
        serial: String,
    ) {
        let Some(plan) = self.pending_plan.clone() else {
            return;
        };
        if self.pending.is_some() || !self.confirmed || plan.changes.is_empty() {
            return;
        }
        let worker_candidate = candidate.clone();
        let worker_serial = serial.clone();
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = selected_device_session(
                app_root.clone(),
                candidate.path,
                serial,
                &worker_cancellation,
            )
            .and_then(|session| {
                AndroidCleanupScanner.apply_plan(
                    &session,
                    plan,
                    true,
                    &AndroidBackupProvider::new(),
                    &worker_cancellation,
                    |_, _| {},
                )
            })
            .map_err(|_| "android_error_cleanup_apply".to_owned());
            let components = if worker_cancellation.is_cancelled() {
                None
            } else {
                Some(
                    selected_device_session(
                        app_root,
                        worker_candidate.path,
                        worker_serial,
                        &worker_cancellation,
                    )
                    .and_then(|session| {
                        AndroidCleanupScanner.scan_components(&session, &worker_cancellation)
                    })
                    .map_err(|_| "android_error_component_scan".to_owned()),
                )
            };
            let _ = sender.send(AndroidCleanupEvent::Applied { result, components });
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.running_action = Some(AndroidCleanupJob::Apply);
        self.action_result = None;
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        language: crate::language::Language,
        scan_enabled: bool,
    ) -> Option<AndroidCleanupPanelAction> {
        ui.add_space(12.0);
        ui.separator();
        ui.strong(crate::language::text(
            language,
            "android_cleanup_scan_title",
        ));
        ui.small(crate::language::text(
            language,
            "android_cleanup_scan_disclaimer",
        ));
        let scan_clicked = ui
            .add_enabled(
                scan_enabled && self.pending.is_none(),
                egui::Button::new(crate::language::text(
                    language,
                    "android_cleanup_scan_start",
                )),
            )
            .clicked();
        if let Some(cancellation) = &self.cancellation {
            if ui
                .button(crate::language::text(language, "android_cancel_task"))
                .clicked()
            {
                cancellation.cancel();
            }
        }
        let mut selection_changed = false;
        if let Some(result) = &self.result {
            match result {
                Ok(components) if components.is_empty() => {
                    ui.small(crate::language::text(
                        language,
                        "android_cleanup_scan_empty",
                    ));
                }
                Ok(components) => {
                    ui.small(format!(
                        "{}: {}",
                        crate::language::text(language, "android_cleanup_scan_count"),
                        components.len()
                    ));
                    egui::ScrollArea::vertical()
                        .id_salt("android_cleanup_scan_results")
                        .max_height(240.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for component in components {
                                ui.group(|ui| {
                                    let name = component_name(component, language);
                                    let can_suspend = component.suspension_supported
                                        && component.state == AndroidObservedState::Enabled;
                                    if can_suspend {
                                        let mut selected = self
                                            .selected_packages
                                            .contains(&component.package_name);
                                        if ui
                                            .add_enabled_ui(self.pending.is_none(), |ui| {
                                                ui.checkbox(&mut selected, &name)
                                            })
                                            .inner
                                            .changed()
                                        {
                                            if selected {
                                                self.selected_packages
                                                    .insert(component.package_name.clone());
                                            } else {
                                                self.selected_packages
                                                    .remove(&component.package_name);
                                            }
                                            selection_changed = true;
                                        }
                                    } else {
                                        ui.strong(&name);
                                    }
                                    ui.label(format!(
                                        "{} · {}",
                                        component_kind_label(component.kind, language),
                                        component_state_label(component.state, language)
                                    ));
                                    if name != component.package_name.as_str() {
                                        ui.small(component.package_name.as_str());
                                    }
                                    ui.small(format!(
                                        "{}: {}",
                                        crate::language::text(
                                            language,
                                            "android_cleanup_scan_running"
                                        ),
                                        component_running_label(component.running, language)
                                    ));
                                    ui.colored_label(
                                        if component.suspension_supported {
                                            app_material::success()
                                        } else {
                                            app_material::warning()
                                        },
                                        crate::language::text(
                                            language,
                                            if component.suspension_supported {
                                                "android_cleanup_scan_policy_supported"
                                            } else {
                                                "android_cleanup_scan_status_only"
                                            },
                                        ),
                                    );
                                });
                            }
                        });
                }
                Err(error) => {
                    ui.colored_label(
                        app_material::error(),
                        crate::language::text(language, error),
                    );
                }
            }
        }
        if selection_changed {
            self.pending_plan = None;
            self.confirmed = false;
            self.action_result = None;
            self.plan_is_restore = false;
        }
        if let Some(result) = &self.action_result {
            match result {
                Ok(result) => {
                    ui.label(format!(
                        "{}: {} · {}: {} · {}: {}",
                        crate::language::text(language, "android_cleanup_completed"),
                        result.completed.len(),
                        crate::language::text(language, "android_cleanup_failed"),
                        result.failed.len(),
                        crate::language::text(language, "android_cleanup_backup_id"),
                        result.backup_id
                    ));
                    if result.cancelled {
                        ui.colored_label(
                            app_material::warning(),
                            crate::language::text(language, "android_cleanup_cancelled_partial"),
                        );
                    } else if !result.failed.is_empty() || !result.warnings.is_empty() {
                        ui.colored_label(
                            app_material::warning(),
                            crate::language::text(language, "android_cleanup_partial_warning"),
                        );
                    }
                    for (package_name, error) in result.failed.iter().take(10) {
                        let name = component_name_for_package(package_name, language)
                            .unwrap_or_else(|| package_name.clone());
                        ui.colored_label(app_material::error(), format!("{name}: {error}"));
                    }
                    for warning in result.warnings.iter().take(5) {
                        ui.colored_label(app_material::warning(), warning);
                    }
                    if result.failed.len() > 10 || result.warnings.len() > 5 {
                        ui.small(crate::language::text(
                            language,
                            "android_cleanup_result_more",
                        ));
                    }
                }
                Err(error) => {
                    ui.colored_label(
                        app_material::error(),
                        crate::language::text(language, error),
                    );
                }
            }
        }
        if self.pending.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::language::text(
                    language,
                    match self.running_action {
                        Some(AndroidCleanupJob::Preview) => "android_cleanup_preview_loading",
                        Some(AndroidCleanupJob::RestorePreview) => {
                            "android_cleanup_restore_loading"
                        }
                        #[cfg(windows)]
                        Some(AndroidCleanupJob::LegacyRestorePreview) => {
                            "android_cleanup_legacy_restore_loading"
                        }
                        Some(AndroidCleanupJob::Apply) => "android_cleanup_apply_loading",
                        _ => "android_cleanup_scan_loading",
                    },
                ));
            });
        }
        let mut action = scan_clicked.then_some(AndroidCleanupPanelAction::Scan);
        if let Some(components) = self.result.as_ref().and_then(|result| result.as_ref().ok()) {
            let eligible = components.iter().any(|component| {
                component.suspension_supported
                    && component.state == AndroidObservedState::Enabled
                    && self.selected_packages.contains(&component.package_name)
            });
            if ui
                .add_enabled(
                    eligible && scan_enabled && self.pending.is_none(),
                    egui::Button::new(crate::language::text(
                        language,
                        "android_cleanup_preview_selected",
                    )),
                )
                .clicked()
            {
                action = Some(AndroidCleanupPanelAction::Preview);
            }
        }
        if let Some(plan) = &self.pending_plan {
            ui.separator();
            ui.strong(crate::language::text(
                language,
                if self.plan_is_restore {
                    "android_cleanup_restore_preview_title"
                } else {
                    "android_cleanup_preview_title"
                },
            ));
            if let Some(backup_id) = &plan.source_backup_id {
                ui.small(format!(
                    "{}: {backup_id}",
                    crate::language::text(language, "android_cleanup_source_backup")
                ));
            } else if plan.unbound_legacy_source {
                ui.small(crate::language::text(
                    language,
                    "android_cleanup_legacy_restore_source",
                ));
            }
            for warning in &plan.warnings {
                let message = match warning.as_str() {
                    "本系统不支持 MSA 联网限制接口；组件仍可挂起，但联网广告限制未执行。" => {
                        crate::language::text(language, "android_cleanup_msa_unsupported")
                    }
                    "旧版 suspended.txt 不含设备绑定；执行前请确认该文件属于当前连接的手机。" => {
                        crate::language::text(language, "android_cleanup_legacy_restore_unbound")
                    }
                    "旧备份未记录 MSA 联网原值；MSA 包已跳过，联网设置不会被修改。" => {
                        crate::language::text(language, "android_cleanup_legacy_restore_msa")
                    }
                    _ => warning,
                };
                ui.colored_label(app_material::warning(), message);
            }
            if !plan.skipped.is_empty() {
                ui.small(format!(
                    "{}: {}",
                    crate::language::text(language, "android_cleanup_skipped"),
                    plan.skipped.len()
                ));
                egui::ScrollArea::vertical()
                    .id_salt("android_cleanup_skipped_reasons")
                    .max_height(120.0)
                    .show_rows(ui, 20.0, plan.skipped.len(), |ui, rows| {
                        for index in rows {
                            let item = &plan.skipped[index];
                            let name = item
                                .package_name
                                .as_deref()
                                .and_then(|package| component_name_for_package(package, language))
                                .or_else(|| item.display_name.clone())
                                .or_else(|| item.package_name.clone())
                                .or_else(|| {
                                    item.record_kind.map(|kind| {
                                        crate::language::text(
                                            language,
                                            skipped_record_kind_key(kind),
                                        )
                                        .to_owned()
                                    })
                                })
                                .unwrap_or_else(|| {
                                    crate::language::text(language, "android_cleanup_skipped_other")
                                        .to_owned()
                                });
                            ui.small(format!(
                                "{name}: {}",
                                crate::language::text(language, skipped_reason_key(item.reason),)
                            ));
                        }
                    });
            }
            if plan.changes.is_empty() {
                ui.small(crate::language::text(
                    language,
                    "android_cleanup_preview_empty",
                ));
            } else {
                for change in &plan.changes {
                    let name = component_name_for_package(&change.package_name, language)
                        .unwrap_or_else(|| change.display_name.clone());
                    ui.label(format!(
                        "{name} · {} → {}",
                        component_state_label(change.expected_state, language),
                        crate::language::text(
                            language,
                            if change.desired_suspended {
                                "android_cleanup_action_suspend"
                            } else {
                                "android_cleanup_action_resume"
                            }
                        )
                    ));
                    if let Some(network) = &change.network_access {
                        ui.small(crate::language::text(
                            language,
                            if network.desired_enabled {
                                "android_cleanup_msa_network_allow"
                            } else {
                                "android_cleanup_msa_network_block"
                            },
                        ));
                    }
                }
            }
            if !plan.changes.is_empty() {
                ui.add_enabled_ui(self.pending.is_none(), |ui| {
                    ui.checkbox(
                        &mut self.confirmed,
                        crate::language::text(
                            language,
                            if plan.unbound_legacy_source {
                                "android_cleanup_confirm_legacy_restore"
                            } else if self.plan_is_restore {
                                "android_cleanup_confirm_restore"
                            } else {
                                "android_cleanup_confirm"
                            },
                        ),
                    )
                });
                if ui
                    .add_enabled(
                        self.confirmed && scan_enabled && self.pending.is_none(),
                        egui::Button::new(crate::language::text(
                            language,
                            if self.plan_is_restore {
                                "android_cleanup_apply_restore"
                            } else {
                                "android_cleanup_apply"
                            },
                        )),
                    )
                    .clicked()
                {
                    action = Some(AndroidCleanupPanelAction::Apply);
                }
            }
        }
        action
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
        device.serial == serial
            && device.connection_state == app_core::android_device::AndroidConnectionState::Device
    }) {
        return Err(app_core::error::AppError::new(
            "The selected Android device is disconnected or unauthorized.",
        ));
    }
    AndroidDeviceSession::new(adb, serial, cancellation.clone())
}

fn component_name(
    component: &AndroidCleanupComponent,
    language: crate::language::Language,
) -> String {
    component_name_for_package(&component.package_name, language)
        .unwrap_or_else(|| component.package_name.clone())
}

fn skipped_reason_key(reason: AndroidCleanupSkipReason) -> &'static str {
    match reason {
        AndroidCleanupSkipReason::AlreadySuspended => "android_cleanup_skip_already_suspended",
        AndroidCleanupSkipReason::Disabled => "android_cleanup_skip_disabled",
        AndroidCleanupSkipReason::NotInCurrentPolicy => "android_cleanup_skip_not_in_policy",
        AndroidCleanupSkipReason::NotInstalled => "android_cleanup_skip_not_installed",
        AndroidCleanupSkipReason::NotTested => "android_cleanup_skip_not_tested",
        AndroidCleanupSkipReason::ProtectedByPolicy => "android_cleanup_skip_protected",
        AndroidCleanupSkipReason::BlockedByPolicy => "android_cleanup_skip_blocked",
        AndroidCleanupSkipReason::AlreadyAtBackupState => "android_cleanup_skip_already_at_backup",
        AndroidCleanupSkipReason::UnsupportedBackupRecord => {
            "android_cleanup_skip_unsupported_record"
        }
        AndroidCleanupSkipReason::LegacyMsaNetworkStateUnknown => {
            "android_cleanup_skip_legacy_msa_unknown"
        }
    }
}

fn skipped_record_kind_key(kind: AndroidCleanupSkippedRecordKind) -> &'static str {
    match kind {
        AndroidCleanupSkippedRecordKind::UiToggle => "android_cleanup_record_ui_toggle",
        AndroidCleanupSkippedRecordKind::NotificationChannel => {
            "android_cleanup_record_notification_channel"
        }
        AndroidCleanupSkippedRecordKind::QuickAppService => {
            "android_cleanup_record_quick_app_service"
        }
        AndroidCleanupSkippedRecordKind::GlobalSetting => "android_cleanup_record_global_setting",
        AndroidCleanupSkippedRecordKind::PackageNetworkAccess => {
            "android_cleanup_record_package_network"
        }
    }
}

pub(super) fn component_name_for_package(
    package_name: &str,
    language: crate::language::Language,
) -> Option<String> {
    let key = match package_name {
        "com.opos.ads" => Some("android_component_name_oppo_ads"),
        "com.heytap.pictorial" => Some("android_component_name_oppo_pictorial"),
        "com.miui.systemAdSolution" => Some("android_component_name_xiaomi_ads"),
        "com.miui.msa.global" => Some("android_component_name_xiaomi_global_ads"),
        "com.nearme.instant.platform" => Some("android_component_name_quick_app_platform"),
        "com.oppo.instant.local.service" => Some("android_component_name_quick_app_service"),
        "com.nearme.instant.card" => Some("android_component_name_quick_app_card"),
        "com.hihonor.quickengine" => Some("android_component_name_honor_quick_engine"),
        "com.hihonor.quickgame" => Some("android_component_name_honor_quick_game"),
        "com.honor.quickgamecenter" => Some("android_component_name_honor_game_center"),
        "com.huawei.fastapp" => Some("android_component_name_huawei_quick_app"),
        "com.miui.hybrid" => Some("android_component_name_xiaomi_quick_app_framework"),
        "com.miui.hybrid.accessory" => Some("android_component_name_xiaomi_quick_app_accessory"),
        "com.vivo.hybrid" => Some("android_component_name_vivo_quick_app_service"),
        _ => None,
    };
    key.map(|key| crate::language::text(language, key).to_owned())
}

fn component_kind_label(
    kind: AndroidCleanupComponentKind,
    language: crate::language::Language,
) -> &'static str {
    crate::language::text(
        language,
        match kind {
            AndroidCleanupComponentKind::SystemAds => "android_cleanup_kind_system_ads",
            AndroidCleanupComponentKind::QuickApp => "android_cleanup_kind_quick_app",
        },
    )
}

fn component_state_label(
    state: AndroidObservedState,
    language: crate::language::Language,
) -> &'static str {
    crate::language::text(
        language,
        match state {
            AndroidObservedState::Enabled => "android_cleanup_state_enabled",
            AndroidObservedState::Suspended => "android_cleanup_state_suspended",
            AndroidObservedState::Disabled => "android_cleanup_state_disabled",
            AndroidObservedState::Unknown => "android_cleanup_state_unknown",
        },
    )
}

fn component_running_label(
    running: Option<bool>,
    language: crate::language::Language,
) -> &'static str {
    crate::language::text(
        language,
        match running {
            Some(true) => "android_cleanup_running_yes",
            Some(false) => "android_cleanup_running_no",
            None => "android_cleanup_running_unknown",
        },
    )
}
