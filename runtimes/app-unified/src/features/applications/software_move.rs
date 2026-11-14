use app_core::drive_roots::DriveRootsProvider;
use app_core::installed_applications::{InstalledApplicationsProvider, PortableMigrationCandidate};
use app_core::portable_migration::{PortableMigrationExecutor, PortableMigrationResult};
use app_core::software_move::{SoftwareDirectoryScanner, SoftwareMoveAudit};
use app_core::system_audit::SystemMetricsProvider;
use app_material::ThemeMode;
use eframe::egui;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

const PORTABLE_TARGET_DRIVE: &str = "D:\\";
const PORTABLE_APPLY_CONFIRMATION: &str = "MIGRATE-TO-D";
const PORTABLE_RESTORE_CONFIRMATION: &str = "RESTORE-MIGRATION";

type SoftwareMoveTargetValidator =
    dyn Fn(&str, &str) -> Result<String, String> + Send + Sync + 'static;

struct SoftwareScanSnapshot {
    target_drive: String,
    audit: SoftwareMoveAudit,
    candidates: Vec<PortableMigrationCandidate>,
    configuration_error: Option<String>,
}

enum WorkerResult {
    Scan(SoftwareScanSnapshot),
    Apply(Vec<PortableMigrationResult>),
    Restore(PortableMigrationResult),
}

#[derive(Clone, Copy)]
enum Operation {
    Scan,
    Apply,
    Restore,
}

pub(super) struct SoftwareMovePanel {
    metrics_provider: Arc<dyn SystemMetricsProvider>,
    applications_provider: Arc<dyn InstalledApplicationsProvider>,
    scanner: Arc<dyn SoftwareDirectoryScanner>,
    migration_executor: Arc<dyn PortableMigrationExecutor>,
    drive_roots_provider: Arc<dyn DriveRootsProvider>,
    target_validator: Arc<SoftwareMoveTargetValidator>,
    drive_roots: Vec<String>,
    target_drive: String,
    audit: Option<SoftwareMoveAudit>,
    audit_target: String,
    candidates: Vec<PortableMigrationCandidate>,
    configuration_error: Option<String>,
    results: Vec<PortableMigrationResult>,
    restore_manifest_path: String,
    apply_confirmation: String,
    restore_confirmation: String,
    receiver: Option<Receiver<Result<WorkerResult, String>>>,
    operation: Option<Operation>,
    entry_scan_pending: bool,
    error: Option<String>,
    history_events: Vec<(Operation, usize, usize)>,
}

impl SoftwareMovePanel {
    pub(super) fn new(
        metrics_provider: Arc<dyn SystemMetricsProvider>,
        applications_provider: Arc<dyn InstalledApplicationsProvider>,
        scanner: Arc<dyn SoftwareDirectoryScanner>,
        migration_executor: Arc<dyn PortableMigrationExecutor>,
        drive_roots_provider: Arc<dyn DriveRootsProvider>,
        target_validator: Arc<SoftwareMoveTargetValidator>,
    ) -> Self {
        let mut panel = Self {
            metrics_provider,
            applications_provider,
            scanner,
            migration_executor,
            drive_roots_provider,
            target_validator,
            drive_roots: Vec::new(),
            target_drive: PORTABLE_TARGET_DRIVE.to_owned(),
            audit: None,
            audit_target: String::new(),
            candidates: Vec::new(),
            configuration_error: None,
            results: Vec::new(),
            restore_manifest_path: String::new(),
            apply_confirmation: String::new(),
            restore_confirmation: String::new(),
            receiver: None,
            operation: None,
            entry_scan_pending: false,
            error: None,
            history_events: Vec::new(),
        };
        panel.refresh_drive_roots();
        panel
    }

    pub(super) fn is_busy(&self) -> bool {
        self.operation.is_some()
    }

