use app_core::android_device::AndroidConnectionState;
use app_core::android_notification_channels::{
    AndroidNotificationChannelApplyResult, AndroidNotificationChannelPlan,
    AndroidNotificationChannelScan, AndroidNotificationChannelVerificationRequest,
    ANDROID_NOTIFICATION_CHANNEL_DISABLE_CONFIRMATION,
    ANDROID_NOTIFICATION_CHANNEL_ENABLE_CONFIRMATION,
    ANDROID_NOTIFICATION_CHANNEL_RESTORE_CONFIRMATION,
};
use app_core::cancellation::CancellationToken;
use app_integration::{
    AndroidAdbCandidate, AndroidAdbProvider, AndroidBackupProvider, AndroidDeviceSession,
    AndroidNotificationChannelScanner,
};
use eframe::egui;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Clone, Copy, Eq, PartialEq)]
enum NotificationOperation {
    Disable,
    Enable,
    Restore,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum NotificationJob {
    Scan,
    PreviewDisable,
    PreviewEnable,
    PreviewRestore,
    ApplyDisable,
    ApplyEnable,
    ApplyRestore,
}

enum NotificationEvent {
    Scan(Result<AndroidNotificationChannelScan, String>),
    Plan {
        result: Result<AndroidNotificationChannelPlan, String>,
        operation: NotificationOperation,
        source_backup_id: Option<String>,
    },
    Applied {
        result: Result<AndroidNotificationChannelApplyResult, String>,
        operation: NotificationOperation,
    },
}

#[derive(Clone, Eq, PartialEq)]
pub(super) enum AndroidNotificationPanelAction {
    Scan,
    PreviewDisable,
    PreviewEnable,
    Apply,
    RestorePreview(String),
}

#[derive(Default)]
pub(super) struct AndroidNotificationPanel {
    pending: Option<Receiver<NotificationEvent>>,
    cancellation: Option<CancellationToken>,
    running: Option<NotificationJob>,
    scan: Option<Result<AndroidNotificationChannelScan, String>>,
    query: String,
    selected: BTreeSet<(String, String)>,
    plan: Option<AndroidNotificationChannelPlan>,
    operation: Option<NotificationOperation>,
    source_backup_id: Option<String>,
    confirmed: bool,
    result: Option<Result<(AndroidNotificationChannelApplyResult, NotificationOperation), String>>,
}

impl AndroidNotificationPanel {
    pub(super) fn poll(&mut self, context: &egui::Context) {
        let Some(receiver) = &self.pending else {
            return;
        };
        match receiver.try_recv() {
            Ok(NotificationEvent::Scan(result)) => {
                self.scan = Some(result);
                self.selected.clear();
                self.plan = None;
                self.operation = None;
                self.source_backup_id = None;
                self.confirmed = false;
                self.result = None;
                self.pending = None;
                self.cancellation = None;
                self.running = None;
            }
            Ok(NotificationEvent::Plan {
                result,
                operation,
                source_backup_id,
            }) => {
                match result {
                    Ok(plan) => {
                        self.plan = Some(plan);
                        self.operation = Some(operation);
                        self.source_backup_id = source_backup_id;
                        self.confirmed = false;
                        self.result = None;
                    }
                    Err(error) => {
                        self.plan = None;
                        self.operation = None;
                        self.source_backup_id = None;
                        self.confirmed = false;
                        self.result = Some(Err(error));
                    }
                }
                self.pending = None;
                self.cancellation = None;
                self.running = None;
            }
            Ok(NotificationEvent::Applied { result, operation }) => {
                self.result = Some(result.map(|result| (result, operation)));
                self.plan = None;
                self.operation = None;
                self.source_backup_id = None;
                self.confirmed = false;
                self.scan = None;
                self.selected.clear();
                self.pending = None;
                self.cancellation = None;
                self.running = None;
            }
            Err(TryRecvError::Disconnected) => {
                let error = notification_error_key(self.running);
                if self.running == Some(NotificationJob::Scan) {
                    self.scan = Some(Err(error.to_owned()));
                } else {
                    self.result = Some(Err(error.to_owned()));
                }
                if matches!(
                    self.running,
                    Some(
                        NotificationJob::ApplyDisable
                            | NotificationJob::ApplyEnable
                            | NotificationJob::ApplyRestore
                    )
                ) {
                    self.scan = None;
                    self.selected.clear();
                }
                self.plan = None;
                self.operation = None;
                self.source_backup_id = None;
                self.confirmed = false;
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
        self.scan = None;
        self.selected.clear();
        self.plan = None;
        self.operation = None;
        self.source_backup_id = None;
        self.confirmed = false;
        self.result = None;
    }

    pub(super) fn is_busy(&self) -> bool {
        self.pending.is_some()
    }

    fn start_scan(&mut self, app_root: PathBuf, candidate: AndroidAdbCandidate, serial: String) {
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
                        AndroidNotificationChannelScanner
                            .scan_for_management(&session, &worker_cancellation)
                    })
                    .map_err(|_| "android_error_notification_scan".to_owned());
            let _ = sender.send(NotificationEvent::Scan(result));
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.running = Some(NotificationJob::Scan);
        self.scan = None;
        self.selected.clear();
        self.plan = None;
        self.operation = None;
        self.source_backup_id = None;
        self.confirmed = false;
        self.result = None;
    }

