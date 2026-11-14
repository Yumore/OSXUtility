use app_core::cancellation::CancellationToken;
use app_core::high_resource_process::{
    HighResourceCandidate, HighResourceProcessScanner, HighResourceScanRequest,
    HighResourceScanResult, HighResourceScanStatus, ProcessDirectoryPreview,
    ProcessPersistenceKind, ProcessPersistenceReference, ProcessRemediationProvider,
    SignatureStatus, group_high_resource_candidates, same_directory_snapshot,
};
use app_core::status::OperationStatus;
use app_material::{ThemeMode, palette};
use eframe::egui;
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

struct GroupPreview {
    parent_directory: String,
    candidates: Vec<HighResourceCandidate>,
    directory: Result<ProcessDirectoryPreview, String>,
    directory_removed: bool,
    persistence_references: Vec<ProcessPersistenceReference>,
    persistence_error: Option<String>,
}

struct PreviewBatch {
    groups: Vec<GroupPreview>,
    cancelled: bool,
}

struct CandidateStopOutcome {
    process_id: u32,
    name: String,
    termination: Result<(), String>,
    persistence: Vec<(String, Result<(), String>)>,
}

struct DirectoryRemovalRequest {
    parent_directory: String,
    preview: ProcessDirectoryPreview,
    candidate_ids: Vec<u32>,
    references: Vec<ProcessPersistenceReference>,
}

#[derive(Default)]
struct StopReport {
    candidates: Vec<CandidateStopOutcome>,
    directories: Vec<(String, Result<(), String>)>,
}

struct ConfirmationCandidate {
    process_id: u32,
    name: String,
    image_path: String,
}

pub(super) struct HighResourceProcessPanel {
    activity_task_handle: crate::activity_task_handle::ActivityTaskHandle,
    scanner: Arc<dyn HighResourceProcessScanner>,
    remediation: Arc<dyn ProcessRemediationProvider>,
    tool_root: String,
    result: Option<HighResourceScanResult>,
    groups: Vec<GroupPreview>,
    scan_receiver: Option<Receiver<Result<HighResourceScanResult, String>>>,
    preview_receiver: Option<Receiver<PreviewBatch>>,
    scan_cancellation: Option<CancellationToken>,
    scan_cancel_sent: bool,
    scan_activity: Option<crate::activity_task_reporter::ActivityTaskReporter>,
    preview_incomplete: bool,
    scan_running: bool,
    error: Option<String>,
    selected_process_ids: BTreeSet<u32>,
    selected_reference_keys: BTreeSet<(u32, String, String)>,
    selected_directory_keys: BTreeSet<String>,
    stop_confirmation_pending: bool,
    stop_receiver: Option<Receiver<StopReport>>,
    remediation_activity: Option<crate::activity_task_reporter::ActivityTaskReporter>,
    stop_running: bool,
    stop_result: StopReport,
    history_events: Vec<(String, String, String)>,
}

impl HighResourceProcessPanel {
    pub(super) fn new(
        activity_task_handle: crate::activity_task_handle::ActivityTaskHandle,
        scanner: Arc<dyn HighResourceProcessScanner>,
        remediation: Arc<dyn ProcessRemediationProvider>,
        tool_root: String,
    ) -> Self {
        Self {
            activity_task_handle,
            scanner,
            remediation,
            tool_root,
            result: None,
            groups: Vec::new(),
            scan_receiver: None,
            preview_receiver: None,
            scan_cancellation: None,
            scan_cancel_sent: false,
            scan_activity: None,
            preview_incomplete: false,
            scan_running: false,
            error: None,
            selected_process_ids: BTreeSet::new(),
            selected_reference_keys: BTreeSet::new(),
            selected_directory_keys: BTreeSet::new(),
            stop_confirmation_pending: false,
            stop_receiver: None,
            remediation_activity: None,
            stop_running: false,
            stop_result: StopReport::default(),
            history_events: Vec::new(),
        }
    }

    pub(super) fn is_running(&self) -> bool {
        self.scan_running || self.stop_running
    }

    pub(super) fn has_pending_confirmation(&self) -> bool {
        self.stop_confirmation_pending
    }

    pub(super) fn cancel_pending_confirmation(&mut self) {
        self.stop_confirmation_pending = false;
    }

    pub(super) fn take_history_events(&mut self) -> Vec<(String, String, String)> {
        std::mem::take(&mut self.history_events)
    }