    pub(super) fn on_entry(&mut self) {
        if self.is_busy() {
            return;
        }
        self.refresh_drive_roots();
        self.audit = None;
        self.audit_target.clear();
        self.candidates.clear();
        self.configuration_error = None;
        self.apply_confirmation.clear();
        self.error = None;
        self.entry_scan_pending = true;
    }

    pub(super) fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
        let received = self.receiver.as_ref().map(|receiver| receiver.try_recv());
        let result = match received {
            Some(Ok(result)) => Some(result),
            Some(Err(TryRecvError::Disconnected)) => Some(Err(crate::language::text(
                language,
                "software_move_worker_stopped",
            )
            .to_owned())),
            Some(Err(TryRecvError::Empty)) | None => None,
        };
        if let Some(result) = result {
            self.receiver = None;
            let operation = self.operation.take();
            match result {
                Ok(WorkerResult::Scan(snapshot)) => {
                    self.history_events.push((Operation::Scan, 1, 0));
                    self.audit_target = snapshot.target_drive;
                    self.audit = Some(snapshot.audit);
                    self.candidates = snapshot.candidates;
                    self.configuration_error = snapshot.configuration_error;
                    self.error = None;
                }
                Ok(WorkerResult::Apply(results)) => {
                    let succeeded = results.iter().filter(|result| result.succeeded).count();
                    let failed = results.len().saturating_sub(succeeded);
                    self.history_events
                        .push((Operation::Apply, succeeded, failed));
                    self.results = results;
                    self.error = None;
                }
                Ok(WorkerResult::Restore(result)) => {
                    self.history_events.push((
                        Operation::Restore,
                        usize::from(result.succeeded),
                        usize::from(!result.succeeded),
                    ));
                    self.results = vec![result];
                    self.error = None;
                }
                Err(error) => {
                    let event_operation = operation.unwrap_or(Operation::Scan);
                    self.history_events.push((event_operation, 0, 1));
                    self.error = Some(localized_error(language, &error));
                    if matches!(event_operation, Operation::Scan) {
                        self.audit = None;
                        self.audit_target.clear();
                        self.candidates.clear();
                        self.configuration_error = None;
                    }
                }
            }
        }
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    pub(super) fn take_history_events(
        &mut self,
        language: crate::language::Language,
    ) -> Vec<(String, String, String)> {
        std::mem::take(&mut self.history_events)
            .into_iter()
            .map(|(operation, succeeded, failed)| {
                let (action_key, detail_key) = match operation {
                    Operation::Scan => (
                        "software_move_history_scan",
                        if failed == 0 {
                            "software_move_history_scan_success"
                        } else {
                            "software_move_history_scan_failure"
                        },
                    ),
                    Operation::Apply => (
                        "software_move_history_apply",
                        "software_move_history_apply_result",
                    ),
                    Operation::Restore => (
                        "software_move_history_restore",
                        if succeeded > 0 {
                            "software_move_history_restore_success"
                        } else {
                            "software_move_history_restore_failure"
                        },
                    ),
                };
                let detail = crate::language::text(language, detail_key)
                    .replace("{succeeded}", &succeeded.to_string())
                    .replace("{failed}", &failed.to_string());
                (
                    crate::language::text(language, action_key).to_owned(),
                    crate::language::text(language, "software_move_history_target").to_owned(),
                    detail,
                )
            })
            .collect()
    }