    fn start_preview(
        &mut self,
        app_root: PathBuf,
        candidate: AndroidAdbCandidate,
        serial: String,
        operation: NotificationOperation,
    ) {
        if self.pending.is_some() || self.selected.is_empty() || self.selected.len() > 512 {
            return;
        }
        let Some(scan) = self
            .scan
            .as_ref()
            .and_then(|scan| scan.as_ref().ok())
            .cloned()
        else {
            return;
        };
        let selected = self.selected.iter().cloned().collect::<Vec<_>>();
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        let job = match operation {
            NotificationOperation::Disable => NotificationJob::PreviewDisable,
            NotificationOperation::Enable => NotificationJob::PreviewEnable,
            NotificationOperation::Restore => return,
        };
        std::thread::spawn(move || {
            let result =
                selected_device_session(app_root, candidate.path, serial, &worker_cancellation)
                    .and_then(|session| match operation {
                        NotificationOperation::Disable => AndroidNotificationChannelScanner
                            .plan_disable(&session, &selected, &worker_cancellation),
                        NotificationOperation::Enable => {
                            let requested = selected
                                .iter()
                                .map(|(package_name, channel_id)| {
                                    let label = scan
                                        .candidates
                                        .iter()
                                        .find(|candidate| {
                                            candidate.package_name == *package_name
                                                && candidate.channel_id == *channel_id
                                        })
                                        .map(|candidate| candidate.name.clone())
                                        .unwrap_or_default();
                                    AndroidNotificationChannelVerificationRequest {
                                        package_name: package_name.clone(),
                                        channel_id: channel_id.clone(),
                                        label,
                                    }
                                })
                                .collect::<Vec<_>>();
                            AndroidNotificationChannelScanner.plan_enable(
                                &session,
                                &requested,
                                &worker_cancellation,
                            )
                        }
                        NotificationOperation::Restore => unreachable!(),
                    })
                    .map_err(|_| "android_error_notification_plan".to_owned());
            let _ = sender.send(NotificationEvent::Plan {
                result,
                operation,
                source_backup_id: None,
            });
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.running = Some(job);
        self.plan = None;
        self.operation = None;
        self.source_backup_id = None;
        self.confirmed = false;
        self.result = None;
    }

    fn start_restore_preview(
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
                        AndroidNotificationChannelScanner.plan_restore(
                            &session,
                            &worker_backup_id,
                            &AndroidBackupProvider::new(),
                            &worker_cancellation,
                        )
                    })
                    .map_err(|_| "android_error_notification_restore_plan".to_owned());
            let _ = sender.send(NotificationEvent::Plan {
                result,
                operation: NotificationOperation::Restore,
                source_backup_id: Some(source_backup_id),
            });
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.running = Some(NotificationJob::PreviewRestore);
        self.plan = None;
        self.operation = None;
        self.source_backup_id = None;
        self.confirmed = false;
        self.result = None;
    }

