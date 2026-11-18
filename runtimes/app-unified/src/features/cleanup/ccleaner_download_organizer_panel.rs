use crate::activity_task_handle::ActivityTaskHandle;
use crate::activity_task_reporter::ActivityTaskReporter;
use crate::{language::Language, material_card};
use app_core::cancellation::CancellationToken;
use app_core::ccleaner_download_organizer::{
    sort_download_candidates, CCleanerDownloadOrganizerProvider, DownloadCandidate,
    DownloadCategory, DownloadDeleteMode, DownloadDeleteProgress, DownloadDeleteResult,
    DownloadScanOptions, DownloadScanProgress, DownloadScanResult, DownloadSortOrder,
    CCLEANER_DOWNLOAD_MAX_SELECTION,
};
use app_core::status::OperationStatus;
use app_material::{self, ThemeMode};
use eframe::egui::{self, Color32, RichText, TextEdit};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

const PAGE_SIZE: usize = 50;
const MIB: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ActiveOperation {
    Scan,
    Delete,
    Reveal,
}

enum WorkerMessage {
    Scan(Result<DownloadScanResult, String>),
    Delete(Result<DownloadDeleteResult, String>),
    Reveal(Result<(), String>),
}

enum RowAction {
    None,
    Reveal(String),
}

enum DeleteReportLine {
    Recycled(String),
    Deleted(String),
    Failed(String, String),
    Cancelled,
}

/// Material panel for the frozen C Cleaner Plus download scan and clean flow.
/// The result list is a read-only preview; cleanup requires a second review area,
/// a mode-specific phrase, and a backend scan-session/file-identity recheck.
pub(super) struct CCleanerDownloadOrganizerPanel {
    activity_tasks: ActivityTaskHandle,
    activity: Option<ActivityTaskReporter>,
    provider: Arc<dyn CCleanerDownloadOrganizerProvider>,
    root: String,
    min_size_mib: u32,
    min_age_days: u32,
    include_directories: bool,
    query: String,
    category_filter: Option<DownloadCategory>,
    sort_order: DownloadSortOrder,
    shown: usize,
    result: Option<DownloadScanResult>,
    selected: BTreeSet<String>,
    mode: DownloadDeleteMode,
    pending_confirmation: bool,
    confirmation: String,
    scan_progress: Arc<Mutex<Option<DownloadScanProgress>>>,
    delete_progress: Arc<Mutex<Option<DownloadDeleteProgress>>>,
    cancellation: CancellationToken,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    active_operation: Option<ActiveOperation>,
    entry_scan_pending: bool,
    entry_local_drive_roots: Vec<String>,
    pending_delete_count: usize,
    delete_report: Vec<DeleteReportLine>,
    error: Option<String>,
    notice: Option<String>,
    history_events: Vec<(String, String, String)>,
}