    pub(super) fn render(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        host_busy: bool,
    ) {
        if self.entry_scan_pending && !host_busy && !self.is_busy() {
            self.entry_scan_pending = false;
            if self.target_is_known_local() {
                self.start_scan();
            } else {
                self.error = Some(
                    crate::language::text(language, "software_move_entry_target_required")
                        .to_owned(),
                );
            }
        }

        crate::material_card(ui, theme, |ui| {
            ui.label(crate::language::text(language, "software_move_description"));
            ui.colored_label(
                app_material::warning(),
                crate::language::text(language, "software_move_warning"),
            );
        });

        let target_before = self.target_drive.clone();
        let mut refresh_drives = false;
        let mut start_scan = false;
        crate::material_card(ui, theme, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::language::text(language, "software_move_target"));
                let selected_drive = if self.drive_roots.is_empty() {
                    crate::language::text(language, "software_move_no_drives").to_owned()
                } else if self
                    .drive_roots
                    .iter()
                    .any(|root| same_drive(root, &self.target_drive))
                {
                    self.target_drive.clone()
                } else {
                    crate::language::text(language, "software_move_select_drive").to_owned()
                };
                ui.add_enabled_ui(!self.is_busy(), |ui| {
                    egui::ComboBox::from_id_salt("unified_software_move_target")
                        .selected_text(selected_drive)
                        .show_ui(ui, |ui| {
                            for root in &self.drive_roots {
                                ui.selectable_value(
                                    &mut self.target_drive,
                                    root.clone(),
                                    root.as_str(),
                                );
                            }
                        });
                });
                let target_response = ui.add_enabled(
                    !self.is_busy(),
                    egui::TextEdit::singleline(&mut self.target_drive)
                        .desired_width(105.0)
                        .hint_text(crate::language::text(language, "software_move_target_hint")),
                );
                if !host_busy
                    && !self.is_busy()
                    && target_response.lost_focus()
                    && ui.input(|input| input.key_pressed(egui::Key::Enter))
                {
                    start_scan = true;
                }
                if ui
                    .add_enabled(
                        !host_busy && !self.is_busy(),
                        egui::Button::new(crate::language::text(
                            language,
                            "software_move_refresh_drives",
                        )),
                    )
                    .clicked()
                {
                    refresh_drives = true;
                }
                if ui
                    .add_enabled(
                        !host_busy && !self.is_busy() && !self.target_drive.trim().is_empty(),
                        egui::Button::new(crate::language::text(
                            language,
                            "software_move_scan_button",
                        )),
                    )
                    .clicked()
                {
                    start_scan = true;
                }
            });
            if let Some(operation) = self.operation {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::language::text(
                        language,
                        match operation {
                            Operation::Scan => "software_move_scan_running",
                            Operation::Apply => "software_move_apply_running",
                            Operation::Restore => "software_move_restore_running",
                        },
                    ));
                });
            } else if self.entry_scan_pending && host_busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::language::text(
                        language,
                        "software_move_waiting_for_operations",
                    ));
                });
            }
            if let Some(error) = &self.error {
                ui.colored_label(app_material::error(), error);
            }
        });

        if self.target_drive != target_before {
            self.audit = None;
            self.audit_target.clear();
            self.candidates.clear();
            self.configuration_error = None;
            self.apply_confirmation.clear();
            self.error = None;
        }
        if refresh_drives {
            self.refresh_drive_roots();
        }
        if start_scan {
            self.start_scan();
        }

        if let Some(audit) = &self.audit {
            crate::material_card(ui, theme, |ui| {
                ui.strong(
                    crate::language::text(language, "software_move_scan_summary")
                        .replace("{count}", &audit.entries.len().to_string())
                        .replace("{size}", &format!("{:.1}", audit.total_megabytes))
                        .replace("{target}", &self.audit_target),
                );
                for error in &audit.scan_errors {
                    ui.colored_label(
                        app_material::warning(),
                        format!(
                            "{} {error}",
                            crate::language::text(language, "software_move_scan_limited")
                        ),
                    );
                }
                egui::ScrollArea::vertical()
                    .id_salt("unified_software_move_audit")
                    .max_height(340.0)
                    .show(ui, |ui| {
                        for entry in &audit.entries {
                            egui::Frame::group(ui.style()).show(ui, |ui| {
                                ui.strong(&entry.name);
                                ui.label(
                                    crate::language::text(language, "software_move_entry_path")
                                        .replace("{path}", &entry.path),
                                );
                                ui.label(
                                    crate::language::text(language, "software_move_entry_size")
                                        .replace("{size}", &entry.byte_count.to_string()),
                                );
                                ui.label(
                                    crate::language::text(
                                        language,
                                        "software_move_entry_suggestion",
                                    )
                                    .replace("{suggestion}", &entry.suggestion),
                                );
                                if let Some(destination) = &entry.recommended_destination {
                                    ui.label(
                                        crate::language::text(
                                            language,
                                            "software_move_entry_recommended",
                                        )
                                        .replace("{path}", destination),
                                    );
                                }
                            });
                        }
                    });
            });
        }

        if let Some(error) = &self.configuration_error {
            crate::material_card(ui, theme, |ui| {
                ui.colored_label(
                    app_material::warning(),
                    crate::language::text(language, "software_move_allowlist_warning"),
                );
                ui.label(error);
            });
        }

        if self.audit.is_some() && !self.candidates.is_empty() {
            let eligible_count = self
                .candidates
                .iter()
                .filter(|candidate| candidate.eligible)
                .count();
            crate::material_card(ui, theme, |ui| {
                ui.strong(
                    crate::language::text(language, "software_move_candidates_title")
                        .replace("{count}", &self.candidates.len().to_string())
                        .replace("{eligible}", &eligible_count.to_string()),
                );
                ui.label(crate::language::text(
                    language,
                    "software_move_candidate_scope",
                ));
                egui::ScrollArea::vertical()
                    .id_salt("unified_portable_candidates")
                    .max_height(250.0)
                    .show(ui, |ui| {
                        for candidate in &self.candidates {
                            egui::Frame::group(ui.style()).show(ui, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    let color = if candidate.eligible {
                                        app_material::success()
                                    } else {
                                        app_material::warning()
                                    };
                                    ui.colored_label(
                                        color,
                                        crate::language::text(
                                            language,
                                            if candidate.eligible {
                                                "software_move_candidate_eligible"
                                            } else {
                                                "software_move_candidate_excluded"
                                            },
                                        ),
                                    );
                                    ui.strong(&candidate.name);
                                    ui.label(
                                        crate::language::text(
                                            language,
                                            "software_move_candidate_size",
                                        )
                                        .replace("{size}", &candidate.byte_count.to_string()),
                                    );
                                });
                                ui.label(candidate_reason(language, &candidate.reason));
                                ui.label(
                                    crate::language::text(
                                        language,
                                        "software_move_candidate_source",
                                    )
                                    .replace("{path}", &candidate.source_path),
                                );
                                ui.label(
                                    crate::language::text(
                                        language,
                                        "software_move_candidate_target",
                                    )
                                    .replace("{path}", &candidate.target_path),
                                );
                            });
                        }
                    });
                ui.horizontal_wrapped(|ui| {
                    ui.label(crate::language::text(
                        language,
                        "software_move_apply_confirmation",
                    ));
                    ui.add_enabled(
                        !host_busy && !self.is_busy(),
                        egui::TextEdit::singleline(&mut self.apply_confirmation)
                            .desired_width(190.0)
                            .hint_text(PORTABLE_APPLY_CONFIRMATION),
                    );
                    let preview_matches = same_drive(&self.audit_target, &self.target_drive);
                    if ui
                        .add_enabled(
                            !host_busy
                                && !self.is_busy()
                                && eligible_count > 0
                                && preview_matches
                                && same_drive(&self.target_drive, PORTABLE_TARGET_DRIVE)
                                && self.apply_confirmation == PORTABLE_APPLY_CONFIRMATION,
                            egui::Button::new(crate::language::text(
                                language,
                                "software_move_apply_button",
                            )),
                        )
                        .clicked()
                    {
                        self.start_apply(language);
                    }
                });
            });
        }

        if !self.results.is_empty() {
            crate::material_card(ui, theme, |ui| {
                ui.strong(crate::language::text(
                    language,
                    "software_move_results_title",
                ));
                for result in &self.results {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.colored_label(
                            if result.succeeded {
                                app_material::success()
                            } else {
                                app_material::error()
                            },
                            format!(
                                "{} · {}",
                                result.name,
                                portable_result_message(language, &result.message)
                            ),
                        );
                        if let Some(path) = &result.manifest_path {
                            ui.label(
                                crate::language::text(language, "software_move_manifest_path")
                                    .replace("{path}", path),
                            );
                        }
                        if let Some(path) = &result.quarantine_path {
                            ui.label(
                                crate::language::text(language, "software_move_quarantine_path")
                                    .replace("{path}", path),
                            );
                        }
                    });
                }
            });
        }

        crate::material_card(ui, theme, |ui| {
            ui.strong(crate::language::text(
                language,
                "software_move_restore_title",
            ));
            ui.label(crate::language::text(
                language,
                "software_move_restore_description",
            ));
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::language::text(
                    language,
                    "software_move_manifest_input",
                ));
                ui.add_enabled(
                    !host_busy && !self.is_busy(),
                    egui::TextEdit::singleline(&mut self.restore_manifest_path)
                        .desired_width(340.0),
                );
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::language::text(
                    language,
                    "software_move_restore_confirmation",
                ));
                ui.add_enabled(
                    !host_busy && !self.is_busy(),
                    egui::TextEdit::singleline(&mut self.restore_confirmation)
                        .desired_width(190.0)
                        .hint_text(PORTABLE_RESTORE_CONFIRMATION),
                );
                if ui
                    .add_enabled(
                        !host_busy
                            && !self.is_busy()
                            && !self.restore_manifest_path.trim().is_empty()
                            && self.restore_confirmation == PORTABLE_RESTORE_CONFIRMATION,
                        egui::Button::new(crate::language::text(
                            language,
                            "software_move_restore_button",
                        )),
                    )
                    .clicked()
                {
                    self.start_restore();
                }
            });
        });
    }

    fn refresh_drive_roots(&mut self) {
        self.drive_roots = self.drive_roots_provider.available_roots();
        let system_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
        self.drive_roots
            .retain(|root| !same_drive(root, &system_drive));
    }

    fn target_is_known_local(&self) -> bool {
        self.drive_roots
            .iter()
            .any(|root| same_drive(root, &self.target_drive))
    }

    fn start_scan(&mut self) {
        if self.is_busy() || self.target_drive.trim().is_empty() {
            return;
        }
        let target_drive = self.target_drive.trim().to_owned();
        let metrics_provider = Arc::clone(&self.metrics_provider);
        let applications_provider = Arc::clone(&self.applications_provider);
        let scanner = Arc::clone(&self.scanner);
        let target_validator = Arc::clone(&self.target_validator);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = metrics_provider
                .collect()
                .map_err(|error| error.to_string())
                .and_then(|metrics| {
                    let system_drive = metrics.system_drive.root;
                    let target_root = target_validator(&target_drive, &system_drive)?;
                    let applications =
                        applications_provider.collect(&system_drive, Some(&target_root));
                    let audit = scanner
                        .scan(&system_drive, &target_root, &applications.applications, 50)
                        .map_err(|error| error.to_string())?;
                    Ok(WorkerResult::Scan(SoftwareScanSnapshot {
                        target_drive: target_root,
                        audit,
                        candidates: applications.portable_candidates,
                        configuration_error: applications.configuration_error,
                    }))
                });
            let _ = sender.send(result);
        });
        self.audit = None;
        self.audit_target.clear();
        self.candidates.clear();
        self.configuration_error = None;
        self.apply_confirmation.clear();
        self.error = None;
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Scan);
    }

    fn start_apply(&mut self, language: crate::language::Language) {
        if self.is_busy() || self.apply_confirmation != PORTABLE_APPLY_CONFIRMATION {
            return;
        }
        let eligible = self
            .candidates
            .iter()
            .filter(|candidate| candidate.eligible)
            .cloned()
            .collect::<Vec<_>>();
        if eligible.is_empty()
            || !same_drive(&self.audit_target, &self.target_drive)
            || !same_drive(&self.target_drive, PORTABLE_TARGET_DRIVE)
        {
            self.error =
                Some(crate::language::text(language, "software_move_preview_required").to_owned());
            return;
        }
        let metrics_provider = Arc::clone(&self.metrics_provider);
        let applications_provider = Arc::clone(&self.applications_provider);
        let executor = Arc::clone(&self.migration_executor);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let results = match metrics_provider.collect() {
                Ok(metrics) => {
                    let audit = applications_provider
                        .collect(&metrics.system_drive.root, Some(PORTABLE_TARGET_DRIVE));
                    let run_id = app_core::operation_id::OperationId::new().to_string();
                    eligible
                        .iter()
                        .map(|shown| {
                            match audit.portable_candidates.iter().find(|candidate| {
                                candidate.name == shown.name
                                    && same_path(&candidate.source_path, &shown.source_path)
                                    && same_path(&candidate.target_path, &shown.target_path)
                                    && candidate.eligible
                            }) {
                                Some(candidate) => executor.apply(candidate, &run_id),
                                None => PortableMigrationResult {
                                    name: shown.name.clone(),
                                    source_path: shown.source_path.clone(),
                                    target_path: shown.target_path.clone(),
                                    quarantine_path: None,
                                    manifest_path: None,
                                    file_count: 0,
                                    byte_count: shown.byte_count,
                                    succeeded: false,
                                    message: crate::language::text(
                                        language,
                                        "software_move_candidate_changed",
                                    )
                                    .to_owned(),
                                },
                            }
                        })
                        .collect()
                }
                Err(error) => eligible
                    .iter()
                    .map(|candidate| PortableMigrationResult {
                        name: candidate.name.clone(),
                        source_path: candidate.source_path.clone(),
                        target_path: candidate.target_path.clone(),
                        quarantine_path: None,
                        manifest_path: None,
                        file_count: 0,
                        byte_count: candidate.byte_count,
                        succeeded: false,
                        message: format!(
                            "{} {error}",
                            crate::language::text(language, "software_move_pre_apply_failed")
                        ),
                    })
                    .collect(),
            };
            let _ = sender.send(Ok(WorkerResult::Apply(results)));
        });
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Apply);
        self.results.clear();
        self.apply_confirmation.clear();
        self.error = None;
    }

    fn start_restore(&mut self) {
        if self.is_busy()
            || self.restore_manifest_path.trim().is_empty()
            || self.restore_confirmation != PORTABLE_RESTORE_CONFIRMATION
        {
            return;
        }
        let manifest_path = self.restore_manifest_path.trim().to_owned();
        let executor = Arc::clone(&self.migration_executor);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(Ok(WorkerResult::Restore(executor.restore(&manifest_path))));
        });
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Restore);
        self.results.clear();
        self.restore_confirmation.clear();
        self.error = None;
    }
}