    fn start_apply(&mut self, app_root: PathBuf, candidate: AndroidAdbCandidate, serial: String) {
        if self.pending.is_some() || !self.confirmed {
            return;
        }
        let (Some(plan), Some(operation)) = (self.plan.clone(), self.operation) else {
            return;
        };
        if plan.changes().is_empty() || plan.changes().len() > 512 {
            return;
        }
        let source_backup_id = self.source_backup_id.clone();
        if operation == NotificationOperation::Restore && source_backup_id.is_none() {
            return;
        }
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        let job = match operation {
            NotificationOperation::Disable => NotificationJob::ApplyDisable,
            NotificationOperation::Enable => NotificationJob::ApplyEnable,
            NotificationOperation::Restore => NotificationJob::ApplyRestore,
        };
        std::thread::spawn(move || {
            let backups = AndroidBackupProvider::new();
            let result =
                selected_device_session(app_root, candidate.path, serial, &worker_cancellation)
                    .and_then(|session| match operation {
                        NotificationOperation::Disable => AndroidNotificationChannelScanner
                            .apply_disable(
                                &session,
                                &plan,
                                ANDROID_NOTIFICATION_CHANNEL_DISABLE_CONFIRMATION,
                                &backups,
                                &worker_cancellation,
                            ),
                        NotificationOperation::Enable => AndroidNotificationChannelScanner
                            .apply_enable(
                                &session,
                                &plan,
                                ANDROID_NOTIFICATION_CHANNEL_ENABLE_CONFIRMATION,
                                &backups,
                                &worker_cancellation,
                            ),
                        NotificationOperation::Restore => AndroidNotificationChannelScanner
                            .apply_restore(
                                &session,
                                &plan,
                                source_backup_id.as_deref().unwrap_or_default(),
                                ANDROID_NOTIFICATION_CHANNEL_RESTORE_CONFIRMATION,
                                &backups,
                                &worker_cancellation,
                            ),
                    })
                    .map_err(|_| notification_apply_error_key(operation).to_owned());
            let _ = sender.send(NotificationEvent::Applied { result, operation });
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.running = Some(job);
        self.plan = None;
        self.operation = None;
        self.source_backup_id = None;
        self.confirmed = false;
        self.result = None;
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        language: crate::language::Language,
        actions_enabled: bool,
    ) -> Option<AndroidNotificationPanelAction> {
        ui.add_space(12.0);
        ui.separator();
        ui.strong(crate::language::text(
            language,
            "android_notification_title",
        ));
        ui.small(crate::language::text(
            language,
            "android_notification_privacy",
        ));

        let busy = self.pending.is_some();
        let mut action = None;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    actions_enabled && !busy,
                    egui::Button::new(crate::language::text(language, "android_notification_scan")),
                )
                .clicked()
            {
                action = Some(AndroidNotificationPanelAction::Scan);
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
                ui.label(crate::language::text(
                    language,
                    notification_loading_key(job),
                ));
            });
        }