impl CCleanerDownloadOrganizerPanel {
    pub(super) fn new(
        activity_tasks: ActivityTaskHandle,
        provider: Arc<dyn CCleanerDownloadOrganizerProvider>,
    ) -> Self {
        let root = provider
            .default_roots()
            .into_iter()
            .next()
            .unwrap_or_default();
        Self {
            activity_tasks,
            activity: None,
            provider,
            root,
            min_size_mib: 20,
            min_age_days: 0,
            include_directories: true,
            query: String::new(),
            category_filter: None,
            sort_order: DownloadSortOrder::Recommended,
            shown: PAGE_SIZE,
            result: None,
            selected: BTreeSet::new(),
            mode: DownloadDeleteMode::Recycle,
            pending_confirmation: false,
            confirmation: String::new(),
            scan_progress: Arc::new(Mutex::new(None)),
            delete_progress: Arc::new(Mutex::new(None)),
            cancellation: CancellationToken::default(),
            receiver: None,
            active_operation: None,
            entry_scan_pending: false,
            entry_local_drive_roots: Vec::new(),
            pending_delete_count: 0,
            delete_report: Vec::new(),
            error: None,
            notice: None,
            history_events: Vec::new(),
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.active_operation.is_some()
    }

    pub(super) fn take_history_events(&mut self) -> Vec<(String, String, String)> {
        std::mem::take(&mut self.history_events)
    }

    pub(super) fn poll(&mut self, context: &egui::Context, language: Language) {
        self.poll_worker(language);
        self.report_activity_progress(language);
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(120));
        }
    }

    pub(super) fn refresh_on_entry(
        &mut self,
        local_drive_roots: &[String],
        host_busy: bool,
        language: Language,
    ) {
        self.entry_local_drive_roots = local_drive_roots.to_vec();
        self.entry_scan_pending = true;
        if !self.has_local_entry_target() {
            self.error = Some(
                "Automatic scanning is limited to existing local download folders. Missing directories and network paths require a manual scan."
                    .to_owned(),
            );
            return;
        }
        self.try_start_entry_scan(host_busy, language);
    }

    pub(super) fn clear_entry_scan_pending(&mut self) {
        self.entry_scan_pending = false;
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
        ui.label(text("download_organizer_intro"));
        ui.label(text("download_organizer_scan_note"));
        ui.add_space(8.0);

        let editing_enabled = !host_busy && !self.is_busy() && !self.pending_confirmation;
        let mut scan_options_changed = false;
        let mut scan_requested = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(text("download_organizer_root"));
            let root = ui.add_enabled(
                editing_enabled,
                TextEdit::singleline(&mut self.root)
                    .desired_width(300.0)
                    .hint_text(text("download_organizer_root_hint")),
            );
            scan_options_changed |= root.changed();
            scan_requested |=
                root.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if ui
                .add_enabled(
                    editing_enabled,
                    egui::Button::new(text("download_organizer_choose")),
                )
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                    self.root = path.to_string_lossy().into_owned();
                    scan_options_changed = true;
                    scan_requested = true;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(text("download_organizer_min_size"));
            scan_options_changed |= ui
                .add_enabled(
                    editing_enabled,
                    egui::DragValue::new(&mut self.min_size_mib).range(0..=102_400),
                )
                .changed();
            ui.label(text("download_organizer_min_age"));
            scan_options_changed |= ui
                .add_enabled(
                    editing_enabled,
                    egui::DragValue::new(&mut self.min_age_days).range(0..=3_650),
                )
                .changed();
        });
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(editing_enabled, |ui| {
                scan_options_changed |= ui
                    .checkbox(
                        &mut self.include_directories,
                        text("download_organizer_include_folders"),
                    )
                    .changed();
            });
            if ui
                .add_enabled(
                    !host_busy && !self.is_busy(),
                    egui::Button::new(text("download_organizer_scan_again")),
                )
                .clicked()
            {
                scan_requested = true;
            }
            if ui
                .add_enabled(
                    self.active_operation == Some(ActiveOperation::Scan)
                        || self.active_operation == Some(ActiveOperation::Delete),
                    egui::Button::new(text("download_organizer_stop")),
                )
                .clicked()
            {
                self.cancellation.cancel();
                self.notice = None;
            }
        });
        if scan_options_changed {
            self.invalidate_preview();
        }
        self.try_start_entry_scan(host_busy, language);
        if scan_requested {
            self.start_scan(host_busy, false, language);
        }

        match self.active_operation {
            Some(ActiveOperation::Scan) => {
                crate::loading(ui, text("download_organizer_loading_scan"));
                if let Some(progress) = self.scan_progress.lock().ok().and_then(|slot| slot.clone())
                {
                    ui.small(
                        text("download_organizer_scan_progress")
                            .replace("{path}", &progress.current_root)
                            .replace("{scanned}", &progress.scanned_entries.to_string())
                            .replace("{candidates}", &progress.candidates_found.to_string()),
                    );
                }
            }
            Some(ActiveOperation::Delete) => {
                crate::loading(ui, text("download_organizer_loading_delete"));
                if let Some(progress) = self
                    .delete_progress
                    .lock()
                    .ok()
                    .and_then(|slot| slot.clone())
                {
                    ui.small(
                        text("download_organizer_delete_progress")
                            .replace("{completed}", &progress.completed.to_string())
                            .replace("{total}", &progress.total.to_string())
                            .replace("{path}", &progress.current_path),
                    );
                }
            }
            Some(ActiveOperation::Reveal) => {
                crate::loading(ui, text("download_organizer_loading_reveal"))
            }
            None => {}
        }

        if let Some(error) = &self.error {
            ui.colored_label(
                app_material::error(),
                localize_download_notice(language, error),
            );
        }
        if let Some(notice) = &self.notice {
            ui.colored_label(
                app_material::warning(),
                localize_download_notice(language, notice),
            );
        }
        if !self.delete_report.is_empty() {
            ui.group(|ui| {
                ui.label(RichText::new(text("download_organizer_previous_result")).strong());
                for line in self.delete_report.iter().take(20) {
                    ui.label(render_delete_report_line(language, line));
                }
            });
        }
        if let Some(result) = self.result.clone() {
            self.render_scan_result(ui, result, language, host_busy);
        } else if self.active_operation != Some(ActiveOperation::Scan) {
            ui.label(text("download_organizer_no_results"));
        }
        if self.pending_confirmation {
            self.render_confirmation(ui, language, host_busy);
        }
    }

    fn render_scan_result(
        &mut self,
        ui: &mut egui::Ui,
        result: DownloadScanResult,
        language: Language,
        host_busy: bool,
    ) {
        let text = |key| crate::language::text(language, key);
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(
                text("download_organizer_scan_summary")
                    .replace("{notice}", &scan_notice(language, &result))
                    .replace("{scanned}", &result.scanned_entries.to_string())
                    .replace("{skipped}", &result.skipped_entries.to_string())
                    .replace("{candidates}", &result.candidates.len().to_string())
                    .replace("{size}", &format_size(result.total_bytes)),
            );
            if result.limited {
                ui.colored_label(
                    Color32::from_rgb(168, 105, 0),
                    text("download_organizer_result_limited"),
                );
            }
            if result.cancelled {
                ui.colored_label(
                    Color32::from_rgb(168, 105, 0),
                    text("download_organizer_result_partial"),
                );
            }
        });
        for issue in result.errors.iter().take(8) {
            ui.colored_label(
                Color32::from_rgb(168, 105, 0),
                text("download_organizer_skipped_issue")
                    .replace("{path}", &issue.path)
                    .replace("{detail}", &issue.message),
            );
        }
        if result.errors_truncated > 0 {
            ui.label(
                text("download_organizer_more_issues")
                    .replace("{count}", &result.errors_truncated.to_string()),
            );
        }

        let operation_blocked = host_busy || self.is_busy() || self.pending_confirmation;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !operation_blocked,
                    egui::Button::new(text("download_organizer_select_all")),
                )
                .clicked()
            {
                let selection = result
                    .candidates
                    .iter()
                    .filter(|candidate| self.matches_filter(candidate))
                    .take(CCLEANER_DOWNLOAD_MAX_SELECTION)
                    .map(|candidate| candidate.id.clone())
                    .collect();
                self.selected = selection;
                self.confirmation.clear();
            }
            if ui
                .add_enabled(
                    !operation_blocked,
                    egui::Button::new(text("download_organizer_clear_selection")),
                )
                .clicked()
            {
                self.selected.clear();
                self.confirmation.clear();
            }
            ui.label(
                text("download_organizer_selected_count")
                    .replace("{selected}", &self.selected.len().to_string())
                    .replace("{max}", &CCLEANER_DOWNLOAD_MAX_SELECTION.to_string()),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(text("download_organizer_category"));
            egui::ComboBox::from_id_salt("ccleaner_download_category_filter")
                .selected_text(
                    self.category_filter
                        .map(|category| download_category_label(language, category))
                        .unwrap_or(text("download_organizer_all_categories")),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.category_filter,
                        None,
                        text("download_organizer_all_categories"),
                    );
                    for category in all_categories() {
                        ui.selectable_value(
                            &mut self.category_filter,
                            Some(category),
                            download_category_label(language, category),
                        );
                    }
                });
            ui.label(text("download_organizer_sort"));
            egui::ComboBox::from_id_salt("ccleaner_download_sort")
                .selected_text(sort_label(language, self.sort_order))
                .show_ui(ui, |ui| {
                    for sort in [
                        DownloadSortOrder::Recommended,
                        DownloadSortOrder::Category,
                        DownloadSortOrder::Size,
                        DownloadSortOrder::Age,
                    ] {
                        ui.selectable_value(&mut self.sort_order, sort, sort_label(language, sort));
                    }
                });
            ui.label(text("download_organizer_search"));
            ui.add(
                TextEdit::singleline(&mut self.query)
                    .desired_width(220.0)
                    .hint_text(text("download_organizer_search_hint")),
            );
        });

        let mut visible = result
            .candidates
            .iter()
            .filter(|candidate| self.matches_filter(candidate))
            .cloned()
            .collect::<Vec<_>>();
        sort_download_candidates(&mut visible, self.sort_order);
        ui.label(
            text("download_organizer_visible_count")
                .replace("{shown}", &visible.len().min(self.shown).to_string())
                .replace("{total}", &visible.len().to_string()),
        );
        egui::ScrollArea::vertical()
            .max_height(360.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.strong(text("download_organizer_column_select"));
                    ui.strong(text("download_organizer_column_item"));
                    ui.strong(text("download_organizer_column_size"));
                    ui.strong(text("download_organizer_column_modified"));
                    ui.strong(text("download_organizer_column_age"));
                    ui.strong(text("download_organizer_column_action"));
                });
                for candidate in visible.iter().take(self.shown) {
                    if let RowAction::Reveal(id) =
                        self.render_candidate_row(ui, language, candidate, operation_blocked)
                    {
                        self.start_reveal(result.scan_id.clone(), id, language);
                    }
                }
            });
        if self.shown < visible.len() && ui.button(text("download_organizer_show_more")).clicked() {
            self.shown = self.shown.saturating_add(PAGE_SIZE);
        }
        ui.horizontal(|ui| {
            ui.label(text("download_organizer_delete_mode"));
            let previous_mode = self.mode;
            ui.add_enabled_ui(!operation_blocked, |ui| {
                egui::ComboBox::from_id_salt("ccleaner_download_delete_mode")
                    .selected_text(delete_mode_label(language, self.mode))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.mode,
                            DownloadDeleteMode::Recycle,
                            text("download_organizer_mode_recycle"),
                        );
                        ui.selectable_value(
                            &mut self.mode,
                            DownloadDeleteMode::Permanent,
                            text("download_organizer_mode_permanent"),
                        );
                    });
            });
            if previous_mode != self.mode {
                self.confirmation.clear();
                self.pending_confirmation = false;
            }
            if ui
                .add_enabled(
                    !operation_blocked && !self.selected.is_empty(),
                    egui::Button::new(text("download_organizer_review_selected")),
                )
                .clicked()
            {
                self.pending_confirmation = true;
                self.confirmation.clear();
                self.error = None;
                self.notice = None;
            }
        });
    }

    fn render_candidate_row(
        &mut self,
        ui: &mut egui::Ui,
        language: Language,
        candidate: &DownloadCandidate,
        blocked: bool,
    ) -> RowAction {
        let text = |key| crate::language::text(language, key);
        let mut reveal = false;
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                let mut checked = self.selected.contains(&candidate.id);
                if ui
                    .add_enabled(!blocked, egui::Checkbox::new(&mut checked, ""))
                    .changed()
                {
                    if checked {
                        if self.selected.len() < CCLEANER_DOWNLOAD_MAX_SELECTION {
                            self.selected.insert(candidate.id.clone());
                        } else {
                            self.notice = Some(format!(
                                "一次最多选择 {} 项。",
                                CCLEANER_DOWNLOAD_MAX_SELECTION
                            ));
                        }
                    } else {
                        self.selected.remove(&candidate.id);
                    }
                    self.confirmation.clear();
                }
                ui.colored_label(
                    app_material::primary(),
                    download_category_label(language, candidate.category),
                );
                ui.label(RichText::new(&candidate.name).strong());
                ui.label(format_size(candidate.size_bytes));
                ui.label(if candidate.modified_text.is_empty() {
                    "-"
                } else {
                    &candidate.modified_text
                });
                ui.label(
                    text("download_organizer_age_days")
                        .replace("{days}", &candidate.age_days.to_string()),
                );
                if ui
                    .add_enabled(
                        !blocked,
                        egui::Button::new(text("download_organizer_reveal")),
                    )
                    .clicked()
                {
                    reveal = true;
                }
            });
            ui.label(text("download_organizer_path").replace("{path}", &candidate.path));
            ui.label(
                RichText::new(localized_download_suggestion(language, candidate))
                    .color(app_material::warning()),
            );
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
            let title = if self.mode == DownloadDeleteMode::Permanent {
                text("download_organizer_confirm_permanent_title")
            } else {
                text("download_organizer_confirm_recycle_title")
            };
            ui.heading(RichText::new(title).strong().color(
                if self.mode == DownloadDeleteMode::Permanent {
                    app_material::error()
                } else {
                    app_material::primary()
                },
            ));
            ui.label(
                text("download_organizer_confirm_summary")
                    .replace("{count}", &selected.len().to_string())
                    .replace("{size}", &format_size(total)),
            );
            if self.mode == DownloadDeleteMode::Permanent {
                ui.colored_label(
                    app_material::error(),
                    text("download_organizer_permanent_warning"),
                );
            } else {
                ui.label(text("download_organizer_recycle_warning"));
            }
            egui::ScrollArea::vertical()
                .max_height(180.0)
                .show(ui, |ui| {
                    for candidate in &selected {
                        ui.label(
                            text("download_organizer_candidate_summary")
                                .replace(
                                    "{category}",
                                    download_category_label(language, candidate.category),
                                )
                                .replace("{name}", &candidate.name)
                                .replace("{path}", &candidate.path),
                        );
                    }
                });
            ui.horizontal(|ui| {
                ui.label(
                    text("download_organizer_confirmation_phrase")
                        .replace("{phrase}", self.mode.confirmation()),
                );
                ui.add_enabled(
                    !self.is_busy() && !host_busy,
                    TextEdit::singleline(&mut self.confirmation).desired_width(280.0),
                );
            });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.is_busy()
                            && !host_busy
                            && self.confirmation == self.mode.confirmation(),
                        egui::Button::new(if self.mode == DownloadDeleteMode::Permanent {
                            text("download_organizer_confirm_permanent")
                        } else {
                            text("download_organizer_confirm_recycle")
                        }),
                    )
                    .clicked()
                {
                    self.execute_delete(host_busy, language);
                }
                if ui
                    .add_enabled(
                        !self.is_busy(),
                        egui::Button::new(text("download_organizer_cancel")),
                    )
                    .clicked()
                {
                    self.pending_confirmation = false;
                    self.confirmation.clear();
                }
            });
        });
    }

    fn matches_filter(&self, candidate: &DownloadCandidate) -> bool {
        if self
            .category_filter
            .is_some_and(|category| candidate.category != category)
        {
            return false;
        }
        let query = self.query.trim().to_lowercase();
        query.is_empty()
            || candidate.name.to_lowercase().contains(&query)
            || candidate.path.to_lowercase().contains(&query)
    }

    fn selected_candidates(&self) -> Vec<DownloadCandidate> {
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
        self.error = None;
        self.notice = Some("扫描设置已变化；请重新扫描后再选择清理项目。".to_owned());
    }

    fn start_scan(&mut self, host_busy: bool, automatic_entry: bool, language: Language) {
        if self.is_busy() || host_busy {
            return;
        }
        self.entry_scan_pending = false;
        let root = self.root.trim().to_owned();
        let roots = if root.is_empty() {
            self.provider.default_roots()
        } else {
            vec![root.clone()]
        };
        if roots.is_empty() {
            self.error = Some(
                crate::language::text(language, "download_organizer_no_download_roots").to_owned(),
            );
            return;
        }
        let provider = Arc::clone(&self.provider);
        let local_drive_roots = self.entry_local_drive_roots.clone();
        let options = DownloadScanOptions {
            min_size_bytes: u64::from(self.min_size_mib).saturating_mul(MIB),
            min_age_days: self.min_age_days,
            include_directories: self.include_directories,
            ..DownloadScanOptions::default()
        };
        let cancellation = CancellationToken::default();
        self.cancellation = cancellation.clone();
        self.begin_activity(ActiveOperation::Scan, language, Some(cancellation.clone()));
        let progress = Arc::clone(&self.scan_progress);
        if let Ok(mut slot) = progress.lock() {
            *slot = None;
        }
        let (sender, receiver) = mpsc::channel();
        let worker = thread::spawn(move || {
            let target_is_still_local = !automatic_entry
                || (roots.len() == 1
                    && local_drive_roots.iter().any(|local_root| {
                        existing_directory_is_under_local_drive(&root, local_root)
                    }));
            let result = if target_is_still_local {
                provider.scan(&roots, &options, &cancellation, &|update| {
                    if let Ok(mut slot) = progress.lock() {
                        *slot = Some(update);
                    }
                })
            } else {
                Err("自动扫描目标在任务启动前已变化或不再是本机普通目录。".to_owned())
            };
            let _ = sender.send(WorkerMessage::Scan(result));
        });
        self.activity_tasks.track_shutdown_worker(worker);
        self.receiver = Some(receiver);
        self.active_operation = Some(ActiveOperation::Scan);
        self.shown = PAGE_SIZE;
        self.result = None;
        self.selected.clear();
        self.pending_confirmation = false;
        self.confirmation.clear();
        self.error = None;
        self.notice = None;
    }

    fn try_start_entry_scan(&mut self, host_busy: bool, language: Language) {
        if self.entry_scan_pending && !host_busy && !self.is_busy() && self.has_local_entry_target()
        {
            self.start_scan(host_busy, true, language);
        }
    }

    fn has_local_entry_target(&self) -> bool {
        !self.root.trim().is_empty()
            && self
                .entry_local_drive_roots
                .iter()
                .any(|root| existing_directory_is_under_local_drive(&self.root, root))
    }

    fn execute_delete(&mut self, host_busy: bool, language: Language) {
        if host_busy || self.is_busy() || !self.pending_confirmation {
            return;
        }
        let Some(scan) = self.result.as_ref() else {
            self.error = Some("下载扫描已过期，请重新扫描。".to_owned());
            return;
        };
        let ids = self.selected.iter().cloned().collect::<Vec<_>>();
        self.pending_delete_count = ids.len();
        let scan_id = scan.scan_id.clone();
        let confirmation = self.confirmation.clone();
        let mode = self.mode;
        let provider = Arc::clone(&self.provider);
        let cancellation = CancellationToken::default();
        self.cancellation = cancellation.clone();
        self.begin_activity(
            ActiveOperation::Delete,
            language,
            Some(cancellation.clone()),
        );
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
        self.active_operation = Some(ActiveOperation::Delete);
        self.pending_confirmation = false;
        self.error = None;
        self.notice = None;
    }

    fn start_reveal(&mut self, scan_id: String, id: String, language: Language) {
        if self.is_busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        self.begin_activity(ActiveOperation::Reveal, language, None);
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
                let previous_operation = self.active_operation.take();
                self.receiver = None;
                let unknown_summary_key = match previous_operation {
                    Some(ActiveOperation::Scan) => "download_organizer_activity_scan_unknown",
                    Some(ActiveOperation::Delete) => "download_organizer_activity_delete_unknown",
                    Some(ActiveOperation::Reveal) => "download_organizer_activity_reveal_unknown",
                    None => "download_organizer_activity_delete_unknown",
                };
                self.finish_activity(
                    OperationStatus::Unknown,
                    text(unknown_summary_key).to_owned(),
                );
                if previous_operation == Some(ActiveOperation::Delete) {
                    self.result = None;
                    self.selected.clear();
                    self.pending_confirmation = false;
                    self.confirmation.clear();
                    self.start_scan(false, false, language);
                }
                self.error = Some("下载整理后台操作意外结束。".to_owned());
                let action_key = match previous_operation {
                    Some(ActiveOperation::Scan) => "download_organizer_history_scan_action",
                    Some(ActiveOperation::Delete) => "download_organizer_history_delete_action",
                    Some(ActiveOperation::Reveal) | None => {
                        "download_organizer_history_reveal_action"
                    }
                };
                self.push_history(
                    language,
                    action_key,
                    text("download_organizer_history_worker_disconnected").to_owned(),
                );
                return;
            }
        };
        self.receiver = None;
        self.active_operation = None;
        match message {
            WorkerMessage::Scan(Ok(result)) => {
                let candidates = result.candidates.len();
                let issues = result.errors.len() + result.errors_truncated;
                let status = if result.cancelled {
                    OperationStatus::Cancelled
                } else if result.skipped_entries > 0 || issues > 0 || result.limited {
                    OperationStatus::Partial
                } else {
                    OperationStatus::Success
                };
                let scanned = result.scanned_entries.to_string();
                let candidates_text = candidates.to_string();
                let skipped = result.skipped_entries.to_string();
                let issues_text = issues.to_string();
                let limited = text(if result.limited {
                    "download_organizer_yes"
                } else {
                    "download_organizer_no"
                });
                let cancelled = text(if result.cancelled {
                    "download_organizer_yes"
                } else {
                    "download_organizer_no"
                });
                self.finish_activity(
                    status,
                    render_download_activity_template(
                        text("download_organizer_activity_scan_summary"),
                        &[
                            ("scanned", &scanned),
                            ("candidates", &candidates_text),
                            ("skipped", &skipped),
                            ("issues", &issues_text),
                            ("limited", limited),
                            ("cancelled", cancelled),
                        ],
                    ),
                );
                self.notice = Some(result.message.clone());
                self.push_history(
                    language,
                    "download_organizer_history_scan_action",
                    text("download_organizer_history_scan_complete")
                        .replace(
                            "{status}",
                            text(if result.cancelled {
                                "download_organizer_history_status_partial"
                            } else {
                                "download_organizer_history_status_complete"
                            }),
                        )
                        .replace("{candidates}", &result.candidates.len().to_string())
                        .replace("{scanned}", &result.scanned_entries.to_string())
                        .replace("{skipped}", &result.skipped_entries.to_string())
                        .replace("{bytes}", &result.total_bytes.to_string())
                        .replace(
                            "{limited}",
                            text(if result.limited {
                                "download_organizer_yes"
                            } else {
                                "download_organizer_no"
                            }),
                        ),
                );
                self.result = Some(result);
                self.selected.clear();
                self.shown = PAGE_SIZE;
                self.error = None;
            }
            WorkerMessage::Scan(Err(error)) => {
                let (status, summary_key) = if self.cancellation.is_cancelled() {
                    (
                        OperationStatus::Cancelled,
                        "download_organizer_activity_cancelled",
                    )
                } else {
                    (
                        OperationStatus::Failure,
                        "download_organizer_activity_failed",
                    )
                };
                self.finish_activity(status, text(summary_key).to_owned());
                self.error = Some(error.clone());
                self.notice = None;
                self.push_history(
                    language,
                    "download_organizer_history_scan_action",
                    text("download_organizer_history_scan_failed").to_owned(),
                );
            }
            WorkerMessage::Delete(Ok(result)) => {
                let recycled = result.recycled_ids.len();
                let deleted = result.permanently_deleted_ids.len();
                let failed = result.failed.len();
                let completed = recycled + deleted;
                let remaining = self
                    .pending_delete_count
                    .saturating_sub(completed.saturating_add(failed));
                let status = if completed == self.pending_delete_count && failed == 0 {
                    OperationStatus::Success
                } else if completed > 0 {
                    OperationStatus::Partial
                } else if result.cancelled && failed == 0 {
                    OperationStatus::Cancelled
                } else {
                    OperationStatus::Failure
                };
                let selected = self.pending_delete_count.to_string();
                let recycled_text = recycled.to_string();
                let deleted_text = deleted.to_string();
                let failed_text = failed.to_string();
                let remaining_text = remaining.to_string();
                let mode = delete_mode_label(language, self.mode);
                let cancelled = text(if result.cancelled {
                    "download_organizer_yes"
                } else {
                    "download_organizer_no"
                });
                self.finish_activity(
                    status,
                    render_download_activity_template(
                        text("download_organizer_activity_delete_summary"),
                        &[
                            ("mode", mode),
                            ("selected", &selected),
                            ("recycled", &recycled_text),
                            ("deleted", &deleted_text),
                            ("failed", &failed_text),
                            ("remaining", &remaining_text),
                            ("cancelled", cancelled),
                        ],
                    ),
                );
                self.push_history(
                    language,
                    "download_organizer_history_delete_action",
                    text("download_organizer_history_delete_complete")
                        .replace("{mode}", delete_mode_label(language, self.mode))
                        .replace("{selected}", &self.pending_delete_count.to_string())
                        .replace("{recycled}", &result.recycled_ids.len().to_string())
                        .replace(
                            "{deleted}",
                            &result.permanently_deleted_ids.len().to_string(),
                        )
                        .replace("{failed}", &result.failed.len().to_string())
                        .replace(
                            "{cancelled}",
                            text(if result.cancelled {
                                "download_organizer_yes"
                            } else {
                                "download_organizer_no"
                            }),
                        ),
                );
                self.prepare_delete_report(&result);
                self.selected.clear();
                self.confirmation.clear();
                self.pending_confirmation = false;
                self.notice = Some("清理完成。".to_owned());
                self.start_scan(false, false, language);
            }
            WorkerMessage::Delete(Err(error)) => {
                self.finish_activity(
                    OperationStatus::Unknown,
                    text("download_organizer_activity_delete_unknown").to_owned(),
                );
                self.error = Some(error.clone());
                self.notice = None;
                self.push_history(
                    language,
                    "download_organizer_history_delete_action",
                    text("download_organizer_history_delete_failed")
                        .replace("{mode}", delete_mode_label(language, self.mode))
                        .replace("{selected}", &self.pending_delete_count.to_string()),
                );
                self.selected.clear();
                self.confirmation.clear();
                self.pending_confirmation = false;
                self.start_scan(false, false, language);
                self.error = Some(error);
                self.notice = Some("Cleanup did not complete. The previous scan is invalid; review fresh results before trying again.".to_owned());
            }
            WorkerMessage::Reveal(Ok(())) => {
                self.finish_activity(
                    OperationStatus::Success,
                    text("download_organizer_location_opened").to_owned(),
                );
                self.notice = Some("已打开所选项目的位置。".to_owned());
                self.push_history(
                    language,
                    "download_organizer_history_reveal_action",
                    text("download_organizer_history_reveal_opened").to_owned(),
                );
            }
            WorkerMessage::Reveal(Err(error)) => {
                if error.starts_with("无法打开下载项目位置（ShellExecuteW ") {
                    self.activity_tasks.record_sampled_session_error(
                        "C Cleaner Plus download location reveal",
                        "Could not open the selected download location in the file manager.",
                        3,
                    );
                }
                self.finish_activity(
                    OperationStatus::Failure,
                    text("download_organizer_history_reveal_failed").to_owned(),
                );
                self.error = Some(error.clone());
                self.push_history(
                    language,
                    "download_organizer_history_reveal_action",
                    text("download_organizer_history_reveal_failed").to_owned(),
                );
            }
        }
    }

    fn push_history(&mut self, language: Language, action_key: &str, detail: String) {
        self.history_events.push((
            crate::language::text(language, action_key).to_owned(),
            crate::language::text(language, "download_organizer_history_target").to_owned(),
            detail,
        ));
    }

    fn begin_activity(
        &mut self,
        operation: ActiveOperation,
        language: Language,
        cancellation: Option<CancellationToken>,
    ) {
        let (title_key, stage_key) = download_activity_keys(operation);
        let title = crate::language::text(language, title_key);
        let stage = crate::language::text(language, stage_key);
        let mut activity = if let Some(cancellation) = cancellation {
            self.activity_tasks.begin_cancellable(
                title,
                crate::language::text(language, "nav_cleanup"),
                cancellation,
            )
        } else {
            self.activity_tasks
                .begin(title, crate::language::text(language, "nav_cleanup"))
        };
        activity.progress(stage, None, None, stage);
        self.activity = Some(activity);
    }

    fn report_activity_progress(&mut self, language: Language) {
        let Some(operation) = self.active_operation else {
            return;
        };
        let update = match operation {
            ActiveOperation::Scan => self
                .scan_progress
                .lock()
                .ok()
                .and_then(|slot| slot.clone())
                .map(|progress| {
                    let scanned = progress.scanned_entries;
                    let candidates = progress.candidates_found;
                    (
                        "download_organizer_activity_scan_stage",
                        Some(scanned as u64),
                        None,
                        render_download_activity_template(
                            crate::language::text(
                                language,
                                "download_organizer_activity_scan_progress",
                            ),
                            &[
                                ("scanned", &scanned.to_string()),
                                ("candidates", &candidates.to_string()),
                            ],
                        ),
                    )
                }),
            ActiveOperation::Delete => self
                .delete_progress
                .lock()
                .ok()
                .and_then(|slot| slot.clone())
                .map(|progress| {
                    let completed = progress.completed as u64;
                    let total = progress.total as u64;
                    let completed_text = completed.to_string();
                    let total_text = total.to_string();
                    (
                        "download_organizer_activity_delete_stage",
                        Some(completed),
                        (total > 0).then_some(total),
                        render_download_activity_template(
                            crate::language::text(
                                language,
                                "download_organizer_activity_delete_progress",
                            ),
                            &[("completed", &completed_text), ("total", &total_text)],
                        ),
                    )
                }),
            ActiveOperation::Reveal => None,
        };
        let Some((stage_key, completed, total, message)) = update else {
            return;
        };
        let Some(activity) = self.activity.as_mut() else {
            return;
        };
        activity.progress(
            crate::language::text(language, stage_key),
            completed,
            total,
            message,
        );
    }

    fn finish_activity(&mut self, status: OperationStatus, summary: String) {
        if let Some(mut activity) = self.activity.take() {
            activity.finish(status, summary);
        }
    }

    fn prepare_delete_report(&mut self, result: &DownloadDeleteResult) {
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
            self.delete_report
                .push(DeleteReportLine::Failed(path, error.clone()));
        }
        if result.cancelled {
            self.delete_report.push(DeleteReportLine::Cancelled);
        }
    }
}