    pub(super) fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
        self.poll_scan(context, language);
        self.poll_stop(context, language);
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        other_operations_busy: bool,
        elevated: bool,
    ) {
        let text = |key| crate::language::text(language, key);
        ui.heading(text("high_resource_title"));
        ui.label(text("high_resource_description"));
        ui.label(text("high_resource_thresholds"));
        ui.horizontal(|ui| {
            if self.scan_running {
                if ui.button(text("high_resource_cancel_scan")).clicked() {
                    self.cancel_scan(language);
                }
            } else {
                let can_scan =
                    !other_operations_busy && !self.stop_running && !self.stop_confirmation_pending;
                if ui
                    .add_enabled(can_scan, egui::Button::new(text("high_resource_scan")))
                    .clicked()
                {
                    self.start_scan(language);
                }
            }
            if ui
                .add_enabled(
                    elevated
                        && !other_operations_busy
                        && !self.scan_running
                        && !self.stop_running
                        && !self.stop_confirmation_pending
                        && !self.preview_incomplete
                        && !self.selected_process_ids.is_empty(),
                    egui::Button::new(text("high_resource_remediate_selected")),
                )
                .clicked()
            {
                self.request_remediation(language, elevated, other_operations_busy);
            }
        });
        if !elevated {
            ui.colored_label(
                app_material::warning(),
                text("high_resource_read_only_advisory"),
            );
        } else {
            ui.label(text("high_resource_remediation_advisory"));
        }
        if other_operations_busy {
            ui.colored_label(app_material::warning(), text("high_resource_busy"));
        }
        if self.scan_running {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(text("high_resource_scan_loading"));
            });
        }
        if self.stop_running {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(text("high_resource_remediation_loading"));
            });
        }
        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(result) = &self.result {
            ui.separator();
            ui.strong(
                text("high_resource_scan_summary")
                    .replace("{status}", scan_status_label(language, result.status))
                    .replace("{candidates}", &result.candidates.len().to_string())
                    .replace(
                        "{seconds}",
                        &(result.sample_milliseconds as f64 / 1000.0).to_string(),
                    ),
            );
        }
        self.show_results(ui, language, elevated, other_operations_busy);
        self.show_confirmation(ui.ctx(), theme, language);
    }

    fn show_results(
        &mut self,
        ui: &mut egui::Ui,
        language: crate::language::Language,
        elevated: bool,
        other_operations_busy: bool,
    ) {
        let Some(result) = &self.result else {
            if !self.scan_running {
                ui.label(crate::language::text(language, "high_resource_scan_prompt"));
            }
            return;
        };
        if result.candidates.is_empty() {
            ui.label(crate::language::text(language, "high_resource_scan_empty"));
            return;
        }
        let grouped_ids = self
            .groups
            .iter()
            .flat_map(|group| {
                group
                    .candidates
                    .iter()
                    .map(|candidate| candidate.process_id)
            })
            .collect::<HashSet<_>>();
        let candidates = &result.candidates;
        let groups = &self.groups;
        let panel_busy = self.scan_running || self.stop_running || self.stop_confirmation_pending;
        let selected_process_ids = &mut self.selected_process_ids;
        let selected_reference_keys = &mut self.selected_reference_keys;
        let selected_directory_keys = &mut self.selected_directory_keys;
        egui::ScrollArea::vertical()
            .id_salt("high_resource_results")
            .max_height(480.0)
            .show(ui, |ui| {
                for group in groups {
                    Self::show_group(
                        ui,
                        group,
                        selected_process_ids,
                        selected_reference_keys,
                        selected_directory_keys,
                        elevated,
                        other_operations_busy || panel_busy,
                        !self.preview_incomplete,
                        language,
                    );
                }
                for candidate in candidates
                    .iter()
                    .filter(|candidate| !grouped_ids.contains(&candidate.process_id))
                {
                    ui.separator();
                    ui.label(crate::language::text(
                        language,
                        "high_resource_unpreviewed_candidate",
                    ));
                    render_candidate(ui, candidate, language);
                }
            });
        self.show_stop_results(ui, language);
    }

    fn show_group(
        ui: &mut egui::Ui,
        group: &GroupPreview,
        selected_process_ids: &mut BTreeSet<u32>,
        selected_reference_keys: &mut BTreeSet<(u32, String, String)>,
        selected_directory_keys: &mut BTreeSet<String>,
        elevated: bool,
        operations_busy: bool,
        preview_complete: bool,
        language: crate::language::Language,
    ) {
        let text = |key| crate::language::text(language, key);
        ui.separator();
        let eligible_count = group
            .candidates
            .iter()
            .filter(|candidate| candidate.candidate_eligible)
            .count();
        ui.strong(
            text("high_resource_group_title")
                .replace("{path}", &group.parent_directory)
                .replace("{count}", &eligible_count.to_string()),
        );
        ui.label(text("high_resource_persistence_scope"));
        if group.directory_removed {
            ui.colored_label(
                app_material::success(),
                text("high_resource_directory_removed"),
            );
        } else {
            match &group.directory {
                Ok(preview) if preview.protected => {
                    ui.colored_label(
                        app_material::warning(),
                        text("high_resource_directory_protected"),
                    );
                }
                Ok(preview) => {
                    ui.label(
                        text("high_resource_directory_summary")
                            .replace("{files}", &preview.file_count.to_string())
                            .replace("{directories}", &preview.directory_count.to_string())
                            .replace(
                                "{mib}",
                                &format!("{:.2}", preview.total_bytes as f64 / 1_048_576.0),
                            ),
                    );
                    egui::CollapsingHeader::new(
                        text("high_resource_directory_contents")
                            .replace("{}", &preview.items.len().to_string()),
                    )
                    .show(ui, |ui| {
                        let row_height = ui.text_style_height(&egui::TextStyle::Body);
                        egui::ScrollArea::vertical().max_height(220.0).show_rows(
                            ui,
                            row_height,
                            preview.items.len(),
                            |ui, range| {
                                for index in range {
                                    let item = &preview.items[index];
                                    ui.label(
                                        text("high_resource_directory_item")
                                            .replace("{path}", &item.relative_path)
                                            .replace(
                                                "{type}",
                                                if item.is_directory {
                                                    text("high_resource_directory")
                                                } else {
                                                    text("high_resource_file")
                                                },
                                            )
                                            .replace("{bytes}", &item.length.to_string())
                                            .replace(
                                                "{attributes}",
                                                &format!("0x{:08X}", item.attributes),
                                            )
                                            .replace(
                                                "{reparse}",
                                                if item.is_reparse_point {
                                                    text("high_resource_yes")
                                                } else {
                                                    text("high_resource_no")
                                                },
                                            ),
                                    );
                                }
                            },
                        );
                    });
                }
                Err(error) => {
                    ui.colored_label(app_material::error(), error);
                }
            }
        }
        if let Some(error) = &group.persistence_error {
            ui.colored_label(
                app_material::warning(),
                text("high_resource_persistence_error").replace("{}", error),
            );
        } else if group.persistence_references.is_empty() {
            ui.label(text("high_resource_no_persistence"));
        } else {
            ui.label(
                text("high_resource_persistence_count")
                    .replace("{}", &group.persistence_references.len().to_string()),
            );
            for reference in &group.persistence_references {
                let key = reference_key(reference);
                let candidate_selected = selected_process_ids.contains(&reference.process_id);
                let mut selected = candidate_selected
                    && selected_reference_keys.contains(&key)
                    && !group.directory_removed;
                let can_remove = elevated
                    && preview_complete
                    && reference.removable
                    && candidate_selected
                    && !operations_busy
                    && !group.directory_removed;
                ui.add_enabled(
                    can_remove,
                    egui::Checkbox::new(
                        &mut selected,
                        text("high_resource_persistence_reference")
                            .replace("{kind}", persistence_kind_label(language, reference.kind))
                            .replace("{location}", &reference.location)
                            .replace("{name}", &reference.name)
                            .replace("{target}", &reference.resolved_target),
                    ),
                );
                if selected {
                    selected_reference_keys.insert(key);
                } else {
                    selected_reference_keys.remove(&key);
                }
            }
        }
        for candidate in &group.candidates {
            let was_selected = selected_process_ids.contains(&candidate.process_id);
            let mut selected = was_selected && !group.directory_removed;
            let can_select = elevated
                && preview_complete
                && candidate.candidate_eligible
                && !operations_busy
                && !group.directory_removed;
            ui.add_enabled(
                can_select,
                egui::Checkbox::new(&mut selected, text("high_resource_select_candidate")),
            );
            if selected != was_selected {
                if selected {
                    selected_process_ids.insert(candidate.process_id);
                } else {
                    selected_process_ids.remove(&candidate.process_id);
                }
            }
            render_candidate(ui, candidate, language);
        }
        let candidate_ids = group
            .candidates
            .iter()
            .map(|candidate| candidate.process_id)
            .collect::<Vec<_>>();
        let all_candidates_selected = !candidate_ids.is_empty()
            && candidate_ids
                .iter()
                .all(|process_id| selected_process_ids.contains(process_id));
        let all_references_selected = group.persistence_references.iter().all(|reference| {
            reference.removable && selected_reference_keys.contains(&reference_key(reference))
        });
        let can_delete_directory = elevated
            && preview_complete
            && !group.directory_removed
            && all_candidates_selected
            && all_references_selected
            && group.persistence_error.is_none()
            && group
                .directory
                .as_ref()
                .is_ok_and(|preview| !preview.protected)
            && !operations_busy;
        let directory_key = directory_key(&group.parent_directory);
        let mut delete_directory = selected_directory_keys.contains(&directory_key);
        if !can_delete_directory {
            delete_directory = false;
        }
        ui.add_enabled(
            can_delete_directory,
            egui::Checkbox::new(
                &mut delete_directory,
                text("high_resource_delete_directory"),
            ),
        );
        if delete_directory {
            selected_directory_keys.insert(directory_key);
        } else {
            selected_directory_keys.remove(&directory_key);
        }
    }

    fn show_stop_results(&self, ui: &mut egui::Ui, language: crate::language::Language) {
        if self.stop_result.candidates.is_empty() && self.stop_result.directories.is_empty() {
            return;
        }
        let terminated = self
            .stop_result
            .candidates
            .iter()
            .filter(|outcome| outcome.termination.is_ok())
            .count();
        let failed = self.stop_result.candidates.len().saturating_sub(terminated);
        ui.separator();
        ui.strong(
            crate::language::text(language, "high_resource_result_summary")
                .replace("{stopped}", &terminated.to_string())
                .replace("{failed}", &failed.to_string()),
        );
        for outcome in &self.stop_result.candidates {
            let (color, status) = if outcome.termination.is_ok() {
                (
                    app_material::success(),
                    crate::language::text(language, "high_resource_status_stopped"),
                )
            } else {
                (
                    app_material::error(),
                    crate::language::text(language, "high_resource_status_failed"),
                )
            };
            ui.colored_label(
                color,
                format!("{} · PID {} · {}", outcome.name, outcome.process_id, status),
            );
            if let Err(error) = &outcome.termination {
                ui.small(error);
            }
            for (location, result) in &outcome.persistence {
                match result {
                    Ok(()) => ui.colored_label(
                        app_material::success(),
                        crate::language::text(language, "high_resource_persistence_removed")
                            .replace("{}", location),
                    ),
                    Err(error) => ui.colored_label(
                        app_material::error(),
                        crate::language::text(language, "high_resource_persistence_failed")
                            .replace("{location}", location)
                            .replace("{error}", error),
                    ),
                };
            }
        }
        for (directory, result) in &self.stop_result.directories {
            match result {
                Ok(()) => ui.colored_label(
                    app_material::success(),
                    crate::language::text(language, "high_resource_directory_removed_result")
                        .replace("{}", directory),
                ),
                Err(error) => ui.colored_label(
                    app_material::error(),
                    crate::language::text(language, "high_resource_directory_removal_failed")
                        .replace("{directory}", directory)
                        .replace("{error}", error),
                ),
            };
        }
    }

    fn show_confirmation(
        &mut self,
        context: &egui::Context,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
        if !self.stop_confirmation_pending {
            return;
        }
        let selected = self
            .groups
            .iter()
            .flat_map(|group| group.candidates.iter())
            .filter(|candidate| self.selected_process_ids.contains(&candidate.process_id))
            .map(|candidate| ConfirmationCandidate {
                process_id: candidate.process_id,
                name: candidate.name.clone(),
                image_path: candidate.image_path.clone(),
            })
            .collect::<Vec<_>>();
        let references = self
            .groups
            .iter()
            .flat_map(|group| group.persistence_references.iter())
            .filter(|reference| {
                self.selected_reference_keys
                    .contains(&reference_key(reference))
            })
            .collect::<Vec<_>>();
        let directories = self
            .groups
            .iter()
            .filter(|group| {
                self.selected_directory_keys
                    .contains(&directory_key(&group.parent_directory))
            })
            .map(|group| group.parent_directory.clone())
            .collect::<Vec<_>>();
        let mut confirm = false;
        let mut cancel = false;
        let mut dialog_open = true;
        egui::Window::new(crate::language::text(
            language,
            "high_resource_confirmation_title",
        ))
        .open(&mut dialog_open)
        .collapsible(false)
        .resizable(true)
        .frame(
            egui::Frame::new()
                .fill(palette(theme).surface_container)
                .corner_radius(egui::CornerRadius::same(18))
                .inner_margin(egui::Margin::same(16)),
        )
        .show(context, |ui| {
            ui.colored_label(
                app_material::error(),
                crate::language::text(language, "high_resource_confirmation_warning"),
            );
            for candidate in &selected {
                ui.label(
                    crate::language::text(language, "high_resource_confirmation_candidate")
                        .replace("{pid}", &candidate.process_id.to_string())
                        .replace("{name}", &candidate.name)
                        .replace("{path}", &candidate.image_path),
                );
            }
            for reference in &references {
                ui.label(
                    crate::language::text(language, "high_resource_confirmation_reference")
                        .replace("{kind}", persistence_kind_label(language, reference.kind))
                        .replace("{location}", &reference.location),
                );
            }
            for directory in &directories {
                ui.colored_label(
                    app_material::error(),
                    crate::language::text(language, "high_resource_confirmation_directory")
                        .replace("{}", directory),
                );
            }
            ui.horizontal(|ui| {
                if ui
                    .button(crate::language::text(
                        language,
                        "high_resource_confirm_remediation",
                    ))
                    .clicked()
                {
                    confirm = true;
                }
                if ui
                    .button(crate::language::text(language, "process_management_cancel"))
                    .clicked()
                {
                    cancel = true;
                }
            });
        });
        if confirm {
            self.stop_confirmation_pending = false;
            self.start_remediation(language);
        } else if cancel || !dialog_open {
            self.stop_confirmation_pending = false;
        }
    }

    fn start_scan(&mut self, language: crate::language::Language) {
        if self.scan_running || self.stop_running {
            return;
        }
        let scanner = Arc::clone(&self.scanner);
        let cancellation = CancellationToken::default();
        let mut activity = self.activity_task_handle.begin_cancellable(
            crate::language::text(language, "activity_task_high_resource_scan"),
            crate::language::text(language, "nav_process_management"),
            cancellation.clone(),
        );
        activity.progress(
            crate::language::text(language, "activity_task_high_resource_scan_stage"),
            None,
            None,
            String::new(),
        );
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = scanner
                .scan(&HighResourceScanRequest::default())
                .map_err(|error| error.to_string());
            let _ = sender.send(result);
        });
        self.result = None;
        self.groups.clear();
        self.scan_receiver = Some(receiver);
        self.preview_receiver = None;
        self.scan_cancellation = Some(cancellation);
        self.scan_cancel_sent = false;
        self.scan_activity = Some(activity);
        self.preview_incomplete = false;
        self.scan_running = true;
        self.error = None;
        self.selected_process_ids.clear();
        self.selected_reference_keys.clear();
        self.selected_directory_keys.clear();
        self.stop_result = StopReport::default();
    }

    fn cancel_scan(&mut self, language: crate::language::Language) {
        if let Some(cancellation) = &self.scan_cancellation {
            cancellation.cancel();
        }
        if self.scan_receiver.is_some() {
            self.scan_cancel_sent = true;
            if let Err(error) = self.scanner.cancel() {
                self.error = Some(
                    crate::language::text(language, "high_resource_cancel_failed")
                        .replace("{}", &error.to_string()),
                );
            }
        }
    }

    fn poll_scan(&mut self, context: &egui::Context, language: crate::language::Language) {
        let activity_cancelled = self
            .scan_cancellation
            .as_ref()
            .is_some_and(CancellationToken::is_cancelled);
        if activity_cancelled && self.scan_receiver.is_some() && !self.scan_cancel_sent {
            self.scan_cancel_sent = true;
            if let Err(error) = self.scanner.cancel() {
                self.error = Some(
                    crate::language::text(language, "high_resource_cancel_failed")
                        .replace("{}", &error.to_string()),
                );
            }
        }
        let received = self
            .scan_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(Ok(result))) => {
                self.scan_receiver = None;
                if result.status == HighResourceScanStatus::Cancelled {
                    self.scan_running = false;
                    let summary = crate::language::text(
                        language,
                        "activity_task_high_resource_scan_cancelled",
                    )
                    .to_owned();
                    self.finish_scan_activity(OperationStatus::Cancelled, summary);
                    self.scan_cancellation = None;
                    self.scan_cancel_sent = false;
                    self.result = Some(result);
                } else if result.candidates.is_empty() {
                    self.scan_running = false;
                    self.finish_scan_activity(
                        OperationStatus::Success,
                        scan_activity_summary(language, 0, 0, 0),
                    );
                    self.scan_cancellation = None;
                    self.scan_cancel_sent = false;
                    self.result = Some(result);
                } else {
                    self.result = Some(result.clone());
                    if let Some(activity) = self.scan_activity.as_mut() {
                        activity.progress(
                            crate::language::text(
                                language,
                                "activity_task_high_resource_preview_stage",
                            ),
                            None,
                            None,
                            String::new(),
                        );
                    }
                    self.start_group_previews(&result);
                }
            }
            Some(Ok(Err(error))) => {
                self.scan_receiver = None;
                self.scan_running = false;
                let cancelled = self
                    .scan_cancellation
                    .as_ref()
                    .is_some_and(CancellationToken::is_cancelled);
                self.finish_scan_activity(
                    if cancelled {
                        OperationStatus::Cancelled
                    } else {
                        OperationStatus::Failure
                    },
                    crate::language::text(
                        language,
                        if cancelled {
                            "activity_task_high_resource_scan_cancelled"
                        } else {
                            "activity_task_high_resource_failed"
                        },
                    )
                    .to_owned(),
                );
                self.scan_cancellation = None;
                self.scan_cancel_sent = false;
                self.error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.scan_receiver = None;
                self.scan_running = false;
                self.finish_scan_activity(
                    OperationStatus::Failure,
                    crate::language::text(language, "activity_task_high_resource_failed")
                        .to_owned(),
                );
                self.scan_cancellation = None;
                self.scan_cancel_sent = false;
                self.error =
                    Some(crate::language::text(language, "high_resource_scan_stopped").to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        let previews = self
            .preview_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match previews {
            Some(Ok(batch)) => {
                self.preview_receiver = None;
                self.scan_running = false;
                let candidates = self
                    .result
                    .as_ref()
                    .map_or(0, |result| result.candidates.len());
                let preview_errors = batch
                    .groups
                    .iter()
                    .filter(|group| group.directory.is_err() || group.persistence_error.is_some())
                    .count();
                let group_count = batch.groups.len();
                if batch.cancelled {
                    self.finish_scan_activity(
                        OperationStatus::Cancelled,
                        crate::language::text(
                            language,
                            "activity_task_high_resource_scan_cancelled",
                        )
                        .to_owned(),
                    );
                } else {
                    self.finish_scan_activity(
                        if preview_errors == 0 {
                            OperationStatus::Success
                        } else {
                            OperationStatus::Partial
                        },
                        scan_activity_summary(language, candidates, group_count, preview_errors),
                    );
                }
                self.scan_cancellation = None;
                self.scan_cancel_sent = false;
                self.groups = batch.groups;
                self.preview_incomplete = batch.cancelled;
                if batch.cancelled {
                    self.error = Some(
                        crate::language::text(language, "high_resource_preview_cancelled")
                            .to_owned(),
                    );
                }
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.preview_receiver = None;
                self.scan_running = false;
                let cancelled = self
                    .scan_cancellation
                    .as_ref()
                    .is_some_and(CancellationToken::is_cancelled);
                self.finish_scan_activity(
                    if cancelled {
                        OperationStatus::Cancelled
                    } else {
                        OperationStatus::Failure
                    },
                    crate::language::text(
                        language,
                        if cancelled {
                            "activity_task_high_resource_scan_cancelled"
                        } else {
                            "activity_task_high_resource_failed"
                        },
                    )
                    .to_owned(),
                );
                self.scan_cancellation = None;
                self.scan_cancel_sent = false;
                self.error = Some(
                    crate::language::text(language, "high_resource_preview_stopped").to_owned(),
                );
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.scan_running {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn start_group_previews(&mut self, result: &HighResourceScanResult) {
        let groups = group_high_resource_candidates(&result.candidates)
            .into_iter()
            .filter(|group| {
                group
                    .candidates
                    .iter()
                    .any(|candidate| candidate.candidate_eligible)
            })
            .collect::<Vec<_>>();
        let remediation = Arc::clone(&self.remediation);
        let tool_root = self.tool_root.clone();
        let cancellation = self.scan_cancellation.clone().unwrap_or_default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let mut previews = Vec::new();
            for group in groups {
                if worker_cancellation.is_cancelled() {
                    break;
                }
                let eligible = group
                    .candidates
                    .iter()
                    .filter(|candidate| candidate.candidate_eligible)
                    .collect::<Vec<_>>();
                let directory = match eligible.first() {
                    None => Err("No eligible candidates in this directory group.".to_owned()),
                    Some(first_candidate) => match remediation.preview(
                        &first_candidate.image_path,
                        &tool_root,
                        &worker_cancellation,
                    ) {
                        Err(error) => Err(error.to_string()),
                        Ok(first_preview) => {
                            let mut stable = true;
                            for candidate in eligible.iter().skip(1) {
                                match remediation.preview(
                                    &candidate.image_path,
                                    &tool_root,
                                    &worker_cancellation,
                                ) {
                                    Ok(next) if same_directory_snapshot(&next, &first_preview) => {}
                                    _ => {
                                        stable = false;
                                        break;
                                    }
                                }
                            }
                            if stable {
                                Ok(first_preview)
                            } else {
                                Err("Directory previews differed or failed; remediation is blocked.".to_owned())
                            }
                        }
                    },
                };
                let mut persistence_references = Vec::new();
                let mut persistence_error = None;
                for candidate in &eligible {
                    if worker_cancellation.is_cancelled() {
                        break;
                    }
                    match remediation.persistence_references(
                        candidate.process_id,
                        &candidate.image_path,
                        &worker_cancellation,
                    ) {
                        Ok(references) => persistence_references.extend(references),
                        Err(error) => persistence_error = Some(error.to_string()),
                    }
                }
                previews.push(GroupPreview {
                    parent_directory: group.parent_directory,
                    candidates: group.candidates,
                    directory,
                    directory_removed: false,
                    persistence_references,
                    persistence_error,
                });
            }
            let _ = sender.send(PreviewBatch {
                groups: previews,
                cancelled: worker_cancellation.is_cancelled(),
            });
        });
        self.groups.clear();
        self.preview_receiver = Some(receiver);
    }

    fn finish_scan_activity(&mut self, status: OperationStatus, summary: String) {
        if let Some(activity) = self.scan_activity.as_mut() {
            activity.finish(status, summary);
        }
        self.scan_activity = None;
    }

    fn request_remediation(
        &mut self,
        language: crate::language::Language,
        elevated: bool,
        other_operations_busy: bool,
    ) {
        if !elevated {
            self.error =
                Some(crate::language::text(language, "high_resource_admin_required").to_owned());
            return;
        }
        if self.preview_incomplete {
            self.error =
                Some(crate::language::text(language, "high_resource_preview_cancelled").to_owned());
            return;
        }
        if other_operations_busy || self.scan_running || self.stop_running {
            self.error = Some(crate::language::text(language, "high_resource_busy").to_owned());
            return;
        }
        if self.selected_process_ids.is_empty() {
            self.error =
                Some(crate::language::text(language, "high_resource_select_required").to_owned());
            return;
        }
        self.error = None;
        self.stop_confirmation_pending = true;
    }

    fn start_remediation(&mut self, language: crate::language::Language) {
        if self.stop_running || self.scan_running || self.preview_incomplete {
            return;
        }
        let selected = self
            .groups
            .iter()
            .flat_map(|group| group.candidates.iter())
            .filter(|candidate| {
                candidate.candidate_eligible
                    && self.selected_process_ids.contains(&candidate.process_id)
            })
            .cloned()
            .collect::<Vec<_>>();
        let selected_ids = selected
            .iter()
            .map(|candidate| candidate.process_id)
            .collect::<BTreeSet<_>>();
        if selected.is_empty() {
            self.error =
                Some(crate::language::text(language, "high_resource_selection_stale").to_owned());
            return;
        }
        let selected_references = self
            .groups
            .iter()
            .filter(|group| group.persistence_error.is_none())
            .flat_map(|group| group.persistence_references.iter())
            .filter(|reference| {
                reference.removable
                    && selected_ids.contains(&reference.process_id)
                    && self
                        .selected_reference_keys
                        .contains(&reference_key(reference))
            })
            .cloned()
            .collect::<Vec<_>>();
        let directory_removals = self
            .groups
            .iter()
            .filter(|group| {
                self.selected_directory_keys
                    .contains(&directory_key(&group.parent_directory))
            })
            .filter_map(|group| {
                let preview = group.directory.as_ref().ok()?.clone();
                Some(DirectoryRemovalRequest {
                    parent_directory: group.parent_directory.clone(),
                    preview,
                    candidate_ids: group
                        .candidates
                        .iter()
                        .map(|candidate| candidate.process_id)
                        .collect(),
                    references: group.persistence_references.clone(),
                })
            })
            .collect::<Vec<_>>();
        let remediation = Arc::clone(&self.remediation);
        let tool_root = self.tool_root.clone();
        let mut activity = self.activity_task_handle.begin(
            crate::language::text(language, "activity_task_high_resource_remediation"),
            crate::language::text(language, "nav_process_management"),
        );
        activity.progress(
            crate::language::text(language, "activity_task_high_resource_remediation_stage"),
            None,
            None,
            String::new(),
        );
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let outcomes: Vec<CandidateStopOutcome> = selected
                .into_iter()
                .map(|candidate| {
                    let termination = remediation
                        .terminate_candidate(&candidate, &tool_root)
                        .map_err(|error| error.to_string());
                    let persistence = selected_references
                        .iter()
                        .filter(|reference| reference.process_id == candidate.process_id)
                        .map(|reference| {
                            let result = if termination.is_ok() {
                                remediation
                                    .remove_persistence_reference(
                                        reference,
                                        &CancellationToken::default(),
                                    )
                                    .map_err(|error| error.to_string())
                            } else {
                                Err(
                                    "Process was not stopped; persistence reference was retained."
                                        .to_owned(),
                                )
                            };
                            (reference.location.clone(), result)
                        })
                        .collect();
                    CandidateStopOutcome {
                        process_id: candidate.process_id,
                        name: candidate.name,
                        termination,
                        persistence,
                    }
                })
                .collect();
            let directories = directory_removals
                .into_iter()
                .map(|request| {
                    let all_selected_and_stopped = !request.candidate_ids.is_empty()
                        && request.candidate_ids.iter().all(|process_id| {
                            selected_ids.contains(process_id)
                                && outcomes.iter().any(|outcome| {
                                    outcome.process_id == *process_id && outcome.termination.is_ok()
                                })
                        });
                    let all_references_removed = request.references.iter().all(|reference| {
                        reference.removable
                            && selected_references.iter().any(|selected_reference| {
                                selected_reference.process_id == reference.process_id
                                    && selected_reference.location == reference.location
                                    && selected_reference.fingerprint == reference.fingerprint
                            })
                            && outcomes.iter().any(|outcome| {
                                outcome.process_id == reference.process_id
                                    && outcome.persistence.iter().any(|(location, result)| {
                                        location == &reference.location && result.is_ok()
                                    })
                            })
                    });
                    let removal = if !all_selected_and_stopped {
                        Err("Every anomalous candidate in the directory must be selected and stopped.".to_owned())
                    } else if !all_references_removed {
                        Err("Persistence references remain or could not be removed.".to_owned())
                    } else {
                        remediation
                            .remove_parent_directory(
                                &request.preview,
                                &tool_root,
                                &request.candidate_ids,
                            )
                            .map_err(|error| error.to_string())
                    };
                    (request.parent_directory, removal)
                })
                .collect();
            let _ = sender.send(StopReport {
                candidates: outcomes,
                directories,
            });
        });
        self.stop_receiver = Some(receiver);
        self.remediation_activity = Some(activity);
        self.stop_running = true;
        self.error = None;
        self.stop_result = StopReport::default();
    }

    fn poll_stop(&mut self, context: &egui::Context, language: crate::language::Language) {
        let received = self
            .stop_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(results)) => {
                self.stop_receiver = None;
                self.stop_running = false;
                for outcome in &results.candidates {
                    let removed = outcome
                        .persistence
                        .iter()
                        .filter(|(_, result)| result.is_ok())
                        .map(|(location, _)| location.as_str())
                        .collect::<BTreeSet<_>>();
                    for group in &mut self.groups {
                        group.persistence_references.retain(|reference| {
                            reference.process_id != outcome.process_id
                                || !removed.contains(reference.location.as_str())
                        });
                    }
                }
                for (directory, result) in &results.directories {
                    if result.is_ok() {
                        for group in &mut self.groups {
                            if group.parent_directory.eq_ignore_ascii_case(directory) {
                                group.directory_removed = true;
                                group.persistence_references.clear();
                            }
                        }
                    }
                }
                let stopped = results
                    .candidates
                    .iter()
                    .filter(|outcome| outcome.termination.is_ok())
                    .count();
                let persistence_removed = results
                    .candidates
                    .iter()
                    .flat_map(|outcome| outcome.persistence.iter())
                    .filter(|(_, result)| result.is_ok())
                    .count();
                let directories_removed = results
                    .directories
                    .iter()
                    .filter(|(_, result)| result.is_ok())
                    .count();
                let operation_count = results.candidates.len()
                    + results
                        .candidates
                        .iter()
                        .map(|outcome| outcome.persistence.len())
                        .sum::<usize>()
                    + results.directories.len();
                let completed_count = stopped + persistence_removed + directories_removed;
                let failed_count = operation_count.saturating_sub(completed_count);
                if let Some(activity) = self.remediation_activity.as_mut() {
                    activity.finish(
                        if failed_count == 0 {
                            OperationStatus::Success
                        } else if completed_count == 0 {
                            OperationStatus::Failure
                        } else {
                            OperationStatus::Partial
                        },
                        crate::language::text_with_values(
                            language,
                            "activity_task_high_resource_remediation_result",
                            &[
                                ("processes", stopped.to_string()),
                                ("references", persistence_removed.to_string()),
                                ("directories", directories_removed.to_string()),
                                ("failed", failed_count.to_string()),
                            ],
                        ),
                    );
                }
                self.remediation_activity = None;
                self.history_events.push((
                    "High-resource candidate remediation".to_owned(),
                    "Selected Windows process candidates".to_owned(),
                    format!(
                        "Terminated {stopped}; removed {persistence_removed} persistence reference(s); removed {directories_removed} directory group(s)."
                    ),
                ));
                self.stop_result = results;
                self.selected_process_ids.clear();
                self.selected_reference_keys.clear();
                self.selected_directory_keys.clear();
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.stop_receiver = None;
                self.stop_running = false;
                if let Some(activity) = self.remediation_activity.as_mut() {
                    activity.finish(
                        OperationStatus::Failure,
                        crate::language::text(language, "activity_task_high_resource_failed"),
                    );
                }
                self.remediation_activity = None;
                self.error = Some(
                    crate::language::text(language, "high_resource_remediation_stopped").to_owned(),
                );
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.stop_running {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }
}

fn scan_activity_summary(
    language: crate::language::Language,
    candidates: usize,
    groups: usize,
    failed: usize,
) -> String {
    crate::language::text_with_values(
        language,
        "activity_task_high_resource_scan_result",
        &[
            ("candidates", candidates.to_string()),
            ("groups", groups.to_string()),
            ("failed", failed.to_string()),
        ],
    )
}

fn render_candidate(
    ui: &mut egui::Ui,
    candidate: &HighResourceCandidate,
    language: crate::language::Language,
) {
    let text = |key| crate::language::text(language, key);
    ui.horizontal(|ui| {
        ui.strong(
            text("high_resource_candidate_heading")
                .replace("{name}", &candidate.name)
                .replace("{pid}", &candidate.process_id.to_string())
                .replace("{cpu}", &format!("{:.2}", candidate.cpu_percent)),
        );
        ui.label(text("high_resource_private_memory").replace(
            "{}",
            &format_optional_bytes(candidate.private_bytes, language),
        ));
        ui.label(text("high_resource_signature_status").replace(
            "{}",
            signature_status_label(language, candidate.signature.status),
        ));
    });
    ui.label(text("high_resource_image_path").replace("{}", &candidate.image_path));
    ui.label(text("high_resource_signature_detail").replace("{}", &candidate.signature.message));
    if let Some(hash) = &candidate.signature.file_hash {
        ui.small(text("high_resource_signature_hash").replace("{}", hash));
    }
    ui.label(text("high_resource_candidate_eligible").replace(
        "{}",
        if candidate.candidate_eligible {
            text("high_resource_yes")
        } else {
            text("high_resource_no")
        },
    ));
}

fn format_optional_bytes(bytes: Option<u64>, language: crate::language::Language) -> String {
    bytes
        .map(|bytes| format!("{:.2} MiB", bytes as f64 / 1_048_576.0))
        .unwrap_or_else(|| crate::language::text(language, "high_resource_unknown").to_owned())
}

fn scan_status_label(
    language: crate::language::Language,
    status: HighResourceScanStatus,
) -> &'static str {
    let key = match status {
        HighResourceScanStatus::Success => "high_resource_scan_status_success",
        HighResourceScanStatus::Partial => "high_resource_scan_status_candidates",
        HighResourceScanStatus::Cancelled => "high_resource_scan_status_cancelled",
    };
    crate::language::text(language, key)
}

