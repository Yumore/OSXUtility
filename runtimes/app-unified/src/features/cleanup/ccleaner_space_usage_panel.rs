use crate::activity_task_handle::ActivityTaskHandle;
use crate::activity_task_reporter::ActivityTaskReporter;
use crate::{language::Language, material_card};
use app_core::cancellation::CancellationToken;
use app_core::ccleaner_space_usage::{
    CCleanerSpaceUsageProvider, SpaceCandidate, SpaceDeleteMode, SpaceDeleteProgress,
    SpaceDeleteResult, SpaceItemKind, SpaceScanOptions, SpaceScanProgress, SpaceScanResult,
    CCLEANER_SPACE_MAX_SELECTION,
};
use app_material::ThemeMode;
use eframe::egui::{self, RichText, TextEdit};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

const MIB: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ActiveOperation {
    Scan,
    Delete,
    Reveal,
}

enum WorkerMessage {
    Scan(Result<SpaceScanResult, String>),
    Delete(Result<SpaceDeleteResult, String>),
    Reveal(Result<(), String>),
}

enum RowAction {
    None,
    Reveal(String),
}

enum DeleteReportLine {
    Recycled(String),
    Deleted(String),
    Failed(String, String, bool),
    Cancelled,
}

/// Material panel for C Cleaner Plus top-level disk-usage analysis.
/// The result list is a read-only preview; actions require selection, a second review,
/// a mode-specific phrase, and backend identity/path/safety checks.
pub(super) struct CCleanerSpaceUsagePanel {
    activity_tasks: ActivityTaskHandle,
    activity: Option<ActivityTaskReporter>,
    provider: Arc<dyn CCleanerSpaceUsageProvider>,
    available_roots: Vec<String>,
    selected_roots: BTreeSet<String>,
    custom_root: String,
    min_size_mib: u32,
    result: Option<SpaceScanResult>,
    selected: BTreeSet<String>,
    mode: SpaceDeleteMode,
    pending_confirmation: bool,
    confirmation: String,
    scan_progress: Arc<Mutex<Option<SpaceScanProgress>>>,
    delete_progress: Arc<Mutex<Option<SpaceDeleteProgress>>>,
    cancellation: CancellationToken,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    active_operation: Option<ActiveOperation>,
    entry_scan_pending: bool,
    delete_result: Option<SpaceDeleteResult>,
    requested_delete_count: usize,
    delete_report: Vec<DeleteReportLine>,
    error: Option<String>,
    notice: Option<String>,
}

impl CCleanerSpaceUsagePanel {
    pub(super) fn new(
        activity_tasks: ActivityTaskHandle,
        provider: Arc<dyn CCleanerSpaceUsageProvider>,
    ) -> Self {
        let available_roots = provider.available_roots();
        let selected_roots = available_roots
            .iter()
            .find(|root| root.starts_with("C:"))
            .or_else(|| available_roots.first())
            .cloned()
            .into_iter()
            .collect();
        Self {
            activity_tasks,
            activity: None,
            provider,
            available_roots,
            selected_roots,
            custom_root: String::new(),
            min_size_mib: 100,
            result: None,
            selected: BTreeSet::new(),
            mode: SpaceDeleteMode::Recycle,
            pending_confirmation: false,
            confirmation: String::new(),
            scan_progress: Arc::new(Mutex::new(None)),
            delete_progress: Arc::new(Mutex::new(None)),
            cancellation: CancellationToken::default(),
            receiver: None,
            active_operation: None,
            entry_scan_pending: false,
            delete_result: None,
            requested_delete_count: 0,
            delete_report: Vec::new(),
            error: None,
            notice: None,
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.active_operation.is_some()
    }

    pub(super) fn refresh_on_entry(&mut self, host_busy: bool, language: Language) {
        self.entry_scan_pending = true;
        if !self.has_local_entry_target() {
            self.error = Some("Automatic scans only run on local directories without reparse points. Use Scan to validate a custom path.".to_owned());
            return;
        }
        self.try_start_entry_scan(host_busy, language);
    }

    pub(super) fn clear_entry_scan_pending(&mut self) {
        self.entry_scan_pending = false;
    }

    pub(super) fn poll(&mut self, context: &egui::Context, language: Language) {
        self.poll_worker(language);
        self.report_activity_progress(language);
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(120));
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        host_busy: bool,
    ) {
        self.poll(ui.ctx(), language);
        material_card(ui, theme, |ui| self.show_contents(ui, language, host_busy));
    }