fn download_activity_keys(operation: ActiveOperation) -> (&'static str, &'static str) {
    match operation {
        ActiveOperation::Scan => (
            "download_organizer_activity_scan_title",
            "download_organizer_activity_scan_stage",
        ),
        ActiveOperation::Delete => (
            "download_organizer_activity_delete_title",
            "download_organizer_activity_delete_stage",
        ),
        ActiveOperation::Reveal => (
            "download_organizer_activity_reveal_title",
            "download_organizer_activity_reveal_stage",
        ),
    }
}

fn render_download_activity_template(template: &str, values: &[(&str, &str)]) -> String {
    let mut rendered = String::with_capacity(template.len());
    let mut remaining = template;
    while let Some(open) = remaining.find('{') {
        let Some(close_offset) = remaining[open..].find('}') else {
            rendered.push_str(remaining);
            return rendered;
        };
        let close = open + close_offset;
        rendered.push_str(&remaining[..open]);
        let name = &remaining[open + 1..close];
        if let Some((_, value)) = values.iter().find(|(key, _)| *key == name) {
            rendered.push_str(value);
        } else {
            rendered.push_str(&remaining[open..=close]);
        }
        remaining = &remaining[close + 1..];
    }
    rendered.push_str(remaining);
    rendered
}

fn all_categories() -> [DownloadCategory; 9] {
    [
        DownloadCategory::Installer,
        DownloadCategory::Archive,
        DownloadCategory::Document,
        DownloadCategory::Image,
        DownloadCategory::Video,
        DownloadCategory::Audio,
        DownloadCategory::Temporary,
        DownloadCategory::Folder,
        DownloadCategory::Other,
    ]
}