fn same_drive(left: &str, right: &str) -> bool {
    left.trim()
        .trim_matches('"')
        .trim_end_matches(['\\', '/'])
        .eq_ignore_ascii_case(right.trim().trim_matches('"').trim_end_matches(['\\', '/']))
}

fn same_path(left: &str, right: &str) -> bool {
    left.trim_end_matches(['\\', '/'])
        .eq_ignore_ascii_case(right.trim_end_matches(['\\', '/']))
}

fn candidate_reason(language: crate::language::Language, reason: &str) -> String {
    let (key, detail) = match reason {
        "Candidate failed safety checks." => ("software_move_reason_failed", None),
        "Candidate requires name, sourcePath, and targetPath." => {
            ("software_move_reason_fields", None)
        }
        "Source path must be located on the system drive." => {
            ("software_move_reason_system_drive", None)
        }
        "目标盘不可用。" => ("software_move_reason_target_unavailable", None),
        "Target path must be located on D:." => ("software_move_reason_target_d", None),
        "Source path is protected and cannot be migrated." => {
            ("software_move_reason_protected", None)
        }
        "The same source path appears more than once in the allowlist." => {
            ("software_move_reason_duplicate", None)
        }
        "Target path already exists." => ("software_move_reason_target_exists", None),
        "Candidate passed safety checks." => ("software_move_reason_passed", None),
        _ if reason.starts_with("Invalid source path: ") => (
            "software_move_reason_invalid_source",
            Some(reason.trim_start_matches("Invalid source path: ")),
        ),
        _ if reason.starts_with("Invalid target path: ") => (
            "software_move_reason_invalid_target",
            Some(reason.trim_start_matches("Invalid target path: ")),
        ),
        _ if reason.starts_with("Source path must be an existing directory: ") => (
            "software_move_reason_missing_source",
            Some(reason.trim_start_matches("Source path must be an existing directory: ")),
        ),
        _ => return reason.to_owned(),
    };
    let template = crate::language::text(language, key);
    match detail {
        Some(detail) => template.replace("{path}", detail),
        None => template.to_owned(),
    }
}