    fn show_contents(&mut self, ui: &mut egui::Ui, language: Language, host_busy: bool) {
        let text = |key| crate::language::text(language, key);
        ui.label(text("space_usage_intro"));
        ui.label(text("space_usage_scan_note"));
        ui.colored_label(app_material::warning(), text("space_usage_recycle_risk"));
        ui.add_space(8.0);

        let editing_enabled = !host_busy && !self.is_busy() && !self.pending_confirmation;
        let mut scan_options_changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(text("space_usage_drives"));
            for root in self.available_roots.clone() {
                let mut checked = self.selected_roots.contains(&root);
                if ui
                    .add_enabled(
                        editing_enabled && self.custom_root.trim().is_empty(),
                        egui::Checkbox::new(&mut checked, &root),
                    )
                    .changed()
                {
                    if checked {
                        self.selected_roots.insert(root.clone());
                    } else {
                        self.selected_roots.remove(&root);
                    }
                    scan_options_changed = true;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(text("space_usage_custom_directory"));
            scan_options_changed |= ui
                .add_enabled(
                    editing_enabled,
                    TextEdit::singleline(&mut self.custom_root)
                        .desired_width(280.0)
                        .hint_text(text("space_usage_custom_directory_hint")),
                )
                .changed();
            if ui
                .add_enabled(
                    editing_enabled,
                    egui::Button::new(text("space_usage_choose")),
                )
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                    self.custom_root = path.to_string_lossy().into_owned();
                    scan_options_changed = true;
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label(text("space_usage_minimum_size"));
            scan_options_changed |= ui
                .add_enabled(
                    editing_enabled,
                    egui::DragValue::new(&mut self.min_size_mib).range(0..=102_400),
                )
                .changed();
        });
        if scan_options_changed {
            self.invalidate_preview();
        }
        self.try_start_entry_scan(host_busy, language);
        match self.active_operation {
            Some(ActiveOperation::Scan) => {
                crate::loading(ui, text("space_usage_loading_scan"));
                if let Some(progress) = self.scan_progress.lock().ok().and_then(|slot| slot.clone())
                {
                    ui.small(
                        text("space_usage_scan_progress")
                            .replace("{path}", &progress.current_root)
                            .replace("{scanned}", &progress.scanned_entries.to_string())
                            .replace("{candidates}", &progress.candidates_found.to_string()),
                    );
                }
            }
            Some(ActiveOperation::Delete) => {
                crate::loading(ui, text("space_usage_loading_delete"));
                if let Some(progress) = self
                    .delete_progress
                    .lock()
                    .ok()
                    .and_then(|slot| slot.clone())
                {
                    ui.small(
                        text("space_usage_delete_progress")
                            .replace("{completed}", &progress.completed.to_string())
                            .replace("{total}", &progress.total.to_string())
                            .replace("{path}", &progress.current_path),
                    );
                }
            }
            Some(ActiveOperation::Reveal) => crate::loading(ui, text("space_usage_loading_reveal")),
            None => {}
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !host_busy && !self.is_busy(),
                    egui::Button::new(text("space_usage_scan_again")),
                )
                .clicked()
            {
                self.start_scan(host_busy, language);
            }
            if ui
                .add_enabled(
                    self.active_operation == Some(ActiveOperation::Scan)
                        || self.active_operation == Some(ActiveOperation::Delete),
                    egui::Button::new(text("space_usage_stop")),
                )
                .clicked()
            {
                self.cancellation.cancel();
                self.notice = None;
            }
        });
        if let Some(error) = &self.error {
            ui.colored_label(
                app_material::error(),
                localize_space_message(language, error),
            );
        }
        if let Some(notice) = &self.notice {
            ui.colored_label(
                app_material::primary(),
                localize_space_message(language, notice),
            );
        }
        if !self.delete_report.is_empty() {
            ui.group(|ui| {
                ui.label(RichText::new(text("space_usage_previous_result")).strong());
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for line in &self.delete_report {
                            ui.label(render_delete_report_line(language, line));
                        }
                    });
            });
        }
        if let Some(result) = self.result.clone() {
            self.render_scan_result(ui, result, language, host_busy || self.pending_confirmation);
        } else if self.active_operation != Some(ActiveOperation::Scan) {
            ui.label(text("space_usage_no_results"));
        }
        if self.pending_confirmation {
            self.render_confirmation(ui, language, host_busy);
        }
    }

    fn render_scan_result(
        &mut self,
        ui: &mut egui::Ui,
        result: SpaceScanResult,
        language: Language,
        host_busy: bool,
    ) {
        let text = |key| crate::language::text(language, key);
        ui.group(|ui| {
            ui.label(
                text("space_usage_scan_summary")
                    .replace(
                        "{notice}",
                        &localize_space_message(language, &result.message),
                    )
                    .replace("{scanned}", &result.scanned_entries.to_string())
                    .replace("{skipped}", &result.skipped_entries.to_string())
                    .replace(
                        "{limited}",
                        text(if result.limited {
                            "space_usage_limit_reached"
                        } else {
                            "space_usage_limit_not_reached"
                        }),
                    ),
            );
            if result.cancelled {
                ui.colored_label(app_material::warning(), text("space_usage_scan_partial"));
            }
            for issue in result.errors.iter().take(8) {
                ui.colored_label(
                    app_material::warning(),
                    text("space_usage_scan_issue")
                        .replace("{path}", &issue.path)
                        .replace("{detail}", &issue.message),
                );
            }
            if result.errors_truncated > 0 {
                ui.label(
                    text("space_usage_more_errors")
                        .replace("{count}", &result.errors_truncated.to_string()),
                );
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !host_busy && !self.is_busy(),
                        egui::Button::new(text("space_usage_select_all")),
                    )
                    .clicked()
                {
                    self.selected = result
                        .candidates
                        .iter()
                        .filter(|candidate| candidate.actionable)
                        .take(CCLEANER_SPACE_MAX_SELECTION)
                        .map(|candidate| candidate.id.clone())
                        .collect();
                }
                if ui
                    .add_enabled(
                        !host_busy && !self.is_busy(),
                        egui::Button::new(text("space_usage_clear_selection")),
                    )
                    .clicked()
                {
                    self.selected.clear();
                    self.confirmation.clear();
                }
                ui.label(
                    text("space_usage_selected_count")
                        .replace("{count}", &self.selected.len().to_string()),
                );
            });
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.strong(text("space_usage_column_select"));
                        ui.strong(text("space_usage_column_item"));
                        ui.strong(text("space_usage_column_size"));
                        ui.strong(text("space_usage_column_share"));
                        ui.strong(text("space_usage_column_action"));
                    });
                    for candidate in &result.candidates {
                        if let RowAction::Reveal(id) =
                            self.render_candidate_row(ui, language, candidate, host_busy)
                        {
                            self.start_reveal(result.scan_id.clone(), id, language);
                        }
                    }
                });
            ui.horizontal(|ui| {
                ui.label(text("space_usage_action_mode"));
                let previous = self.mode;
                ui.add_enabled_ui(!host_busy && !self.is_busy(), |ui| {
                    egui::ComboBox::from_id_salt("ccleaner_space_delete_mode")
                        .selected_text(delete_mode_label(language, self.mode))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.mode,
                                SpaceDeleteMode::Recycle,
                                text("space_usage_mode_recycle"),
                            );
                            ui.selectable_value(
                                &mut self.mode,
                                SpaceDeleteMode::Permanent,
                                text("space_usage_mode_permanent"),
                            );
                        });
                });
                if previous != self.mode {
                    self.confirmation.clear();
                    self.pending_confirmation = false;
                }
                if ui
                    .add_enabled(
                        !host_busy && !self.is_busy() && !self.selected.is_empty(),
                        egui::Button::new(text("space_usage_review_selected")),
                    )
                    .clicked()
                {
                    self.pending_confirmation = true;
                    self.confirmation.clear();
                    self.error = None;
                    self.notice = None;
                }
            });
        });
    }

    fn render_candidate_row(
        &mut self,
        ui: &mut egui::Ui,
        language: Language,
        candidate: &SpaceCandidate,
        host_busy: bool,
    ) -> RowAction {
        let text = |key| crate::language::text(language, key);
        let mut reveal = false;
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                let mut checked = self.selected.contains(&candidate.id);
                if ui
                    .add_enabled(
                        !host_busy && !self.is_busy() && candidate.actionable,
                        egui::Checkbox::new(&mut checked, ""),
                    )
                    .changed()
                {
                    if checked && self.selected.len() < CCLEANER_SPACE_MAX_SELECTION {
                        self.selected.insert(candidate.id.clone());
                    } else if checked {
                        self.notice = Some(format!(
                            "A single cleanup is limited to {} items.",
                            CCLEANER_SPACE_MAX_SELECTION
                        ));
                    } else {
                        self.selected.remove(&candidate.id);
                    }
                    self.confirmation.clear();
                }
                ui.colored_label(
                    app_material::primary(),
                    kind_label(language, candidate.kind),
                );
                ui.label(RichText::new(&candidate.name).strong());
                ui.label(format_size(candidate.size_bytes));
                ui.label(format!("{:.1}%", candidate.percent_of_root));
                if ui
                    .add_enabled(
                        !host_busy && !self.is_busy(),
                        egui::Button::new(text("space_usage_reveal")),
                    )
                    .clicked()
                {
                    reveal = true;
                }
            });
            ui.label(text("space_usage_path").replace("{path}", &candidate.path));
            if !candidate.actionable {
                ui.colored_label(
                    app_material::warning(),
                    localize_space_message(language, &candidate.action_block_reason),
                );
            } else if candidate.kind == SpaceItemKind::Directory {
                ui.colored_label(
                    app_material::warning(),
                    text("space_usage_directory_action_note"),
                );
            }
        });
        if reveal {
            RowAction::Reveal(candidate.id.clone())
        } else {
            RowAction::None
        }
    }

    fn render_confirmation(&mut self, ui: &mut egui::Ui, language: Language, host_busy: bool) {
        let text = |key| crate::language::text(language, key);
        let selected = self.selected_candidates();
        let total = selected
            .iter()
            .map(|candidate| candidate.size_bytes)
            .fold(0u64, u64::saturating_add);
        ui.group(|ui| {
            ui.heading(
                RichText::new(if self.mode == SpaceDeleteMode::Permanent {
                    text("space_usage_confirm_permanent_title")
                } else {
                    text("space_usage_confirm_recycle_title")
                })
                .strong(),
            );
            ui.label(
                text("space_usage_confirm_summary")
                    .replace("{count}", &selected.len().to_string())
                    .replace("{size}", &format_size(total)),
            );
            if self.mode == SpaceDeleteMode::Permanent {
                ui.colored_label(app_material::error(), text("space_usage_permanent_warning"));
            } else {
                ui.colored_label(
                    app_material::warning(),
                    text("space_usage_recycle_confirmation_warning"),
                );
            }
            egui::ScrollArea::vertical()
                .max_height(180.0)
                .show(ui, |ui| {
                    for candidate in &selected {
                        ui.label(
                            text("space_usage_candidate_summary")
                                .replace("{kind}", kind_label(language, candidate.kind))
                                .replace("{name}", &candidate.name)
                                .replace("{path}", &candidate.path),
                        );
                    }
                });
            ui.horizontal(|ui| {
                ui.label(
                    text("space_usage_confirmation_phrase")
                        .replace("{phrase}", self.mode.confirmation()),
                );
                ui.add_enabled(
                    !self.is_busy() && !host_busy,
                    TextEdit::singleline(&mut self.confirmation).desired_width(300.0),
                );
            });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.is_busy()
                            && !host_busy
                            && self.confirmation == self.mode.confirmation()
                            && !selected.is_empty(),
                        egui::Button::new(if self.mode == SpaceDeleteMode::Permanent {
                            text("space_usage_confirm_permanent")
                        } else {
                            text("space_usage_confirm_recycle")
                        }),
                    )
                    .clicked()
                {
                    self.execute_delete(host_busy, language);
                }
                if ui
                    .add_enabled(!self.is_busy(), egui::Button::new(text("space_usage_back")))
                    .clicked()
                {
                    self.pending_confirmation = false;
                    self.confirmation.clear();
                }
            });
        });
    }

    fn selected_candidates(&self) -> Vec<SpaceCandidate> {
        self.result
            .as_ref()
            .into_iter()
            .flat_map(|result| result.candidates.iter())
            .filter(|candidate| self.selected.contains(&candidate.id))
            .cloned()
            .collect()
    }

    fn invalidate_preview(&mut self) {
        self.result = None;
        self.selected.clear();
        self.pending_confirmation = false;
        self.confirmation.clear();
        self.delete_result = None;
        self.delete_report.clear();
        self.error = None;
        self.notice = Some(
            "Scan settings changed. Scan again before selecting cleanup candidates.".to_owned(),
        );
    }

    fn start_scan(&mut self, host_busy: bool, language: Language) {
        if self.is_busy() || host_busy {
            return;
        }
        let automatic_entry = self.entry_scan_pending;
        self.entry_scan_pending = false;
        let roots = if self.custom_root.trim().is_empty() {
            self.selected_roots.iter().cloned().collect::<Vec<_>>()
        } else {
            vec![self.custom_root.trim().to_owned()]
        };
        if roots.is_empty() {
            self.error = Some("Select a drive or enter a directory.".to_owned());
            return;
        }
        let provider = Arc::clone(&self.provider);
        let local_drive_roots = self.available_roots.clone();
        let options = SpaceScanOptions {
            min_size_bytes: u64::from(self.min_size_mib).saturating_mul(MIB),
            ..SpaceScanOptions::default()
        };
        let cancellation = self.begin_activity(ActiveOperation::Scan, language);
        let progress = Arc::clone(&self.scan_progress);
        if let Ok(mut slot) = progress.lock() {
            *slot = None;
        }
        let (sender, receiver) = mpsc::channel();
        let worker = thread::spawn(move || {
            let targets_are_still_local = !automatic_entry
                || roots.iter().all(|path| {
                    local_drive_roots
                        .iter()
                        .any(|root| existing_directory_is_under_local_drive(path, root))
                });
            let result = if targets_are_still_local {
                provider.scan(&roots, &options, &cancellation, &|update| {
                    if let Ok(mut slot) = progress.lock() {
                        *slot = Some(update);
                    }
                })
            } else {
                Err("The automatic scan target changed before the task started or is no longer a local directory.".to_owned())
            };
            let _ = sender.send(WorkerMessage::Scan(result));
        });
        self.activity_tasks.track_shutdown_worker(worker);
        self.receiver = Some(receiver);
        self.result = None;
        self.selected.clear();
        self.pending_confirmation = false;
        self.confirmation.clear();
        self.error = None;
        self.notice = None;
    }

    fn try_start_entry_scan(&mut self, host_busy: bool, language: Language) {
        if self.entry_scan_pending && !self.is_busy() && !host_busy && self.has_local_entry_target()
        {
            self.start_scan(host_busy, language);
        }
    }

    fn has_local_entry_target(&self) -> bool {
        if self.custom_root.trim().is_empty() {
            self.selected_roots.iter().any(|selected| {
                self.available_roots
                    .iter()
                    .any(|root| same_local_drive(selected, root))
            })
        } else {
            self.available_roots
                .iter()
                .any(|root| existing_directory_is_under_local_drive(&self.custom_root, root))
        }
    }

    fn execute_delete(&mut self, host_busy: bool, language: Language) {
        if host_busy || self.is_busy() || !self.pending_confirmation {
            return;
        }
        let Some(scan) = self.result.as_ref() else {
            self.error =
                Some("This disk-space scan has expired. Scan again before cleanup.".to_owned());
            return;
        };
        let ids = self.selected.iter().cloned().collect::<Vec<_>>();
        self.requested_delete_count = ids.len();
        let scan_id = scan.scan_id.clone();
        let confirmation = self.confirmation.clone();
        let mode = self.mode;
        let provider = Arc::clone(&self.provider);
        let cancellation = self.begin_activity(ActiveOperation::Delete, language);
        let progress = Arc::clone(&self.delete_progress);
        if let Ok(mut slot) = progress.lock() {
            *slot = None;
        }
        let (sender, receiver) = mpsc::channel();
        let worker = thread::spawn(move || {
            let result = provider.delete_selected(
                &scan_id,
                &ids,
                mode,
                &confirmation,
                &cancellation,
                &|update| {
                    if let Ok(mut slot) = progress.lock() {
                        *slot = Some(update);
                    }
                },
            );
            let _ = sender.send(WorkerMessage::Delete(result));
        });
        self.activity_tasks.track_shutdown_worker(worker);
        self.receiver = Some(receiver);
        self.pending_confirmation = false;
        self.error = None;
        self.notice = None;
    }

    fn start_reveal(&mut self, scan_id: String, id: String, language: Language) {
        if self.is_busy() {
            return;
        }
        let _cancellation = self.begin_activity(ActiveOperation::Reveal, language);
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        let worker = thread::spawn(move || {
            let _ = sender.send(WorkerMessage::Reveal(provider.reveal(&scan_id, &id)));
        });
        self.activity_tasks.track_shutdown_worker(worker);
        self.receiver = Some(receiver);
        self.active_operation = Some(ActiveOperation::Reveal);
        self.error = None;
    }

    fn poll_worker(&mut self, language: Language) {
        let text = |key| crate::language::text(language, key);
        let Some(receiver) = self.receiver.as_ref() else {
            return;
        };
        let message = match receiver.try_recv() {
            Ok(message) => message,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                let operation = self.active_operation;
                self.receiver = None;
                self.active_operation = None;
                self.activity_tasks.record_sampled_session_error(
                    "C Cleaner Plus disk-space worker",
                    "A disk-space task worker stopped before returning a result.",
                    3,
                );
                if operation == Some(ActiveOperation::Delete) {
                    self.requested_delete_count = 0;
                    self.clear_scan_after_uncertain_delete();
                }
                let (status, summary_key) = match operation {
                    Some(ActiveOperation::Scan) if self.cancellation.is_cancelled() => (
                        app_core::status::OperationStatus::Cancelled,
                        "space_usage_activity_cancelled",
                    ),
                    Some(ActiveOperation::Scan) => (
                        app_core::status::OperationStatus::Failure,
                        "space_usage_activity_failed",
                    ),
                    Some(ActiveOperation::Delete) => (
                        app_core::status::OperationStatus::Unknown,
                        "space_usage_activity_unknown",
                    ),
                    Some(ActiveOperation::Reveal) | None => (
                        app_core::status::OperationStatus::Failure,
                        "space_usage_activity_failed",
                    ),
                };
                self.finish_activity(status, text(summary_key).to_owned());
                self.error = Some(match operation {
                    Some(ActiveOperation::Delete) => "The cleanup worker stopped unexpectedly. Scan again before another cleanup.",
                    Some(ActiveOperation::Scan) => "The disk-space scan stopped unexpectedly.",
                    Some(ActiveOperation::Reveal) | None => "The disk-space operation stopped unexpectedly.",
                }.to_owned());
                return;
            }
        };
        self.receiver = None;
        self.active_operation = None;
        match message {
            WorkerMessage::Scan(Ok(result)) => {
                let candidates = result.candidates.len();
                let issues = result.errors.len().saturating_add(result.errors_truncated);
                let activity_status = if result.cancelled {
                    app_core::status::OperationStatus::Cancelled
                } else if result.roots.is_empty() && result.scanned_entries == 0 {
                    app_core::status::OperationStatus::Failure
                } else if result.skipped_entries > 0 || issues > 0 || result.limited {
                    app_core::status::OperationStatus::Partial
                } else {
                    app_core::status::OperationStatus::Success
                };
                let activity_summary = render_space_activity_template(
                    language,
                    "space_usage_activity_scan_summary",
                    &[
                        ("scanned", result.scanned_entries.to_string()),
                        ("candidates", candidates.to_string()),
                        ("skipped", result.skipped_entries.to_string()),
                        ("issues", issues.to_string()),
                    ],
                );
                self.notice = Some(result.message.clone());
                self.result = Some(result);
                self.selected.clear();
                self.finish_activity(activity_status, activity_summary);
            }
            WorkerMessage::Scan(Err(error)) => {
                self.finish_activity(
                    app_core::status::OperationStatus::Failure,
                    text("space_usage_activity_failed").to_owned(),
                );
                self.error = Some(error);
                self.notice = None;
            }
            WorkerMessage::Delete(Ok(result)) => {
                let recycled = result.recycled_ids.len();
                let deleted = result.permanently_deleted_ids.len();
                let failed = result.failed.len();
                let partial = result.partially_changed_ids.len();
                let accounted = result
                    .recycled_ids
                    .iter()
                    .chain(result.permanently_deleted_ids.iter())
                    .chain(result.failed.iter().map(|(id, _)| id))
                    .chain(result.partially_changed_ids.iter())
                    .map(String::as_str)
                    .collect::<BTreeSet<_>>();
                let remaining = self.requested_delete_count.saturating_sub(accounted.len());
                let has_success = recycled > 0 || deleted > 0 || partial > 0;
                let activity_status = if result.cancelled {
                    if has_success || failed > 0 {
                        app_core::status::OperationStatus::Partial
                    } else {
                        app_core::status::OperationStatus::Cancelled
                    }
                } else if failed > 0 && recycled == 0 && deleted == 0 && partial == 0 {
                    app_core::status::OperationStatus::Failure
                } else if failed > 0 || partial > 0 || remaining > 0 {
                    app_core::status::OperationStatus::Partial
                } else {
                    app_core::status::OperationStatus::Success
                };
                let activity_summary = render_space_activity_template(
                    language,
                    "space_usage_activity_delete_summary",
                    &[
                        ("recycled", recycled.to_string()),
                        ("deleted", deleted.to_string()),
                        ("failed", failed.to_string()),
                        ("partial", partial.to_string()),
                        ("remaining", remaining.to_string()),
                    ],
                );
                self.prepare_delete_report(&result);
                self.delete_result = Some(result);
                self.selected.clear();
                self.confirmation.clear();
                self.pending_confirmation = false;
                if has_success {
                    self.notice =
                        Some("Selected items were processed or partially changed.".to_owned());
                } else {
                    self.notice =
                        Some("No item was processed. Failures are listed individually.".to_owned());
                }
                self.requested_delete_count = 0;
                self.finish_activity(activity_status, activity_summary);
                if has_success {
                    self.start_scan(false, language);
                }
            }
            WorkerMessage::Delete(Err(error)) => {
                self.finish_activity(
                    app_core::status::OperationStatus::Unknown,
                    text("space_usage_activity_unknown").to_owned(),
                );
                self.requested_delete_count = 0;
                self.clear_scan_after_uncertain_delete();
                self.error = Some(error);
                self.notice = None;
            }
            WorkerMessage::Reveal(Ok(())) => {
                self.finish_activity(
                    app_core::status::OperationStatus::Success,
                    crate::language::text(language, "space_usage_activity_reveal_success")
                        .to_owned(),
                );
                self.notice = Some("Opened the selected location.".to_owned())
            }
            WorkerMessage::Reveal(Err(error)) => {
                if error.starts_with("打开资源管理器失败：") {
                    self.activity_tasks.record_sampled_session_error(
                        "C Cleaner Plus disk-space location reveal",
                        "Could not start the file manager for the selected disk-space item.",
                        3,
                    );
                }
                self.finish_activity(
                    app_core::status::OperationStatus::Failure,
                    crate::language::text(language, "space_usage_activity_failed").to_owned(),
                );
                self.error = Some(error);
            }
        }
    }

    fn begin_activity(
        &mut self,
        operation: ActiveOperation,
        language: Language,
    ) -> CancellationToken {
        let cancellation = CancellationToken::default();
        self.cancellation = cancellation.clone();
        self.active_operation = Some(operation);
        let (title_key, stage_key) = match operation {
            ActiveOperation::Scan => ("space_usage_loading_scan", "space_usage_loading_scan"),
            ActiveOperation::Delete => ("space_usage_loading_delete", "space_usage_loading_delete"),
            ActiveOperation::Reveal => ("space_usage_loading_reveal", "space_usage_loading_reveal"),
        };
        let text = |key| crate::language::text(language, key);
        let mut activity = if operation == ActiveOperation::Reveal {
            self.activity_tasks
                .begin(text(title_key), text("nav_cleanup"))
        } else {
            self.activity_tasks.begin_cancellable(
                text(title_key),
                text("nav_cleanup"),
                cancellation.clone(),
            )
        };
        let stage = text(stage_key);
        activity.progress(stage, None, None, stage);
        self.activity = Some(activity);
        cancellation
    }

    fn report_activity_progress(&mut self, language: Language) {
        let operation = self.active_operation;
        let Some(activity) = self.activity.as_mut() else {
            return;
        };
        let text = |key| crate::language::text(language, key);
        match operation {
            Some(ActiveOperation::Scan) => {
                let progress = self.scan_progress.lock().ok().and_then(|slot| slot.clone());
                if let Some(progress) = progress {
                    activity.progress(
                        text("space_usage_loading_scan"),
                        Some(progress.scanned_entries as u64),
                        None,
                        render_space_activity_template(
                            language,
                            "space_usage_activity_scan_progress",
                            &[
                                ("scanned", progress.scanned_entries.to_string()),
                                ("candidates", progress.candidates_found.to_string()),
                            ],
                        ),
                    );
                }
            }
            Some(ActiveOperation::Delete) => {
                let progress = self
                    .delete_progress
                    .lock()
                    .ok()
                    .and_then(|slot| slot.clone());
                if let Some(progress) = progress {
                    activity.progress(
                        text("space_usage_loading_delete"),
                        Some(progress.completed as u64),
                        Some(progress.total as u64),
                        text("space_usage_activity_delete_progress"),
                    );
                }
            }
            Some(ActiveOperation::Reveal) | None => {}
        }
    }

    fn finish_activity(&mut self, status: app_core::status::OperationStatus, summary: String) {
        if let Some(mut activity) = self.activity.take() {
            activity.finish(status, summary);
        }
    }

    fn clear_scan_after_uncertain_delete(&mut self) {
        self.result = None;
        self.selected.clear();
        self.pending_confirmation = false;
        self.confirmation.clear();
    }

    fn prepare_delete_report(&mut self, result: &SpaceDeleteResult) {
        let names = self
            .result
            .as_ref()
            .map(|scan| {
                scan.candidates
                    .iter()
                    .map(|candidate| (candidate.id.as_str(), candidate))
                    .collect::<std::collections::HashMap<_, _>>()
            })
            .unwrap_or_default();
        self.delete_report.clear();
        for id in &result.recycled_ids {
            let path = names
                .get(id.as_str())
                .map(|item| item.path.clone())
                .unwrap_or_else(|| id.clone());
            self.delete_report.push(DeleteReportLine::Recycled(path));
        }
        for id in &result.permanently_deleted_ids {
            let path = names
                .get(id.as_str())
                .map(|item| item.path.clone())
                .unwrap_or_else(|| id.clone());
            self.delete_report.push(DeleteReportLine::Deleted(path));
        }
        for (id, error) in &result.failed {
            let path = names
                .get(id.as_str())
                .map(|item| item.path.clone())
                .unwrap_or_else(|| id.clone());
            self.delete_report.push(DeleteReportLine::Failed(
                path,
                error.clone(),
                result.partially_changed_ids.contains(id),
            ));
        }
        if result.cancelled {
            self.delete_report.push(DeleteReportLine::Cancelled);
        }
    }
}

