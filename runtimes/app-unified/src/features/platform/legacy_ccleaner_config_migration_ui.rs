use crate::activity_task_handle::ActivityTaskHandle;
use crate::activity_task_reporter::ActivityTaskReporter;
use app_core::status::OperationStatus;
use eframe::egui;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

enum MigrationOperation {
    Inspect,
    Migrate,
}

enum PanelAction {
    Refresh,
    Migrate { cleanup_old: bool },
}

enum WorkerMessage {
    Audit(Result<app_platform_windows::LegacyCcleanerConfigMigrationAudit, String>),
    Migration(Result<app_platform_windows::LegacyCcleanerConfigMigrationReport, String>),
}

pub(crate) struct LegacyCcleanerConfigMigrationPanel {
    activity_tasks: ActivityTaskHandle,
    open: bool,
    cleanup_old: bool,
    audit: Option<app_platform_windows::LegacyCcleanerConfigMigrationAudit>,
    receiver: Option<Receiver<WorkerMessage>>,
    operation: Option<MigrationOperation>,
    activity: Option<ActivityTaskReporter>,
    error: Option<String>,
    notice: Option<String>,
    source_removal_failures: Vec<app_platform_windows::LegacyCcleanerConfigMigrationFailure>,
    auto_open_on_legacy_files: bool,
    acknowledgement_requested: bool,
}

impl LegacyCcleanerConfigMigrationPanel {
    pub(crate) fn new(activity_tasks: ActivityTaskHandle) -> Self {
        Self {
            activity_tasks,
            open: false,
            cleanup_old: false,
            audit: None,
            receiver: None,
            operation: None,
            activity: None,
            error: None,
            notice: None,
            source_removal_failures: Vec::new(),
            auto_open_on_legacy_files: false,
            acknowledgement_requested: false,
        }
    }

    pub(crate) fn open(&mut self, language: crate::language::Language) {
        self.open = true;
        if !self.busy() {
            self.start_inspect(language, true, false);
        }
    }

    pub(crate) fn check_for_startup_prompt(&mut self, language: crate::language::Language) {
        self.start_inspect(language, false, true);
    }

    pub(crate) fn take_acknowledgement_request(&mut self) -> bool {
        std::mem::take(&mut self.acknowledgement_requested)
    }

