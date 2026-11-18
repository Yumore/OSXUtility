use crate::activity_task_handle::ActivityTaskHandle;
use crate::activity_task_reporter::ActivityTaskReporter;
use crate::language::{self, Language};
use crate::material_card;
use app_core::cancellation::CancellationToken;
use app_core::stale_uninstall_registry::{
    STALE_UNINSTALL_REMOVE_CONFIRMATION, StaleUninstallAudit, StaleUninstallMaintainer,
    StaleUninstallRemovalRequest, StaleUninstallRemovalResult, StaleUninstallScanner,
};
use app_material::ThemeMode;
use eframe::egui;
use std::collections::BTreeSet;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ActiveOperation {
    Scan,
    Remove,
}

enum WorkerMessage {
    Scan(StaleUninstallAudit),
    Remove(Result<StaleUninstallRemovalResult, String>),
}

/// Read and remove stale Windows uninstall registry entries through validated providers.
pub(super) struct StaleUninstallPanel {
    activity_tasks: ActivityTaskHandle,
    scanner: Arc<dyn StaleUninstallScanner>,
    maintainer: Arc<dyn StaleUninstallMaintainer>,
    activity: Option<ActivityTaskReporter>,
    cancellation: CancellationToken,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    active_operation: Option<ActiveOperation>,
    audit: Option<StaleUninstallAudit>,
    selected_paths: BTreeSet<String>,
    confirmation: String,
    removal_result: Option<StaleUninstallRemovalResult>,
    error: Option<String>,
    copy_notice: bool,
}