fn localized_error(language: crate::language::Language, error: &str) -> String {
    let (key, detail) = match error {
        "软件目录扫描目前仅支持 Windows。" => {
            ("software_move_error_windows_only", None)
        }
        "系统盘路径无效。" => ("software_move_error_system_drive", None),
        "软件搬家推荐目标不能是系统盘。" => {
            ("software_move_error_system_target", None)
        }
        _ if error.starts_with("软件搬家目标必须是固定盘：") => (
            "software_move_error_fixed_target",
            Some(error.trim_start_matches("软件搬家目标必须是固定盘：")),
        ),
        _ if error.starts_with("软件搬家目标必须是已就绪固定盘：") => (
            "software_move_error_drive_unavailable",
            Some(error.trim_start_matches("软件搬家目标必须是已就绪固定盘：")),
        ),
        _ => return error.to_owned(),
    };
    match detail {
        Some(detail) => crate::language::text(language, key).replace("{detail}", detail),
        None => crate::language::text(language, key).to_owned(),
    }
}

fn portable_result_message(language: crate::language::Language, message: &str) -> String {
    if let Some(detail) = message.strip_prefix("目标盘空间不足：需要大于 ") {
        let (required, available) = detail
            .split_once(" 字节，当前可用 ")
            .unwrap_or((detail, "未知"));
        let available = available.trim_end_matches(" 字节。");
        return crate::language::text(language, "software_move_result_space_insufficient")
            .replace("{required}", required)
            .replace("{available}", available);
    }
    if let Some(detail) =
        message.strip_prefix("目标文件清单或 SHA-256 不匹配；源目录保留，目标副本位于 ")
    {
        return crate::language::text(language, "software_move_result_manifest_mismatch")
            .replace("{detail}", detail.trim_end_matches('。'));
    }
    for (prefix, key) in [
        ("读取源目录失败：", "software_move_result_read_source"),
        (
            "读取目标盘可用空间失败：",
            "software_move_result_read_space",
        ),
        (
            "创建迁移目标父目录失败：",
            "software_move_result_create_target_parent",
        ),
        (
            "创建迁移隔离目录失败：",
            "software_move_result_create_quarantine",
        ),
        (
            "保存迁移清单失败；源目录保留：",
            "software_move_result_save_manifest",
        ),
        (
            "迁移路径经过重解析点：",
            "software_move_result_reparse_path",
        ),
        (
            "读取目标目录失败；源目录保留，目标副本位于 ",
            "software_move_result_read_target",
        ),
        (
            "复制失败；源目录保留，目标可能含部分文件 ",
            "software_move_result_copy_failed",
        ),
        (
            "目标副本已验证，但原目录未能移入隔离区；源：",
            "software_move_result_quarantine_failed",
        ),
        (
            "原目录已移入隔离区，但更新清单状态失败；隔离位置：",
            "software_move_result_manifest_update_failed",
        ),
        (
            "原目录已还原，但清单状态更新失败：",
            "software_move_result_manifest_update_failed",
        ),
        ("读取迁移清单失败：", "software_move_result_read_manifest"),
        ("解析迁移清单失败：", "software_move_result_parse_manifest"),
        ("读取隔离目录失败：", "software_move_result_read_quarantine"),
    ] {
        if let Some(detail) = message.strip_prefix(prefix) {
            return crate::language::text(language, key).replace("{detail}", detail);
        }
    }
    let (key, detail) = match message {
        "便携应用迁移目前仅支持 Windows。" => {
            ("software_move_result_windows_only", None)
        }
        "便携应用迁移还原目前仅支持 Windows。" => {
            ("software_move_result_restore_windows_only", None)
        }
        "迁移运行编号格式无效。" => ("software_move_result_invalid_run_id", None),
        "执行便携应用迁移需要以管理员身份运行。" => {
            ("software_move_result_admin_required", None)
        }
        "还原便携应用需要以管理员身份运行。" => {
            ("software_move_result_restore_admin_required", None)
        }
        "源目录已变化、目标已存在或源目标路径重叠，迁移已阻止。" => {
            ("software_move_result_source_changed", None)
        }
        "源目录必须位于系统盘，目标目录必须位于非系统固定盘。" => {
            ("software_move_result_drive_policy", None)
        }
        "源目录为空或无法读取任何文件，迁移已阻止。" => {
            ("software_move_result_empty_source", None)
        }
        "迁移目标在执行期间已出现，未覆盖现有目录。" => {
            ("software_move_result_target_appeared", None)
        }
        "迁移隔离目标已存在。" => ("software_move_result_quarantine_exists", None),
        "该迁移清单已还原。" => ("software_move_result_already_restored", None),
        "迁移清单状态不支持还原。" => ("software_move_result_manifest_state", None),
        "隔离目录与迁移清单不匹配，已阻止还原。" => {
            ("software_move_result_quarantine_mismatch", None)
        }
        "清单必须位于应用的 migration quarantine 目录中。" => {
            ("software_move_result_manifest_location", None)
        }
        "清单中的迁移项与当前 MigrationAllowlist 不匹配，已阻止还原。" => {
            ("software_move_result_allowlist_mismatch", None)
        }
        "清单中的还原路径超出允许目录。" => {
            ("software_move_result_restore_path", None)
        }
        "隔离目录真实路径超出应用隔离区。" => {
            ("software_move_result_quarantine_path", None)
        }
        "原目录的父目录不存在，已跳过还原。" => {
            ("software_move_result_parent_missing", None)
        }
        "无法解析原目录父路径。" => ("software_move_result_parent_invalid", None),
        "原位置已有目录；为避免覆盖，已跳过还原。" => {
            ("software_move_result_source_exists", None)
        }
        "原目录此前已还原并通过校验；清单状态已同步。" => {
            ("software_move_result_restore_reconciled", None)
        }
        "原目录已校验还原；目标盘副本保留，未自动删除。" => {
            ("software_move_result_restore_success", None)
        }
        _ if message.starts_with("迁移候选未通过审计：") => (
            "software_move_result_candidate_audit",
            Some(candidate_reason(
                language,
                message.trim_start_matches("迁移候选未通过审计："),
            )),
        ),
        _ if message.starts_with("迁移已校验；原目录保存在隔离区。清单：") => (
            "software_move_result_apply_success",
            Some(
                message
                    .trim_start_matches("迁移已校验；原目录保存在隔离区。清单：")
                    .to_owned(),
            ),
        ),
        _ if message.starts_with("还原原目录失败：") => (
            "software_move_result_restore_failed",
            Some(message.trim_start_matches("还原原目录失败：").to_owned()),
        ),
        _ => return message.to_owned(),
    };
    let template = crate::language::text(language, key);
    match detail {
        Some(detail) => template.replace("{detail}", &detail),
        None => template.to_owned(),
    }
}