    pub(crate) fn show(&mut self, context: &egui::Context, language: crate::language::Language) {
        self.poll(context, language);
        if !self.open {
            return;
        }

        let mut open = self.open;
        let mut cleanup_old = self.cleanup_old;
        let audit = self.audit.clone();
        let error = self.error.clone();
        let notice = self.notice.clone();
        let source_removal_failures = self.source_removal_failures.clone();
        let has_notice = notice.is_some();
        let busy = self.busy();
        let mut requested_action = None;
        let mut close_requested = false;
        let mut skip_requested = false;
        egui::Window::new(crate::language::text(
            language,
            "legacy_config_migration_title",
        ))
        .open(&mut open)
        .resizable(true)
        .show(context, |ui| {
            ui.label(crate::language::text(
                language,
                "legacy_config_migration_description",
            ));
            if busy {
                crate::loading(
                    ui,
                    crate::language::text(language, "legacy_config_migration_scanning"),
                );
            }
            if let Some(error) = error {
                ui.colored_label(
                    app_material::error(),
                    crate::language::text(language, "legacy_config_migration_error"),
                )
                .on_hover_text(error);
            }
            if let Some(notice) = notice {
                ui.colored_label(app_material::success(), notice);
                ui.small(crate::language::text(
                    language,
                    "legacy_config_migration_restart_note",
                ));
                if !source_removal_failures.is_empty() {
                    egui::CollapsingHeader::new(crate::language::text(
                        language,
                        "legacy_config_migration_cleanup_details",
                    ))
                    .show(ui, |ui| {
                        for failure in &source_removal_failures {
                            ui.horizontal_wrapped(|ui| {
                                ui.strong(&failure.file_name);
                                ui.label(&failure.reason);
                            });
                        }
                    });
                }
            }
            if let Some(audit) = &audit {
                ui.separator();
                ui.label(format!(
                    "{}: {}",
                    crate::language::text(language, "legacy_config_migration_source"),
                    audit.source_directory.display()
                ));
                ui.label(format!(
                    "{}: {}",
                    crate::language::text(language, "legacy_config_migration_destination"),
                    audit.destination_directory.display()
                ));
                let available = audit
                    .entries
                    .iter()
                    .filter(|entry| entry.source_bytes.is_some())
                    .count();
                for entry in &audit.entries {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(&entry.file_name);
                        if let Some(bytes) = entry.source_bytes {
                            ui.small(format!("{bytes} B"));
                            if entry.destination_exists {
                                ui.colored_label(
                                    app_material::warning(),
                                    crate::language::text(
                                        language,
                                        "legacy_config_migration_destination_exists",
                                    ),
                                );
                            }
                        } else {
                            ui.small(crate::language::text(
                                language,
                                "legacy_config_migration_file_missing",
                            ));
                        }
                    });
                }
                let conflicts = audit
                    .entries
                    .iter()
                    .filter(|entry| entry.source_bytes.is_some() && entry.destination_exists)
                    .count();
                if conflicts > 0 {
                    ui.colored_label(
                        app_material::warning(),
                        crate::language::text(
                            language,
                            "legacy_config_migration_overwrite_warning",
                        ),
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    ui.radio_value(
                        &mut cleanup_old,
                        false,
                        crate::language::text(language, "legacy_config_migration_keep_source"),
                    );
                    ui.radio_value(
                        &mut cleanup_old,
                        true,
                        crate::language::text(language, "legacy_config_migration_remove_source"),
                    );
                });
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !busy && available > 0,
                            egui::Button::new(crate::language::text(
                                language,
                                "legacy_config_migration_migrate",
                            )),
                        )
                        .clicked()
                    {
                        requested_action = Some(PanelAction::Migrate { cleanup_old });
                    }
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(crate::language::text(
                                language,
                                "legacy_config_migration_refresh",
                            )),
                        )
                        .clicked()
                    {
                        requested_action = Some(PanelAction::Refresh);
                    }
                    if ui
                        .add_enabled(
                            !busy && available > 0,
                            egui::Button::new(crate::language::text(
                                language,
                                "legacy_config_migration_skip_future",
                            )),
                        )
                        .clicked()
                    {
                        skip_requested = true;
                    }
                });
            } else if !busy {
                ui.label(crate::language::text(
                    language,
                    if has_notice {
                        "legacy_config_migration_refresh_prompt"
                    } else {
                        "legacy_config_migration_no_scan"
                    },
                ));
                if ui
                    .button(crate::language::text(
                        language,
                        "legacy_config_migration_refresh",
                    ))
                    .clicked()
                {
                    requested_action = Some(PanelAction::Refresh);
                }
            }
            if ui
                .add_enabled(
                    !busy,
                    egui::Button::new(crate::language::text(
                        language,
                        "legacy_config_migration_close",
                    )),
                )
                .clicked()
            {
                close_requested = true;
            }
        });
        if close_requested {
            open = false;
        }
        if skip_requested {
            self.acknowledgement_requested = true;
            open = false;
        }
        self.open = open;
        self.cleanup_old = cleanup_old;
        if let Some(action) = requested_action {
            match action {
                PanelAction::Refresh if !self.busy() => self.start_inspect(language, true, false),
                PanelAction::Migrate { cleanup_old } if !self.busy() && self.audit.is_some() => {
                    self.cleanup_old = cleanup_old;
                    if let Some(audit) = self.audit.clone() {
                        self.start_migration(audit, cleanup_old, language);
                    }
                }
                _ => {}
            }
        }
    }

    fn busy(&self) -> bool {
        self.receiver.is_some()
    }

    pub(crate) fn blocks_directory_change(&self) -> bool {
        self.open || self.busy()
    }

    fn start_inspect(
        &mut self,
        language: crate::language::Language,
        record_activity: bool,
        auto_open_on_legacy_files: bool,
    ) {
        if self.busy() {
            return;
        }
        self.activity = if record_activity {
            let title = crate::language::text(language, "legacy_config_migration_title");
            let mut activity = self
                .activity_tasks
                .begin(title, crate::language::text(language, "nav_cleanup"));
            activity.progress(title, None, None, title);
            Some(activity)
        } else {
            None
        };
        self.operation = Some(MigrationOperation::Inspect);
        self.auto_open_on_legacy_files = auto_open_on_legacy_files;
        self.audit = None;
        self.error = None;
        self.notice = None;
        self.source_removal_failures.clear();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = app_platform_windows::inspect_legacy_ccleaner_configuration()
                .map_err(|error| error.to_string());
            let _ = sender.send(WorkerMessage::Audit(result));
        });
        self.receiver = Some(receiver);
    }

    fn start_migration(
        &mut self,
        audit: app_platform_windows::LegacyCcleanerConfigMigrationAudit,
        cleanup_old: bool,
        language: crate::language::Language,
    ) {
        if self.busy() {
            return;
        }
        let title = crate::language::text(language, "legacy_config_migration_title");
        let mut activity = self
            .activity_tasks
            .begin(title, crate::language::text(language, "nav_cleanup"));
        activity.progress(title, None, None, title);
        self.activity = Some(activity);
        self.operation = Some(MigrationOperation::Migrate);
        self.auto_open_on_legacy_files = false;
        self.audit = None;
        self.error = None;
        self.notice = None;
        self.source_removal_failures.clear();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result =
                app_platform_windows::migrate_legacy_ccleaner_configuration(audit, cleanup_old)
                    .map_err(|error| error.to_string());
            let _ = sender.send(WorkerMessage::Migration(result));
        });
        self.receiver = Some(receiver);
    }

    fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
        let result = self.receiver.as_ref().map(Receiver::try_recv);
        match result {
            Some(Ok(WorkerMessage::Audit(Ok(audit)))) => {
                let count = audit
                    .entries
                    .iter()
                    .filter(|entry| entry.source_bytes.is_some())
                    .count();
                self.audit = Some(audit);
                if count > 0 && self.auto_open_on_legacy_files {
                    self.open = true;
                }
                self.auto_open_on_legacy_files = false;
                self.receiver = None;
                self.operation = None;
                self.error = None;
                let summary = interpolate(
                    language,
                    "legacy_config_activity_inspected",
                    &[("count", count.to_string())],
                );
                self.finish_activity(OperationStatus::Success, summary);
            }
            Some(Ok(WorkerMessage::Audit(Err(error)))) => {
                self.error = Some(error);
                self.auto_open_on_legacy_files = false;
                self.receiver = None;
                self.operation = None;
                self.finish_activity(
                    OperationStatus::Failure,
                    crate::language::text(language, "legacy_config_activity_failed").to_owned(),
                );
            }
            Some(Ok(WorkerMessage::Migration(Ok(report)))) => {
                self.acknowledgement_requested = report.copied > 0;
                self.source_removal_failures = report.source_removal_failures.clone();
                self.auto_open_on_legacy_files = false;
                let status = if report.source_removal_failed > 0 {
                    OperationStatus::Partial
                } else {
                    OperationStatus::Success
                };
                let key = if report.source_removal_failed > 0 {
                    "legacy_config_activity_partial"
                } else if report.source_cleanup_requested {
                    "legacy_config_activity_migrated"
                } else {
                    "legacy_config_activity_copied"
                };
                let summary = interpolate(
                    language,
                    key,
                    &[
                        ("copied", report.copied.to_string()),
                        ("removed", report.removed_from_source.to_string()),
                        ("failed", report.source_removal_failed.to_string()),
                    ],
                );
                self.notice = Some(summary.clone());
                self.audit = None;
                self.receiver = None;
                self.operation = None;
                self.finish_activity(status, summary);
            }
            Some(Ok(WorkerMessage::Migration(Err(error)))) => {
                self.error = Some(error);
                self.source_removal_failures.clear();
                self.auto_open_on_legacy_files = false;
                self.audit = None;
                self.receiver = None;
                self.operation = None;
                self.finish_activity(
                    OperationStatus::Unknown,
                    crate::language::text(language, "legacy_config_activity_unknown").to_owned(),
                );
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.auto_open_on_legacy_files = false;
                let migration =
                    matches!(self.operation.as_ref(), Some(MigrationOperation::Migrate));
                self.error = Some(
                    crate::language::text(language, "legacy_config_activity_worker_stopped")
                        .to_owned(),
                );
                self.audit = None;
                self.receiver = None;
                self.operation = None;
                let (status, key) = if migration {
                    (OperationStatus::Unknown, "legacy_config_activity_unknown")
                } else {
                    (OperationStatus::Failure, "legacy_config_activity_failed")
                };
                self.finish_activity(status, crate::language::text(language, key).to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) => {
                context.request_repaint_after(Duration::from_millis(120));
            }
            None => {}
        }
    }

    fn finish_activity(&mut self, status: OperationStatus, summary: String) {
        if let Some(mut activity) = self.activity.take() {
            activity.finish(status, summary);
        }
    }
}

fn interpolate(
    language: crate::language::Language,
    key: &str,
    values: &[(&str, String)],
) -> String {
    let mut rendered = crate::language::text(language, key).to_owned();
    for (key, value) in values {
        rendered = rendered.replace(&format!("{{{key}}}"), value);
    }
    rendered
}