impl StaleUninstallPanel {
    pub(super) fn new(
        activity_tasks: ActivityTaskHandle,
        scanner: Arc<dyn StaleUninstallScanner>,
        maintainer: Arc<dyn StaleUninstallMaintainer>,
    ) -> Self {
        Self {
            activity_tasks,
            scanner,
            maintainer,
            activity: None,
            cancellation: CancellationToken::default(),
            receiver: None,
            active_operation: None,
            audit: None,
            selected_paths: BTreeSet::new(),
            confirmation: String::new(),
            removal_result: None,
            error: None,
            copy_notice: false,
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.active_operation.is_some()
    }

    pub(super) fn start_scan(&mut self, language: Language) {
        if self.is_busy() {
            return;
        }
        let cancellation = CancellationToken::default();
        self.activity = Some(self.activity_tasks.begin_cancellable(
            language::text(language, "stale_uninstall_activity_scan_title"),
            language::text(language, "nav_cleanup"),
            cancellation.clone(),
        ));
        let scanner = Arc::clone(&self.scanner);
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(WorkerMessage::Scan(
                scanner.scan_with_cancellation(&worker_cancellation),
            ));
        });
        self.cancellation = cancellation;
        self.receiver = Some(receiver);
        self.active_operation = Some(ActiveOperation::Scan);
        self.audit = None;
        self.selected_paths.clear();
        self.confirmation.clear();
        self.removal_result = None;
        self.error = None;
    }

    fn start_removal(&mut self, language: Language) {
        if self.is_busy() {
            return;
        }
        let Some(audit) = self.audit.as_ref() else {
            return;
        };
        let entries = audit
            .entries
            .iter()
            .filter(|entry| self.selected_paths.contains(&entry.registry_path))
            .cloned()
            .collect();
        let request = StaleUninstallRemovalRequest {
            entries,
            confirmation: self.confirmation.clone(),
        };
        self.confirmation.clear();
        let cancellation = CancellationToken::default();
        self.activity = Some(self.activity_tasks.begin_cancellable(
            language::text(language, "stale_uninstall_activity_remove_title"),
            language::text(language, "nav_cleanup"),
            cancellation.clone(),
        ));
        let maintainer = Arc::clone(&self.maintainer);
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = maintainer
                .remove_selected(&request, &worker_cancellation)
                .map_err(|error| error.to_string());
            let _ = sender.send(WorkerMessage::Remove(result));
        });
        self.cancellation = cancellation;
        self.receiver = Some(receiver);
        self.active_operation = Some(ActiveOperation::Remove);
        self.removal_result = None;
        self.error = None;
    }

    pub(super) fn poll(&mut self, context: &egui::Context, language: Language) {
        let received = self.receiver.as_ref().map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(WorkerMessage::Scan(audit))) => {
                let cancelled = self.cancellation.is_cancelled() || audit.cancelled;
                if cancelled {
                    self.finish_activity(
                        app_core::status::OperationStatus::Cancelled,
                        language::text(language, "stale_uninstall_scan_cancelled").to_owned(),
                    );
                    self.error =
                        Some(language::text(language, "stale_uninstall_scan_cancelled").to_owned());
                } else {
                    let status = if audit.scan_errors.is_empty() {
                        app_core::status::OperationStatus::Success
                    } else {
                        app_core::status::OperationStatus::Partial
                    };
                    let summary = language::text(language, "stale_uninstall_activity_scan_summary")
                        .replace("{entries}", &audit.entries.len().to_string())
                        .replace("{errors}", &audit.scan_errors.len().to_string());
                    self.finish_activity(status, summary);
                    self.audit = Some(audit);
                }
                self.receiver = None;
                self.active_operation = None;
            }
            Some(Ok(WorkerMessage::Remove(Ok(result)))) => {
                let cancelled = result.cancelled || self.cancellation.is_cancelled();
                let status = if cancelled
                    && (!result.deleted_registry_paths.is_empty()
                        || !result.failures.is_empty()
                        || !result.skipped_registry_paths.is_empty())
                {
                    app_core::status::OperationStatus::Partial
                } else if cancelled {
                    app_core::status::OperationStatus::Cancelled
                } else if !result.failures.is_empty() || !result.skipped_registry_paths.is_empty() {
                    app_core::status::OperationStatus::Partial
                } else {
                    app_core::status::OperationStatus::Success
                };
                let summary = language::text(language, "stale_uninstall_activity_remove_summary")
                    .replace(
                        "{deleted}",
                        &result.deleted_registry_paths.len().to_string(),
                    )
                    .replace(
                        "{skipped}",
                        &result.skipped_registry_paths.len().to_string(),
                    )
                    .replace("{failed}", &result.failures.len().to_string())
                    .replace(
                        "{cancelled}",
                        if cancelled {
                            language::text(language, "stale_uninstall_cancel_suffix")
                        } else {
                            ""
                        },
                    );
                self.finish_activity(status, summary);
                let mut resolved_paths = result.deleted_registry_paths.clone();
                resolved_paths.extend(result.skipped_registry_paths.iter().cloned());
                self.selected_paths
                    .retain(|path| !resolved_paths.contains(path));
                self.removal_result = Some(result);
                self.receiver = None;
                self.active_operation = None;
            }
            Some(Ok(WorkerMessage::Remove(Err(error)))) => {
                self.finish_activity(
                    app_core::status::OperationStatus::Failure,
                    language::text(language, "stale_uninstall_activity_failed").to_owned(),
                );
                self.error = Some(error);
                self.receiver = None;
                self.active_operation = None;
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                let removing = self.active_operation == Some(ActiveOperation::Remove);
                let cancelled = self.cancellation.is_cancelled();
                let status = if removing {
                    app_core::status::OperationStatus::Unknown
                } else if cancelled {
                    app_core::status::OperationStatus::Cancelled
                } else {
                    app_core::status::OperationStatus::Failure
                };
                let key = if removing {
                    "stale_uninstall_operation_unknown"
                } else if cancelled {
                    "stale_uninstall_scan_cancelled"
                } else {
                    "stale_uninstall_activity_failed"
                };
                let message = language::text(language, key).to_owned();
                self.finish_activity(status, message.clone());
                self.error = Some(message);
                if removing {
                    self.audit = None;
                    self.selected_paths.clear();
                    self.confirmation.clear();
                }
                self.receiver = None;
                self.active_operation = None;
            }
            Some(Err(mpsc::TryRecvError::Empty)) => {
                context.request_repaint_after(Duration::from_millis(100));
            }
            None => {}
        }
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, theme: ThemeMode, language: Language) {
        ui.label(language::text(language, "stale_uninstall_description"));
        if self.copy_notice {
            ui.colored_label(
                app_material::success(),
                language::text(language, "cleanup_context_copy_succeeded"),
            );
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !self.is_busy(),
                    egui::Button::new(language::text(language, "stale_uninstall_scan")),
                )
                .clicked()
            {
                self.start_scan(language);
            }
            if self.is_busy()
                && ui
                    .button(language::text(language, "activity_task_cancel"))
                    .clicked()
            {
                self.cancellation.cancel();
            }
            if self.is_busy() {
                ui.spinner();
                ui.label(language::text(language, "stale_uninstall_running"));
            }
        });
        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }
        let Some(audit) = self.audit.as_ref() else {
            return;
        };
        let entries = audit.entries.clone();
        let scan_errors = audit.scan_errors.clone();
        ui.label(
            language::text(language, "stale_uninstall_scan_summary")
                .replace("{entries}", &entries.len().to_string())
                .replace("{errors}", &scan_errors.len().to_string()),
        );
        for error in &scan_errors {
            ui.colored_label(app_material::warning(), error);
        }
        egui::ScrollArea::vertical()
            .max_height(360.0)
            .show(ui, |ui| {
                for entry in &entries {
                    material_card(ui, theme, |ui| {
                        let mut selected = self.selected_paths.contains(&entry.registry_path);
                        if ui
                            .add_enabled_ui(!self.is_busy(), |ui| ui.checkbox(&mut selected, ""))
                            .inner
                            .changed()
                        {
                            if selected {
                                self.selected_paths.insert(entry.registry_path.clone());
                            } else {
                                self.selected_paths.remove(&entry.registry_path);
                            }
                            self.confirmation.clear();
                        }
                        ui.strong(if entry.display_name.trim().is_empty() {
                            language::text(language, "stale_uninstall_unnamed")
                        } else {
                            &entry.display_name
                        });
                        ui.label(
                            language::text(language, "stale_uninstall_missing_location")
                                .replace("{path}", &entry.install_location),
                        );
                        let registry_path = ui.monospace(&entry.registry_path);
                        registry_path.context_menu(|ui| {
                            if ui
                                .button(language::text(language, "cleanup_context_copy_path"))
                                .clicked()
                            {
                                ui.ctx().copy_text(entry.registry_path.clone());
                                self.copy_notice = true;
                                ui.close();
                            }
                        });
                    });
                }
            });
        ui.label(
            language::text(language, "stale_uninstall_selected")
                .replace("{count}", &self.selected_paths.len().to_string()),
        );
        ui.label(language::text(language, "stale_uninstall_remove_warning"));
        ui.monospace(language::text(
            language,
            "stale_uninstall_confirmation_phrase",
        ));
        ui.horizontal(|ui| {
            ui.label(language::text(
                language,
                "stale_uninstall_confirmation_label",
            ));
            ui.text_edit_singleline(&mut self.confirmation);
        });
        let remove_enabled = !self.is_busy()
            && scan_errors.is_empty()
            && !self.selected_paths.is_empty()
            && self.confirmation == STALE_UNINSTALL_REMOVE_CONFIRMATION;
        if ui
            .add_enabled(
                remove_enabled,
                egui::Button::new(language::text(language, "stale_uninstall_remove")),
            )
            .clicked()
        {
            self.start_removal(language);
        }
        if let Some(result) = &self.removal_result {
            ui.label(
                language::text(language, "stale_uninstall_remove_result")
                    .replace(
                        "{deleted}",
                        &result.deleted_registry_paths.len().to_string(),
                    )
                    .replace(
                        "{skipped}",
                        &result.skipped_registry_paths.len().to_string(),
                    )
                    .replace("{failed}", &result.failures.len().to_string()),
            );
            for path in &result.deleted_registry_paths {
                ui.label(
                    language::text(language, "stale_uninstall_deleted").replace("{path}", path),
                );
            }
            for path in &result.skipped_registry_paths {
                ui.colored_label(
                    app_material::warning(),
                    language::text(language, "stale_uninstall_skipped").replace("{path}", path),
                );
            }
            for failure in &result.failures {
                ui.colored_label(app_material::error(), failure);
            }
        }
    }

    fn finish_activity(&mut self, status: app_core::status::OperationStatus, summary: String) {
        if let Some(mut activity) = self.activity.take() {
            activity.finish(status, summary);
        }
    }
}
