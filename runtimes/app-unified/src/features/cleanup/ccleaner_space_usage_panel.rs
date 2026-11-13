use crate::material_card;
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

/// Material panel for C Cleaner Plus top-level disk-usage analysis.
/// The result list is a read-only preview; actions require selection, a second review,
/// a mode-specific phrase, and backend identity/path/safety checks.
pub(super) struct CCleanerSpaceUsagePanel {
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
    delete_report: Vec<String>,
    error: Option<String>,
    notice: Option<String>,
}

impl CCleanerSpaceUsagePanel {
    pub(super) fn new(provider: Arc<dyn CCleanerSpaceUsageProvider>) -> Self {
        let available_roots = provider.available_roots();
        let selected_roots = available_roots
            .iter()
            .find(|root| root.starts_with("C:"))
            .or_else(|| available_roots.first())
            .cloned()
            .into_iter()
            .collect();
        Self {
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
            delete_report: Vec::new(),
            error: None,
            notice: None,
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.active_operation.is_some()
    }

    pub(super) fn refresh_on_entry(&mut self, host_busy: bool) {
        self.entry_scan_pending = true;
        if !self.has_local_entry_target() {
            self.error = Some("Automatic scans only run on local directories without reparse points. Use Scan to validate a custom path.".to_owned());
            return;
        }
        self.try_start_entry_scan(host_busy);
    }

    pub(super) fn clear_entry_scan_pending(&mut self) {
        self.entry_scan_pending = false;
    }

    pub(super) fn poll(&mut self, context: &egui::Context) {
        self.poll_worker();
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(120));
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, theme: ThemeMode, host_busy: bool) {
        self.poll(ui.ctx());
        material_card(ui, theme, |ui| self.show_contents(ui, host_busy));
    }