        if let Some(result) = &self.scan {
            match result {
                Ok(scan) => {
                    let query = self.query.trim().to_lowercase();
                    let filtered = scan
                        .candidates
                        .iter()
                        .enumerate()
                        .filter(|(_, candidate)| {
                            query.is_empty()
                                || [
                                    candidate.package_name.as_str(),
                                    candidate.name.as_str(),
                                    candidate.channel_id.as_str(),
                                ]
                                .iter()
                                .any(|value| value.to_lowercase().contains(&query))
                        })
                        .map(|(index, _)| index)
                        .collect::<Vec<_>>();
                    ui.add(egui::TextEdit::singleline(&mut self.query).hint_text(
                        crate::language::text(language, "android_notification_filter"),
                    ));
                    ui.small(format!(
                        "{}: {} · {}: {}",
                        crate::language::text(language, "android_notification_candidates"),
                        scan.candidates.len(),
                        crate::language::text(language, "android_notification_excluded"),
                        skipped_count(scan)
                    ));
                    if scan.candidates.is_empty() {
                        ui.small(crate::language::text(
                            language,
                            "android_notification_empty",
                        ));
                    } else {
                        let selected_count = self.selected.len();
                        ui.small(format!(
                            "{}: {selected_count}/512",
                            crate::language::text(language, "android_notification_selected")
                        ));
                        egui::ScrollArea::vertical()
                            .id_salt("android_notification_channel_candidates")
                            .max_height(280.0)
                            .auto_shrink([false, false])
                            .show_rows(ui, 58.0, filtered.len(), |ui, rows| {
                                for row in rows {
                                    let candidate = &scan.candidates[filtered[row]];
                                    let key = (
                                        candidate.package_name.clone(),
                                        candidate.channel_id.clone(),
                                    );
                                    let mut selected = self.selected.contains(&key);
                                    let status_key = if candidate.enabled {
                                        "android_notification_enabled"
                                    } else {
                                        "android_notification_disabled"
                                    };
                                    ui.horizontal(|ui| {
                                        let can_select = selected || self.selected.len() < 512;
                                        if ui
                                            .add_enabled_ui(!busy && can_select, |ui| {
                                                ui.checkbox(&mut selected, "")
                                            })
                                            .inner
                                            .changed()
                                        {
                                            if selected {
                                                self.selected.insert(key.clone());
                                            } else {
                                                self.selected.remove(&key);
                                            }
                                            self.plan = None;
                                            self.operation = None;
                                            self.source_backup_id = None;
                                            self.confirmed = false;
                                        }
                                        ui.vertical(|ui| {
                                            ui.label(&candidate.name);
                                            ui.small(format!(
                                                "{} · {} · {}",
                                                candidate.package_name,
                                                candidate.channel_id,
                                                crate::language::text(language, status_key)
                                            ));
                                        });
                                    });
                                }
                            });
                        let selected_states = self
                            .selected
                            .iter()
                            .filter_map(|key| {
                                scan.candidates.iter().find(|candidate| {
                                    candidate.package_name == key.0 && candidate.channel_id == key.1
                                })
                            })
                            .collect::<Vec<_>>();
                        let all_enabled = !selected_states.is_empty()
                            && selected_states.iter().all(|candidate| candidate.enabled);
                        let all_disabled = !selected_states.is_empty()
                            && selected_states.iter().all(|candidate| !candidate.enabled);
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add_enabled(
                                    actions_enabled && !busy && all_enabled,
                                    egui::Button::new(crate::language::text(
                                        language,
                                        "android_notification_preview_disable",
                                    )),
                                )
                                .clicked()
                            {
                                action = Some(AndroidNotificationPanelAction::PreviewDisable);
                            }
                            if ui
                                .add_enabled(
                                    actions_enabled && !busy && all_disabled,
                                    egui::Button::new(crate::language::text(
                                        language,
                                        "android_notification_preview_enable",
                                    )),
                                )
                                .clicked()
                            {
                                action = Some(AndroidNotificationPanelAction::PreviewEnable);
                            }
                        });
                    }
                }
                Err(error) => {
                    ui.colored_label(
                        app_material::error(),
                        crate::language::text(language, error),
                    );
                }
            }
        } else {
            ui.small(crate::language::text(
                language,
                "android_notification_not_scanned",
            ));
        }

        if let Some(result) = &self.result {
            match result {
                Ok((result, operation)) => {
                    ui.colored_label(
                        app_material::success(),
                        format!(
                            "{}: {} · {}: {}",
                            crate::language::text(language, "android_notification_applied"),
                            result.applied_count,
                            crate::language::text(language, "android_notification_backup"),
                            result.backup_ids.first().map(String::as_str).unwrap_or("—")
                        ),
                    );
                    if result.stopped_reason.is_some() {
                        ui.colored_label(
                            app_material::warning(),
                            crate::language::text(
                                language,
                                if *operation == NotificationOperation::Restore {
                                    "android_notification_partial_restore"
                                } else {
                                    "android_notification_partial_apply"
                                },
                            ),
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
        }

        if let Some(plan) = &self.plan {
            let operation = self.operation.unwrap_or(NotificationOperation::Disable);
            ui.separator();
            ui.strong(crate::language::text(
                language,
                match operation {
                    NotificationOperation::Disable => "android_notification_disable_plan",
                    NotificationOperation::Enable => "android_notification_enable_plan",
                    NotificationOperation::Restore => "android_notification_restore_plan",
                },
            ));
            if let Some(backup_id) = &self.source_backup_id {
                ui.small(format!(
                    "{}: {backup_id}",
                    crate::language::text(language, "android_notification_source_backup")
                ));
            }
            if plan.changes().is_empty() {
                ui.small(crate::language::text(
                    language,
                    "android_notification_no_changes",
                ));
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("android_notification_plan")
                    .max_height(180.0)
                    .show_rows(ui, 48.0, plan.changes().len(), |ui, rows| {
                        for index in rows {
                            let change = &plan.changes()[index];
                            ui.small(format!(
                                "{} · {} · {} → {}",
                                change.name,
                                change.package_name,
                                crate::language::text(
                                    language,
                                    if change.expected_enabled {
                                        "android_notification_enabled"
                                    } else {
                                        "android_notification_disabled"
                                    },
                                ),
                                crate::language::text(
                                    language,
                                    if change.desired_enabled {
                                        "android_notification_enabled"
                                    } else {
                                        "android_notification_disabled"
                                    },
                                )
                            ));
                        }
                    });
                ui.add_enabled_ui(!busy, |ui| {
                    ui.checkbox(
                        &mut self.confirmed,
                        crate::language::text(
                            language,
                            match operation {
                                NotificationOperation::Disable => {
                                    "android_notification_confirm_disable"
                                }
                                NotificationOperation::Enable => {
                                    "android_notification_confirm_enable"
                                }
                                NotificationOperation::Restore => {
                                    "android_notification_confirm_restore"
                                }
                            },
                        ),
                    )
                });
                if ui
                    .add_enabled(
                        actions_enabled && !busy && self.confirmed,
                        egui::Button::new(crate::language::text(
                            language,
                            "android_notification_apply",
                        )),
                    )
                    .clicked()
                {
                    action = Some(AndroidNotificationPanelAction::Apply);
                }
            }
        }
        action
    }

    pub(super) fn apply_action(
        &mut self,
        action: AndroidNotificationPanelAction,
        app_root: PathBuf,
        candidate: AndroidAdbCandidate,
        serial: String,
    ) {
        match action {
            AndroidNotificationPanelAction::Scan => self.start_scan(app_root, candidate, serial),
            AndroidNotificationPanelAction::PreviewDisable => {
                self.start_preview(app_root, candidate, serial, NotificationOperation::Disable)
            }
            AndroidNotificationPanelAction::PreviewEnable => {
                self.start_preview(app_root, candidate, serial, NotificationOperation::Enable)
            }
            AndroidNotificationPanelAction::Apply => self.start_apply(app_root, candidate, serial),
            AndroidNotificationPanelAction::RestorePreview(backup_id) => {
                self.start_restore_preview(app_root, candidate, serial, backup_id)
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

fn skipped_count(scan: &AndroidNotificationChannelScan) -> usize {
    let skipped = scan.skipped;
    skipped
        .disabled
        .saturating_add(skipped.deleted)
        .saturating_add(skipped.app_notifications_blocked)
        .saturating_add(skipped.not_marketing)
        .saturating_add(skipped.service_or_system)
        .saturating_add(skipped.protected)
        .saturating_add(skipped.system_locked)
        .saturating_add(skipped.foreground_service)
        .saturating_add(skipped.truncated_id)
        .saturating_add(skipped.unknown)
}

fn notification_loading_key(job: NotificationJob) -> &'static str {
    match job {
        NotificationJob::Scan => "android_notification_scanning",
        NotificationJob::PreviewDisable | NotificationJob::PreviewEnable => {
            "android_notification_preparing"
        }
        NotificationJob::PreviewRestore => "android_notification_preparing_restore",
        NotificationJob::ApplyDisable | NotificationJob::ApplyEnable => {
            "android_notification_applying"
        }
        NotificationJob::ApplyRestore => "android_notification_restoring",
    }
}

fn notification_error_key(job: Option<NotificationJob>) -> &'static str {
    match job {
        Some(NotificationJob::Scan) | None => "android_error_notification_scan",
        Some(NotificationJob::PreviewRestore) => "android_error_notification_restore_plan",
        Some(NotificationJob::ApplyRestore) => "android_error_notification_restore_apply",
        Some(NotificationJob::ApplyDisable | NotificationJob::ApplyEnable) => {
            "android_error_notification_apply"
        }
        Some(NotificationJob::PreviewDisable | NotificationJob::PreviewEnable) => {
            "android_error_notification_plan"
        }
    }
}

fn notification_apply_error_key(operation: NotificationOperation) -> &'static str {
    match operation {
        NotificationOperation::Disable | NotificationOperation::Enable => {
            "android_error_notification_apply"
        }
        NotificationOperation::Restore => "android_error_notification_restore_apply",
    }
}