fn download_category_label(language: Language, category: DownloadCategory) -> &'static str {
    crate::language::text(
        language,
        match category {
            DownloadCategory::Installer => "download_organizer_category_installer",
            DownloadCategory::Archive => "download_organizer_category_archive",
            DownloadCategory::Document => "download_organizer_category_document",
            DownloadCategory::Image => "download_organizer_category_image",
            DownloadCategory::Video => "download_organizer_category_video",
            DownloadCategory::Audio => "download_organizer_category_audio",
            DownloadCategory::Temporary => "download_organizer_category_temporary",
            DownloadCategory::Folder => "download_organizer_category_folder",
            DownloadCategory::Other => "download_organizer_category_other",
        },
    )
}

fn sort_label(language: Language, sort: DownloadSortOrder) -> &'static str {
    match sort {
        DownloadSortOrder::Recommended => {
            crate::language::text(language, "download_organizer_sort_recommended")
        }
        DownloadSortOrder::Category => {
            crate::language::text(language, "download_organizer_sort_category")
        }
        DownloadSortOrder::Size => crate::language::text(language, "download_organizer_sort_size"),
        DownloadSortOrder::Age => crate::language::text(language, "download_organizer_sort_age"),
    }
}

fn delete_mode_label(language: Language, mode: DownloadDeleteMode) -> &'static str {
    match mode {
        DownloadDeleteMode::Recycle => {
            crate::language::text(language, "download_organizer_mode_recycle")
        }
        DownloadDeleteMode::Permanent => {
            crate::language::text(language, "download_organizer_mode_permanent")
        }
    }
}