fn signature_status_label(
    language: crate::language::Language,
    status: SignatureStatus,
) -> &'static str {
    let key = match status {
        SignatureStatus::Valid => "high_resource_signature_valid",
        SignatureStatus::NotSigned => "high_resource_signature_not_signed",
        SignatureStatus::HashMismatch => "high_resource_signature_hash_mismatch",
        SignatureStatus::NotTrusted => "high_resource_signature_not_trusted",
        SignatureStatus::Unknown => "high_resource_signature_unknown",
    };
    crate::language::text(language, key)
}

fn persistence_kind_label(
    language: crate::language::Language,
    kind: ProcessPersistenceKind,
) -> &'static str {
    let key = match kind {
        ProcessPersistenceKind::RegistryValue => "high_resource_persistence_registry",
        ProcessPersistenceKind::StartupShortcut => "high_resource_persistence_shortcut",
        ProcessPersistenceKind::Service => "high_resource_persistence_service",
        ProcessPersistenceKind::ScheduledTask => "high_resource_persistence_task",
    };
    crate::language::text(language, key)
}

fn reference_key(reference: &ProcessPersistenceReference) -> (u32, String, String) {
    (
        reference.process_id,
        reference.location.clone(),
        reference.fingerprint.clone(),
    )
}

fn directory_key(path: &str) -> String {
    path.replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}