fn render_space_activity_template(
    language: Language,
    key: &str,
    values: &[(&str, String)],
) -> String {
    let mut rendered = crate::language::text(language, key).to_owned();
    for (placeholder, value) in values {
        rendered = rendered.replace(&format!("{{{placeholder}}}"), value);
    }
    rendered
}

fn same_local_drive(left: &str, right: &str) -> bool {
    fn drive_prefix(value: &str) -> Option<&str> {
        let value = value.trim();
        let bytes = value.as_bytes();
        if bytes.len() >= 2 && bytes[1] == b':' {
            value.get(..2)
        } else {
            None
        }
    }
    drive_prefix(left)
        .zip(drive_prefix(right))
        .is_some_and(|(left, right)| left.eq_ignore_ascii_case(right))
}

fn existing_directory_is_under_local_drive(path: &str, root: &str) -> bool {
    same_local_drive(path, root) && Path::new(path).is_dir()
}

fn kind_label(language: Language, kind: SpaceItemKind) -> &'static str {
    match kind {
        SpaceItemKind::File => crate::language::text(language, "space_usage_kind_file"),
        SpaceItemKind::Directory => crate::language::text(language, "space_usage_kind_directory"),
    }
}

fn delete_mode_label(language: Language, mode: SpaceDeleteMode) -> &'static str {
    match mode {
        SpaceDeleteMode::Recycle => crate::language::text(language, "space_usage_mode_recycle"),
        SpaceDeleteMode::Permanent => crate::language::text(language, "space_usage_mode_permanent"),
    }
}