fn scan_notice(language: Language, result: &DownloadScanResult) -> String {
    let text = |key| crate::language::text(language, key);
    if result.roots.is_empty() {
        return text("download_organizer_no_download_roots").to_owned();
    }
    if result.cancelled {
        return text("download_organizer_scan_cancelled")
            .replace("{count}", &result.candidates.len().to_string());
    }
    text("download_organizer_scan_complete")
        .replace("{count}", &result.candidates.len().to_string())
        .replace("{size}", &format_size(result.total_bytes))
}

fn render_delete_report_line(language: Language, line: &DeleteReportLine) -> String {
    let text = |key| crate::language::text(language, key);
    match line {
        DeleteReportLine::Recycled(path) => {
            text("download_organizer_report_recycled").replace("{path}", path)
        }
        DeleteReportLine::Deleted(path) => {
            text("download_organizer_report_deleted").replace("{path}", path)
        }
        DeleteReportLine::Failed(path, detail) => text("download_organizer_report_failed")
            .replace("{path}", path)
            .replace("{detail}", detail),
        DeleteReportLine::Cancelled => text("download_organizer_report_cancelled").to_owned(),
    }
}

fn localize_download_notice(language: Language, message: &str) -> String {
    let text = |key| crate::language::text(language, key);
    let translations = [
        (
            "Automatic scanning is limited to existing local download folders. Missing directories and network paths require a manual scan.",
            "download_organizer_auto_scan_restriction",
        ),
        (
            "扫描设置已变化；请重新扫描后再选择清理项目。",
            "download_organizer_scan_options_changed",
        ),
        (
            "请先选择有效的下载目录；不会扩大到其他路径。",
            "download_organizer_invalid_root",
        ),
        (
            "下载扫描已过期，请重新扫描。",
            "download_organizer_scan_expired",
        ),
        (
            "下载整理后台操作意外结束。",
            "download_organizer_worker_disconnected",
        ),
        ("清理完成。", "download_organizer_cleanup_complete"),
        (
            "已打开所选项目的位置。",
            "download_organizer_location_opened",
        ),
        (
            "Cleanup did not complete. The previous scan is invalid; review fresh results before trying again.",
            "download_organizer_cleanup_incomplete",
        ),
        (
            "未找到下载目录，请手动选择目录",
            "download_organizer_no_download_roots",
        ),
    ];
    for (original, key) in translations {
        if message == original {
            return text(key).to_owned();
        }
    }
    if let Some(maximum) = message
        .strip_prefix("一次最多选择 ")
        .and_then(|message| message.strip_suffix(" 项。"))
    {
        return text("download_organizer_max_selection_notice").replace("{max}", maximum);
    }
    if let Some(count) = message
        .strip_prefix("已取消，已列出 ")
        .and_then(|message| message.strip_suffix(" 个候选项"))
    {
        return text("download_organizer_scan_cancelled").replace("{count}", count);
    }
    if let Some((count, size)) = message
        .strip_prefix("已列出 ")
        .and_then(|message| message.split_once(" 个下载候选项，合计约 "))
    {
        return text("download_organizer_scan_complete")
            .replace("{count}", count)
            .replace("{size}", size);
    }
    message.to_owned()
}

fn localized_download_suggestion(language: Language, candidate: &DownloadCandidate) -> String {
    let text = |key| crate::language::text(language, key);
    if candidate.suggestion.is_empty() || candidate.suggestion == "建议人工确认" {
        return text("download_organizer_suggestion_review").to_owned();
    }
    candidate
        .suggestion
        .split('；')
        .map(|suggestion| {
            let key = match suggestion {
                "常见下载残留" => "download_organizer_suggestion_common_residue",
                "超过 180 天未修改" => "download_organizer_suggestion_age_180",
                "超过 90 天未修改" => "download_organizer_suggestion_age_90",
                "体积超过 1 GB" => "download_organizer_suggestion_size_gb",
                "体积较大" => "download_organizer_suggestion_size_large",
                "目录占用需确认内容" => "download_organizer_suggestion_folder",
                _ => return suggestion.to_owned(),
            };
            text(key).to_owned()
        })
        .collect::<Vec<_>>()
        .join(text("download_organizer_suggestion_separator"))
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
    same_local_drive(path, root) && Path::new(path).is_absolute() && Path::new(path).is_dir()
}