    fn show_contents(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.label("Scan top-level files and directories on selected local drives or in a chosen directory; directory sizes are calculated recursively. The default minimum is 100 MiB, with at most 200 results.");
        ui.label("Scanning is read-only and candidates start unselected. Cleanup is limited to complete scans of supported files or directories whose identity can be revalidated. Hard links, read-only files, reparse points and protected paths fail closed.");
        ui.colored_label(
            app_material::warning(),
            "Recycle Bin operations use the Windows Shell path API and revalidate identities before acting; a narrow path-replacement race remains. Permanent deletion uses revalidated file or directory handles. A node failure stops the operation, reports partial changes, and requires a rescan.",
        );
        ui.add_space(8.0);

        let editing_enabled = !host_busy && !self.is_busy() && !self.pending_confirmation;
        let mut scan_options_changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("Drives");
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
            ui.label("Custom directory");
            scan_options_changed |= ui
                .add_enabled(
                    editing_enabled,
                    TextEdit::singleline(&mut self.custom_root)
                        .desired_width(280.0)
                        .hint_text(
                            "Choose or enter a directory; this takes priority over drive selection",
                        ),
                )
                .changed();
            if ui
                .add_enabled(editing_enabled, egui::Button::new("Choose…"))
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                    self.custom_root = path.to_string_lossy().into_owned();
                    scan_options_changed = true;
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Minimum size (MiB)");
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
        self.try_start_entry_scan(host_busy);
        match self.active_operation {
            Some(ActiveOperation::Scan) => {
                crate::loading(ui, "Scanning disk space candidates...");
                if let Some(progress) = self.scan_progress.lock().ok().and_then(|slot| slot.clone())
                {
                    ui.small(format!(
                        "{} · {} entries scanned · {} candidates",
                        progress.current_root, progress.scanned_entries, progress.candidates_found
                    ));
                }
            }
            Some(ActiveOperation::Delete) => {
                crate::loading(ui, "Processing selected candidates...");
                if let Some(progress) = self
                    .delete_progress
                    .lock()
                    .ok()
                    .and_then(|slot| slot.clone())
                {
                    ui.small(format!(
                        "{}/{} · {}",
                        progress.completed, progress.total, progress.current_path
                    ));
                }
            }
            Some(ActiveOperation::Reveal) => crate::loading(ui, "Opening the selected location..."),
            None => {}
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !host_busy && !self.is_busy(),
                    egui::Button::new("Scan again"),
                )
                .clicked()
            {
                self.start_scan(host_busy);
            }
            if ui
                .add_enabled(
                    self.active_operation == Some(ActiveOperation::Scan)
                        || self.active_operation == Some(ActiveOperation::Delete),
                    egui::Button::new("Stop"),
                )
                .clicked()
            {
                self.cancellation.cancel();
                self.notice = None;
            }
        });
        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(notice) = &self.notice {
            ui.colored_label(app_material::primary(), notice);
        }
        if !self.delete_report.is_empty() {
            ui.group(|ui| {
                ui.label(RichText::new("Previous cleanup result").strong());
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for line in &self.delete_report {
                            ui.label(line);
                        }
                    });
            });
        }
        if let Some(result) = self.result.clone() {
            self.render_scan_result(ui, result, host_busy || self.pending_confirmation);
        } else if self.active_operation != Some(ActiveOperation::Scan) {
            ui.label("Opening this tab scans local drives automatically. Cleanup requires item-by-item selection and a second confirmation.");
        }
        if self.pending_confirmation {
            self.render_confirmation(ui, host_busy);
        }
    }

    fn render_scan_result(&mut self, ui: &mut egui::Ui, result: SpaceScanResult, host_busy: bool) {
        ui.group(|ui| {
            ui.label(format!(
                "{} · {} entries scanned · {} skipped{}",
                result.message,
                result.scanned_entries,
                result.skipped_entries,
                if result.limited {
                    " · scan limit reached"
                } else {
                    ""
                }
            ));
            if result.cancelled {
                ui.colored_label(
                    app_material::warning(),
                    "Scan stopped; these results may be incomplete.",
                );
            }
            for issue in result.errors.iter().take(8) {
                ui.colored_label(
                    app_material::warning(),
                    format!("Partial scan failure: {} · {}", issue.path, issue.message),
                );
            }
            if result.errors_truncated > 0 {
                ui.label(format!(
                    "{} additional scan errors are hidden.",
                    result.errors_truncated
                ));
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !host_busy && !self.is_busy(),
                        egui::Button::new("Select all actionable"),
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
                        egui::Button::new("Clear selection"),
                    )
                    .clicked()
                {
                    self.selected.clear();
                    self.confirmation.clear();
                }
                ui.label(format!("{} selected", self.selected.len()));
            });
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.strong("Select");
                        ui.strong("Type / name");
                        ui.strong("Size");
                        ui.strong("Root share");
                        ui.strong("Action");
                    });
                    for candidate in &result.candidates {
                        if let RowAction::Reveal(id) =
                            self.render_candidate_row(ui, candidate, host_busy)
                        {
                            self.start_reveal(result.scan_id.clone(), id);
                        }
                    }
                });
            ui.horizontal(|ui| {
                ui.label("Action mode");
                let previous = self.mode;
                ui.add_enabled_ui(!host_busy && !self.is_busy(), |ui| {
                    egui::ComboBox::from_id_salt("ccleaner_space_delete_mode")
                        .selected_text(delete_mode_label(self.mode))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.mode,
                                SpaceDeleteMode::Recycle,
                                "Move to Recycle Bin",
                            );
                            ui.selectable_value(
                                &mut self.mode,
                                SpaceDeleteMode::Permanent,
                                "Delete permanently",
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
                        egui::Button::new("Review selected items"),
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
        candidate: &SpaceCandidate,
        host_busy: bool,
    ) -> RowAction {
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
                ui.colored_label(app_material::primary(), kind_label(candidate.kind));
                ui.label(RichText::new(&candidate.name).strong());
                ui.label(format_size(candidate.size_bytes));
                ui.label(format!("{:.1}%", candidate.percent_of_root));
                if ui
                    .add_enabled(!host_busy && !self.is_busy(), egui::Button::new("Reveal"))
                    .clicked()
                {
                    reveal = true;
                }
            });
            ui.label(format!("Path: {}", candidate.path));
            if !candidate.actionable {
                ui.colored_label(
                    app_material::warning(),
                    &candidate.action_block_reason,
                );
            } else if candidate.kind == SpaceItemKind::Directory {
                ui.colored_label(
                    app_material::warning(),
                    "The directory tree is complete and identity-checkable. Permanent deletion operates on verified handles; Recycle Bin moves retain a narrow Shell path race.",
                );
            }
        });
        if reveal {
            RowAction::Reveal(candidate.id.clone())
        } else {
            RowAction::None
        }
    }

    fn render_confirmation(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        let selected = self.selected_candidates();
        let total = selected
            .iter()
            .map(|candidate| candidate.size_bytes)
            .fold(0u64, u64::saturating_add);
        ui.group(|ui| {
            ui.heading(RichText::new(if self.mode == SpaceDeleteMode::Permanent { "Confirm permanent deletion" } else { "Confirm Recycle Bin move" }).strong());
            ui.label(format!("{} files or directories, about {}. Review every full path.", selected.len(), format_size(total)));
            if self.mode == SpaceDeleteMode::Permanent {
                ui.colored_label(app_material::error(), "Permanent deletion cannot be recovered from the Recycle Bin. Each file or directory node is processed through a verified handle, never by recursive path deletion. A failure or stop can leave partial changes; results are listed and the scan is refreshed.");
            } else {
                ui.colored_label(app_material::warning(), "The Recycle Bin uses the Windows Shell path API. Identity is rechecked before submission, but a narrow path-replacement race remains.");
            }
            egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                for candidate in &selected {
                    ui.label(format!("{} · {} · {}", kind_label(candidate.kind), candidate.name, candidate.path));
                }
            });
            ui.horizontal(|ui| {
                ui.label(format!("Type this confirmation phrase: {}", self.mode.confirmation()));
                ui.add_enabled(!self.is_busy() && !host_busy, TextEdit::singleline(&mut self.confirmation).desired_width(300.0));
            });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.is_busy() && !host_busy && self.confirmation == self.mode.confirmation() && !selected.is_empty(),
                        egui::Button::new(if self.mode == SpaceDeleteMode::Permanent { "Delete permanently" } else { "Move to Recycle Bin" }),
                    )
                    .clicked()
                {
                    self.execute_delete(host_busy);
                }
                if ui.add_enabled(!self.is_busy(), egui::Button::new("Back")).clicked() {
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

    fn start_scan(&mut self, host_busy: bool) {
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
        let cancellation = CancellationToken::default();
        self.cancellation = cancellation.clone();
        let progress = Arc::clone(&self.scan_progress);
        if let Ok(mut slot) = progress.lock() {
            *slot = None;
        }
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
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
        self.receiver = Some(receiver);
        self.active_operation = Some(ActiveOperation::Scan);
        self.result = None;
        self.selected.clear();
        self.pending_confirmation = false;
        self.confirmation.clear();
        self.error = None;
        self.notice = None;
    }

    fn try_start_entry_scan(&mut self, host_busy: bool) {
        if self.entry_scan_pending && !self.is_busy() && !host_busy && self.has_local_entry_target()
        {
            self.start_scan(host_busy);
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

    fn execute_delete(&mut self, host_busy: bool) {
        if host_busy || self.is_busy() || !self.pending_confirmation {
            return;
        }
        let Some(scan) = self.result.as_ref() else {
            self.error =
                Some("This disk-space scan has expired. Scan again before cleanup.".to_owned());
            return;
        };
        let ids = self.selected.iter().cloned().collect::<Vec<_>>();
        let scan_id = scan.scan_id.clone();
        let confirmation = self.confirmation.clone();
        let mode = self.mode;
        let provider = Arc::clone(&self.provider);
        let cancellation = CancellationToken::default();
        self.cancellation = cancellation.clone();
        let progress = Arc::clone(&self.delete_progress);
        if let Ok(mut slot) = progress.lock() {
            *slot = None;
        }
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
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
        self.receiver = Some(receiver);
        self.active_operation = Some(ActiveOperation::Delete);
        self.pending_confirmation = false;
        self.error = None;
        self.notice = None;
    }

    fn start_reveal(&mut self, scan_id: String, id: String) {
        if self.is_busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(WorkerMessage::Reveal(provider.reveal(&scan_id, &id)));
        });
        self.receiver = Some(receiver);
        self.active_operation = Some(ActiveOperation::Reveal);
        self.error = None;
    }

    fn poll_worker(&mut self) {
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
                if operation == Some(ActiveOperation::Delete) {
                    self.clear_scan_after_uncertain_delete();
                }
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
                self.notice = Some(result.message.clone());
                self.result = Some(result);
                self.selected.clear();
            }
            WorkerMessage::Scan(Err(error)) => {
                self.error = Some(error);
                self.notice = None;
            }
            WorkerMessage::Delete(Ok(result)) => {
                self.prepare_delete_report(&result);
                let has_success = !result.recycled_ids.is_empty()
                    || !result.permanently_deleted_ids.is_empty()
                    || !result.partially_changed_ids.is_empty();
                self.delete_result = Some(result);
                self.selected.clear();
                self.confirmation.clear();
                self.pending_confirmation = false;
                if has_success {
                    self.notice =
                        Some("Selected items were processed or partially changed.".to_owned());
                    self.start_scan(false);
                } else {
                    self.notice =
                        Some("No item was processed. Failures are listed individually.".to_owned());
                }
            }
            WorkerMessage::Delete(Err(error)) => {
                self.clear_scan_after_uncertain_delete();
                self.error = Some(error);
                self.notice = None;
            }
            WorkerMessage::Reveal(Ok(())) => {
                self.notice = Some("Opened the selected location.".to_owned())
            }
            WorkerMessage::Reveal(Err(error)) => self.error = Some(error),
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
            self.delete_report.push(format!(
                "Moved to Recycle Bin: {}",
                names
                    .get(id.as_str())
                    .map(|item| item.path.as_str())
                    .unwrap_or(id)
            ));
        }
        for id in &result.permanently_deleted_ids {
            self.delete_report.push(format!(
                "Deleted permanently: {}",
                names
                    .get(id.as_str())
                    .map(|item| item.path.as_str())
                    .unwrap_or(id)
            ));
        }
        for (id, error) in &result.failed {
            let status = if result.partially_changed_ids.contains(id) {
                "Failed after partial changes"
            } else {
                "Failed"
            };
            self.delete_report.push(format!(
                "{}: {} · {}",
                status,
                names
                    .get(id.as_str())
                    .map(|item| item.path.as_str())
                    .unwrap_or(id),
                error
            ));
        }
        if result.cancelled {
            self.delete_report.push(
                "Operation stopped. Successful items and partial changes are not rolled back."
                    .to_owned(),
            );
        }
    }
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

fn kind_label(kind: SpaceItemKind) -> &'static str {
    match kind {
        SpaceItemKind::File => "File",
        SpaceItemKind::Directory => "Directory",
    }
}

fn delete_mode_label(mode: SpaceDeleteMode) -> &'static str {
    match mode {
        SpaceDeleteMode::Recycle => "Recycle Bin",
        SpaceDeleteMode::Permanent => "Delete permanently",
    }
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