fn render_delete_report_line(language: Language, line: &DeleteReportLine) -> String {
    let text = |key| crate::language::text(language, key);
    match line {
        DeleteReportLine::Recycled(path) => {
            text("space_usage_report_recycled").replace("{path}", path)
        }
        DeleteReportLine::Deleted(path) => {
            text("space_usage_report_deleted").replace("{path}", path)
        }
        DeleteReportLine::Failed(path, detail, partially_changed) => text(if *partially_changed {
            "space_usage_report_failed_partial"
        } else {
            "space_usage_report_failed"
        })
        .replace("{path}", path)
        .replace("{detail}", &localize_space_message(language, detail)),
        DeleteReportLine::Cancelled => text("space_usage_report_cancelled").to_owned(),
    }
}

fn localize_space_message(language: Language, message: &str) -> String {
    let text = |key| crate::language::text(language, key);
    for (original, key) in [
        (
            "Automatic scans only run on local directories without reparse points. Use Scan to validate a custom path.",
            "space_usage_auto_scan_restriction",
        ),
        (
            "Scan settings changed. Scan again before selecting cleanup candidates.",
            "space_usage_scan_settings_changed",
        ),
        (
            "Select a drive or enter a directory.",
            "space_usage_select_target",
        ),
        (
            "The automatic scan target changed before the task started or is no longer a local directory.",
            "space_usage_auto_target_changed",
        ),
        (
            "This disk-space scan has expired. Scan again before cleanup.",
            "space_usage_scan_expired",
        ),
        (
            "The cleanup worker stopped unexpectedly. Scan again before another cleanup.",
            "space_usage_worker_delete_stopped",
        ),
        (
            "The disk-space scan stopped unexpectedly.",
            "space_usage_worker_scan_stopped",
        ),
        (
            "The disk-space operation stopped unexpectedly.",
            "space_usage_worker_operation_stopped",
        ),
        (
            "Selected items were processed or partially changed.",
            "space_usage_cleanup_complete",
        ),
        (
            "No item was processed. Failures are listed individually.",
            "space_usage_cleanup_no_changes",
        ),
        (
            "Opened the selected location.",
            "space_usage_location_opened",
        ),
        ("请先选择磁盘或指定目录", "space_usage_select_target"),
        (
            "所选磁盘或目录不可访问",
            "space_usage_roots_unavailable",
        ),
        (
            "受保护的系统路径，禁止处置。",
            "space_usage_block_protected_path",
        ),
        (
            "文件包含硬链接，禁止处置。",
            "space_usage_block_hard_link",
        ),
        (
            "项目为只读属性；当前身份句柄操作不会自动改写属性，禁止处置。",
            "space_usage_block_read_only",
        ),
        (
            "路径解析结果与扫描路径不一致，禁止处置。",
            "space_usage_block_path_mismatch",
        ),
        (
            "目录树包含重解析点、硬链接、只读文件、不支持或无法读取的项目，或超过扫描深度/节点上限，禁止处置。",
            "space_usage_block_unsafe_tree",
        ),
        (
            "分析目录在扫描期间发生变化，请重新扫描。",
            "space_usage_scan_root_changed",
        ),
        (
            "空间占用扫描已过期，请重新扫描。",
            "space_usage_scan_expired",
        ),
        (
            "候选不属于当前扫描会话。",
            "space_usage_candidate_not_in_scan",
        ),
        (
            "扫描根目录不属于当前会话。",
            "space_usage_root_not_in_session",
        ),
        (
            "空间占用候选不属于当前扫描。",
            "space_usage_candidate_not_in_scan",
        ),
        (
            "候选路径或身份已变化，请重新扫描。",
            "space_usage_candidate_changed",
        ),
        ("空间占用状态锁已损坏。", "space_usage_lock_error"),
        ("空间占用任务正在运行，请稍后重试。", "space_usage_task_running"),
        ("路径指向重解析点。", "space_usage_reparse_path"),
        (
            "文件系统未提供可复核的文件 ID。",
            "space_usage_file_id_unavailable",
        ),
        (
            "分析根路径不是普通目录。",
            "space_usage_root_not_plain_directory",
        ),
        (
            "分析目录解析路径与输入路径不一致。",
            "space_usage_root_path_mismatch",
        ),
        (
            "处置前复核失败：扫描会话、路径、文件身份、属性或保护规则已变化。",
            "space_usage_preflight_changed",
        ),
        (
            "项目为只读属性；当前身份句柄操作不会自动改写属性，禁止处置。",
            "space_usage_block_read_only_rejected",
        ),
        ("文件包含硬链接，拒绝处置。", "space_usage_hard_link_rejected"),
        (
            "项目为只读属性；当前身份句柄操作不会改写属性，拒绝处置。",
            "space_usage_read_only_rejected",
        ),
        (
            "目录树扫描不完整或包含不安全项目，拒绝递归处置。",
            "space_usage_unsafe_tree_rejected",
        ),
        (
            "空间占用扫描已过期，请重新扫描。",
            "space_usage_scan_expired",
        ),
        (
            "空间占用候选不属于当前扫描。",
            "space_usage_candidate_not_in_scan",
        ),
        (
            "移入回收站前文件句柄身份已变化。",
            "space_usage_recycle_identity_changed",
        ),
        (
            "移入回收站前路径或身份复核失败，已停止该项处置。",
            "space_usage_recycle_revalidation_failed",
        ),
        (
            "永久删除前文件身份、属性或保护规则已变化。",
            "space_usage_delete_identity_changed",
        ),
        (
            "操作已在目录删除前取消。",
            "space_usage_cancelled_before_delete",
        ),
        (
            "已按身份标记删除，但源路径仍存在；可能有其他读取句柄延迟删除。请重新扫描。",
            "space_usage_deleted_path_present",
        ),
        (
            "目录树复核收到非目录候选。",
            "space_usage_tree_not_directory",
        ),
        (
            "目录树扫描不完整，拒绝处置。",
            "space_usage_tree_incomplete",
        ),
        (
            "分析根目录身份已变化，拒绝处置。",
            "space_usage_root_identity_changed",
        ),
        (
            "目录树复核已取消，未处置任何项目。",
            "space_usage_tree_validation_cancelled",
        ),
        (
            "目录候选身份、路径或保护规则已变化，拒绝处置。",
            "space_usage_candidate_scope_changed",
        ),
        (
            "目录树扫描记录包含重复路径，拒绝处置。",
            "space_usage_tree_duplicate_paths",
        ),
        (
            "目录树超过安全递归深度，拒绝处置。",
            "space_usage_tree_depth_exceeded",
        ),
        (
            "目录树复核已取消，未开始删除。",
            "space_usage_delete_cancelled",
        ),
        (
            "目录树超过安全项目数上限，拒绝处置。",
            "space_usage_tree_node_limit",
        ),
        (
            "目录树跨越卷边界，禁止处置。",
            "space_usage_block_volume_boundary",
        ),
        (
            "目录树包含硬链接，禁止递归处置。",
            "space_usage_block_tree_hard_link",
        ),
        (
            "目录树包含只读项目；当前身份句柄操作不会自动改写属性。",
            "space_usage_block_tree_read_only",
        ),
        (
            "目录树项目不在候选目录之内。",
            "space_usage_block_tree_path_escape",
        ),
        (
            "目录递归超过安全深度限制。",
            "space_usage_tree_depth_exceeded",
        ),
        (
            "目录包含重解析点，保留为只读候选。",
            "space_usage_scan_reparse_in_tree",
        ),
        (
            "目录包含不支持的文件类型。",
            "space_usage_scan_unsupported_type",
        ),
        (
            "回收站操作结束，但源项目仍存在；可能已部分处理，请重新扫描。",
            "space_usage_recycle_still_exists",
        ),
    ] {
        if message == original {
            return text(key).to_owned();
        }
    }
    if let Some(count) = message
        .strip_prefix("A single cleanup is limited to ")
        .and_then(|message| message.strip_suffix(" items."))
    {
        return text("space_usage_max_selection").replace("{max}", count);
    }
    if let Some(count) = message
        .strip_prefix("已取消，已列出 ")
        .and_then(|message| message.strip_suffix(" 个占用项"))
    {
        return text("space_usage_scan_cancelled").replace("{count}", count);
    }
    if let Some((count, size)) = message
        .strip_prefix("已列出 ")
        .and_then(|message| message.split_once(" 个占用项，当前列表合计约 "))
    {
        return text("space_usage_scan_complete")
            .replace("{count}", count)
            .replace("{size}", size);
    }
    if let Some(rest) = message.strip_prefix("读取分析目录失败：") {
        return text("space_usage_dynamic_read_analysis_root").replace("{error}", rest);
    }
    if let Some(rest) = message.strip_prefix("读取一级目录项失败：") {
        return text("space_usage_dynamic_read_first_level").replace("{error}", rest);
    }
    if let Some(rest) = message.strip_prefix("读取候选属性失败：") {
        return text("space_usage_dynamic_read_candidate_metadata").replace("{error}", rest);
    }
    if let Some(rest) = message.strip_prefix("读取子项属性失败：") {
        return text("space_usage_dynamic_read_child_metadata").replace("{error}", rest);
    }
    if let Some(rest) = message.strip_prefix("读取目录失败：") {
        return text("space_usage_dynamic_read_directory").replace("{error}", rest);
    }
    if let Some(rest) = message.strip_prefix("读取目录项失败：") {
        return text("space_usage_dynamic_read_directory_entry").replace("{error}", rest);
    }
    if let Some(rest) = message.strip_prefix("打开文件身份句柄失败：") {
        return text("space_usage_dynamic_open_identity").replace("{error}", rest);
    }
    if let Some(rest) = message.strip_prefix("读取文件身份失败：") {
        return text("space_usage_dynamic_read_identity").replace("{error}", rest);
    }
    if let Some(rest) = message.strip_prefix("关闭文件身份句柄失败：") {
        return text("space_usage_dynamic_close_handle_failed").replace("{error}", rest);
    }
    if let Some(rest) = message.strip_prefix("读取分析目录属性失败：") {
        return text("space_usage_dynamic_read_root_metadata").replace("{error}", rest);
    }
    if let Some(rest) = message.strip_prefix("复核目录内容失败：") {
        if let Some((path, error)) = rest.rsplit_once('：') {
            return text("space_usage_dynamic_review_directory")
                .replace("{path}", path)
                .replace("{error}", &localize_space_message(language, error));
        }
    }
    if let Some(rest) = message.strip_prefix("复核目录项失败：") {
        if let Some((path, error)) = rest.rsplit_once('：') {
            return text("space_usage_dynamic_review_entry")
                .replace("{path}", path)
                .replace("{error}", &localize_space_message(language, error));
        }
    }
    if let Some(rest) = message.strip_prefix("复核路径祖先失败：") {
        return text("space_usage_dynamic_review_ancestor")
            .replace("{error}", &localize_space_message(language, rest));
    }
    if let Some(rest) = message.strip_prefix("打开资源管理器失败：") {
        return text("space_usage_dynamic_open_explorer").replace("{error}", rest);
    }
    if let Some(rest) = message.strip_prefix("复核回收站操作结果失败；可能已部分处理：")
    {
        return text("space_usage_recycle_verify_failed").replace("{error}", rest);
    }
    if let Some(rest) = message.strip_prefix("路径祖先包含重解析点：") {
        return text("space_usage_reparse_ancestor").replace("{path}", rest);
    }
    if let Some(rest) = message.strip_prefix("目录树超过 ") {
        if let Some(count) = rest.strip_suffix(" 个节点的安全处置上限，保留只读结果。")
        {
            return text("space_usage_tree_candidate_node_limit").replace("{count}", count);
        }
    }
    if let Some(rest) = message.strip_prefix("目录树项目数量已变化（扫描 ") {
        if let Some((before, after)) = rest.split_once(" 项，当前 ").and_then(|(before, rest)| {
            rest.split_once(" 项），请重新扫描。")
                .map(|(after, _)| (before, after))
        }) {
            return text("space_usage_tree_item_count_changed")
                .replace("{before}", before)
                .replace("{after}", after);
        }
    }
    if let Some(rest) = message.strip_prefix("按身份打开待处置项目失败：") {
        if let Some((path, error)) = rest.rsplit_once('：') {
            return text("space_usage_dynamic_open_scoped_identity")
                .replace("{path}", path)
                .replace("{error}", &localize_space_message(language, error));
        }
    }
    if let Some(rest) = message.strip_prefix("按文件身份标记永久删除失败：") {
        return text("space_usage_dynamic_delete_file_failed")
            .replace("{error}", &localize_space_message(language, rest));
    }
    if let Some(rest) = message.strip_prefix("文件已按身份标记删除，但关闭句柄失败：")
    {
        return text("space_usage_dynamic_close_file_handle_failed")
            .replace("{error}", &localize_space_message(language, rest));
    }
    if let Some(rest) = message.strip_prefix("按身份删除目录树节点失败：") {
        if let Some((path, error)) = rest.rsplit_once('：') {
            return text("space_usage_dynamic_delete_tree_node_failed")
                .replace("{path}", path)
                .replace("{error}", &localize_space_message(language, error));
        }
    }
    if let Some(rest) = message.strip_prefix("节点已按身份标记删除，但关闭句柄失败：")
    {
        if let Some((path, error)) = rest.rsplit_once('：') {
            return text("space_usage_dynamic_close_tree_handle_failed")
                .replace("{path}", path)
                .replace("{error}", &localize_space_message(language, error));
        }
    }
    if let Some(rest) = message.strip_prefix("已按身份标记删除，但复核源路径失败：")
    {
        return text("space_usage_dynamic_verify_source_failed")
            .replace("{error}", &localize_space_message(language, rest));
    }
    if let Some(rest) = message
        .strip_prefix("移入 Windows 回收站未确认完整成功，可能已部分处理（ShellFileOperation=")
    {
        if let Some((status, rest)) = rest.split_once("，中止=") {
            if let Some((aborted, _)) = rest.split_once("），请重新扫描。") {
                return text("space_usage_dynamic_recycle_operation_failed")
                    .replace("{status}", status)
                    .replace("{aborted}", aborted);
            }
        }
    }
    if let Some(path) = message.strip_prefix("项目类型在复核期间发生变化：") {
        return text("space_usage_dynamic_item_type_changed").replace("{path}", path);
    }
    if let Some(path) = message
        .strip_prefix("目录已部分删除后取消；停止于 ")
        .and_then(|message| message.strip_suffix("，请重新扫描。"))
    {
        return text("space_usage_partial_delete_cancelled").replace("{path}", path);
    }
    if let Some(path) = message
        .strip_prefix("目录树出现扫描后新增或变更的项目：")
        .and_then(|message| message.strip_suffix("，请重新扫描。"))
    {
        return text("space_usage_tree_item_added").replace("{path}", path);
    }
    if let Some(path) = message
        .strip_prefix("目录树项目身份、属性或保护规则已变化：")
        .and_then(|message| message.strip_suffix("，拒绝处置。"))
    {
        return text("space_usage_tree_identity_changed").replace("{path}", path);
    }
    message.to_owned()
}

fn format_size(bytes: u64) -> String {
    let mut size = bytes as f64;
    for unit in ["B", "KB", "MB", "GB", "TB"] {
        if size < 1024.0 || unit == "TB" {
            return format!("{size:.2} {unit}");
        }
        size /= 1024.0;
    }
    format!("{bytes} B")
}
