use crate::language::Language;
use app_core::cancellation::CancellationToken;
use app_core::downloads_review::{
    DownloadEntry, DownloadKind, DownloadsReviewProvider, DownloadsScanResult,
    DownloadsTrashResult, DOWNLOADS_TRASH_CONFIRMATION,
};
use app_material::ThemeMode;
use eframe::egui::{self, RichText};
use std::collections::BTreeSet;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const PAGE_SIZE: usize = 50;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum KindFilter {
    #[default]
    All,
    Installer,
    Archive,
    DiskImage,
    Other,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum SortOrder {
    Age,
    Name,
    #[default]
    Size,
}

struct ReviewFilters {
    search: String,
    age_days: u32,
    kind: KindFilter,
    sort: SortOrder,
    shown: usize,
}

impl Default for ReviewFilters {
    fn default() -> Self {
        Self {
            search: String::new(),
            age_days: 30,
            kind: KindFilter::All,
            sort: SortOrder::Size,
            shown: PAGE_SIZE,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ActiveOperation {
    Scan,
    Trash,
    Reveal,
}

enum WorkerMessage {
    Scan(Result<DownloadsScanResult, String>),
    Trash(Result<DownloadsTrashResult, String>),
    Reveal(Result<(), String>),
}

enum ReviewAction {
    None,
    Trash,
    Reveal(String),
}

pub(super) struct DownloadsReviewHistoryEvent {
    pub(super) action: String,
    pub(super) target: String,
    pub(super) detail: String,
}

/// Downloads review UI with scan cancellation and identity-checked trash requests.
pub(super) struct KuduDownloadsReviewPanel {
    provider: Arc<dyn DownloadsReviewProvider>,
    filters: ReviewFilters,
    result: Option<DownloadsScanResult>,
    selected: BTreeSet<String>,
    confirmation: String,
    confirmed: bool,
    trash_result: Option<DownloadsTrashResult>,
    error: Option<String>,
    notice: Option<String>,
    active_operation: Option<ActiveOperation>,
    cancellation: CancellationToken,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    history_events: Vec<DownloadsReviewHistoryEvent>,
    entry_refresh_started: bool,
}

impl KuduDownloadsReviewPanel {
    pub(super) fn new(provider: Arc<dyn DownloadsReviewProvider>) -> Self {
        Self {
            provider,
            filters: ReviewFilters::default(),
            result: None,
            selected: BTreeSet::new(),
            confirmation: String::new(),
            confirmed: false,
            trash_result: None,
            error: None,
            notice: None,
            active_operation: None,
            cancellation: CancellationToken::default(),
            receiver: None,
            history_events: Vec::new(),
            entry_refresh_started: false,
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.active_operation.is_some()
    }

    pub(super) fn take_history_events(
        &mut self,
        language: Language,
    ) -> Vec<DownloadsReviewHistoryEvent> {
        std::mem::take(&mut self.history_events)
            .into_iter()
            .map(|mut event| {
                let original_action = event.action.clone();
                event.detail =
                    localize_downloads_history_detail(language, &original_action, &event.detail);
                event.action = localize_downloads_history_action(language, &event.action);
                event.target =
                    downloads_text(language, "downloads_review_history_target").to_owned();
                event
            })
            .collect()
    }

    /// Renders the standalone page while preserving this panel's scan and review state.
    pub(super) fn render(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        host_busy: bool,
    ) {
        if !self.entry_refresh_started && !host_busy {
            self.entry_refresh_started = true;
            self.start_scan();
        }
        self.show_contents(ui, theme, language, host_busy);
    }

    fn show_contents(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        host_busy: bool,
    ) {
        self.render_header(ui, theme, language);
        self.render_toolbar(ui, theme, language, host_busy);
        self.render_feedback(ui, theme, language);
        self.render_activity(ui, theme, language);

        if self.result.is_some() {
            let busy = self.is_busy() || host_busy;
            let mut action = ReviewAction::None;
            crate::material_card(ui, theme, |ui| {
                let result = self.result.as_ref().expect("result checked above");
                action = render_review_results(
                    ui,
                    ReviewResultsState {
                        result,
                        filters: &mut self.filters,
                        selected: &mut self.selected,
                        confirmation: &mut self.confirmation,
                        confirmed: &mut self.confirmed,
                        trash_result: self.trash_result.as_ref(),
                        language,
                        busy,
                    },
                );
            });
            match action {
                ReviewAction::None => {}
                ReviewAction::Trash if !host_busy => self.start_trash(),
                ReviewAction::Reveal(id) if !host_busy => self.start_reveal(id),
                ReviewAction::Trash | ReviewAction::Reveal(_) => {}
            }
        } else {
            if self.active_operation != Some(ActiveOperation::Scan) {
                self.render_empty_state(ui, theme, language);
            }
        }
    }

    /// Hosts may poll this even when the downloads page is temporarily not visible.
    pub(super) fn poll(&mut self, context: &egui::Context) {
        self.poll_worker();
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(120));
        }
    }

    fn render_header(&self, ui: &mut egui::Ui, theme: ThemeMode, language: Language) {
        crate::material_card(ui, theme, |ui| {
            ui.label(downloads_text(language, "downloads_review_description"));
            ui.add_space(6.0);
            ui.strong(
                RichText::new(downloads_text(language, "downloads_review_safety_title"))
                    .color(app_material::primary()),
            );
            ui.label(downloads_text(language, "downloads_review_safety_scope"));
        });
    }

    fn render_toolbar(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        host_busy: bool,
    ) {
        crate::material_card(ui, theme, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.is_busy() && !host_busy,
                        egui::Button::new(downloads_text(language, "downloads_review_scan")),
                    )
                    .clicked()
                {
                    self.start_scan();
                }
                if self.active_operation == Some(ActiveOperation::Scan)
                    && ui
                        .button(downloads_text(language, "downloads_review_stop_scan"))
                        .clicked()
                {
                    self.cancellation.cancel();
                    self.notice = None;
                }
            });
        });
    }

    fn render_feedback(&mut self, ui: &mut egui::Ui, theme: ThemeMode, language: Language) {
        if let Some(error) = self.error.clone() {
            crate::material_card(ui, theme, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        app_material::error(),
                        localize_downloads_message(language, &error),
                    );
                    if ui
                        .small_button(downloads_text(language, "downloads_review_dismiss"))
                        .clicked()
                    {
                        self.error = None;
                    }
                });
            });
        }
        if let Some(notice) = &self.notice {
            crate::material_card(ui, theme, |ui| {
                ui.label(
                    RichText::new(localize_downloads_message(language, notice))
                        .color(app_material::text_secondary()),
                );
            });
        }
    }

    fn render_activity(&self, ui: &mut egui::Ui, theme: ThemeMode, language: Language) {
        let message = match self.active_operation {
            Some(ActiveOperation::Scan) => Some("downloads_review_activity_scan"),
            Some(ActiveOperation::Trash) => Some("downloads_review_activity_trash"),
            Some(ActiveOperation::Reveal) => Some("downloads_review_activity_reveal"),
            None => None,
        };
        if let Some(message) = message {
            crate::material_card(ui, theme, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(downloads_text(language, message));
                });
            });
        }
    }

    fn render_empty_state(&self, ui: &mut egui::Ui, theme: ThemeMode, language: Language) {
        crate::material_card(ui, theme, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(22.0);
                ui.label(RichText::new("⇩").size(36.0).color(app_material::primary()));
                ui.heading(downloads_text(language, "downloads_review_empty_title"));
                ui.label(downloads_text(
                    language,
                    "downloads_review_empty_description",
                ));
                ui.add_space(22.0);
            });
        });
    }

    fn start_scan(&mut self) {
        if self.is_busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let cancellation = CancellationToken::default();
        self.cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = provider.scan(&cancellation);
            let _ = sender.send(WorkerMessage::Scan(result));
        });
        self.receiver = Some(receiver);
        self.active_operation = Some(ActiveOperation::Scan);
        self.filters.shown = PAGE_SIZE;
        self.result = None;
        self.selected.clear();
        self.confirmation.clear();
        self.confirmed = false;
        self.trash_result = None;
        self.error = None;
        self.notice = None;
    }

    fn start_trash(&mut self) {
        if self.is_busy()
            || !self.confirmed
            || self.confirmation != DOWNLOADS_TRASH_CONFIRMATION
            || self.selected.is_empty()
        {
            return;
        }
        let Some(result) = self.result.as_ref() else {
            return;
        };
        let provider = Arc::clone(&self.provider);
        let scan_id = result.scan_id.clone();
        let ids = self.selected.iter().cloned().collect::<Vec<_>>();
        let confirmation = self.confirmation.clone();
        self.confirmation.clear();
        self.confirmed = false;
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(WorkerMessage::Trash(provider.trash_selected(
                &scan_id,
                &ids,
                &confirmation,
            )));
        });
        self.receiver = Some(receiver);
        self.active_operation = Some(ActiveOperation::Trash);
        self.error = None;
        self.notice = None;
    }

    fn start_reveal(&mut self, id: String) {
        if self.is_busy() {
            return;
        }
        let Some(scan_id) = self.result.as_ref().map(|result| result.scan_id.clone()) else {
            return;
        };
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(WorkerMessage::Reveal(provider.reveal(&scan_id, &id)));
        });
        self.receiver = Some(receiver);
        self.active_operation = Some(ActiveOperation::Reveal);
        self.error = None;
        self.notice = None;
    }

    fn poll_worker(&mut self) {
        let Some(receiver) = self.receiver.as_ref() else {
            return;
        };
        let (messages, disconnected) = {
            let mut messages = Vec::new();
            let mut disconnected = false;
            loop {
                match receiver.try_recv() {
                    Ok(message) => messages.push(message),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
            (messages, disconnected)
        };

        let mut completed = false;
        for message in messages {
            match message {
                WorkerMessage::Scan(Ok(result)) => {
                    let detail = format!(
                        "Found {} candidates; skipped {} entries{}.",
                        result.files.len(),
                        result.skipped,
                        if result.limited {
                            "; scan limit reached"
                        } else {
                            ""
                        }
                    );
                    self.record_history("Downloads Review Scan", &detail);
                    self.result = Some(result);
                    self.active_operation = None;
                    completed = true;
                }
                WorkerMessage::Scan(Err(error)) => {
                    if error == "下载目录扫描已取消。" {
                        self.notice = Some("Downloads scan cancelled.".to_owned());
                        self.record_history("Downloads Review Scan", "Scan cancelled.");
                    } else {
                        self.error = Some(error.clone());
                        self.record_history(
                            "Downloads Review Scan",
                            "Scan failed; see the page for details.",
                        );
                    }
                    self.active_operation = None;
                    completed = true;
                }
                WorkerMessage::Trash(Ok(result)) => {
                    self.selected.clear();
                    self.confirmation.clear();
                    self.confirmed = false;
                    if let Some(scan) = self.result.as_mut() {
                        let trashed = result.trashed_ids.iter().collect::<BTreeSet<_>>();
                        scan.files.retain(|file| !trashed.contains(&file.id));
                    }
                    self.notice = None;
                    let detail = format!(
                        "Moved {} items to the Recycle Bin; skipped {}; {} recovery item(s) need review.",
                        result.trashed_ids.len(),
                        result.skipped_ids.len(),
                        result.recovery_paths.len()
                    );
                    self.record_history("Recycle Selected Downloads", &detail);
                    self.trash_result = Some(result);
                    self.active_operation = None;
                    completed = true;
                }
                WorkerMessage::Trash(Err(error)) => {
                    self.confirmation.clear();
                    self.confirmed = false;
                    self.error = Some(error.clone());
                    self.record_history(
                        "Recycle Selected Downloads",
                        "Recycle operation failed; see the page for details.",
                    );
                    self.active_operation = None;
                    completed = true;
                }
                WorkerMessage::Reveal(Ok(())) => {
                    self.notice = Some("Opened the selected file location.".to_owned());
                    self.record_history("Reveal Download Location", "Opened a file location.");
                    self.active_operation = None;
                    completed = true;
                }
                WorkerMessage::Reveal(Err(error)) => {
                    self.error = Some(error.clone());
                    self.record_history(
                        "Reveal Download Location",
                        "Could not open the selected location; see the page for details.",
                    );
                    self.active_operation = None;
                    completed = true;
                }
            }
        }

        if disconnected && !completed {
            let (error, action) = match self.active_operation.take() {
                Some(ActiveOperation::Scan) => (
                    "The Downloads scan worker exited unexpectedly.",
                    "Downloads Review Scan",
                ),
                Some(ActiveOperation::Trash) => (
                    "The recycle worker exited unexpectedly.",
                    "Recycle Selected Downloads",
                ),
                Some(ActiveOperation::Reveal) => (
                    "The reveal worker exited unexpectedly.",
                    "Reveal Download Location",
                ),
                None => (
                    "The Downloads review worker exited unexpectedly.",
                    "Downloads Review",
                ),
            };
            if action == "Recycle Selected Downloads" {
                self.confirmation.clear();
                self.confirmed = false;
            }
            self.error = Some(error.to_owned());
            self.record_history(action, "Operation worker exited unexpectedly.");
            completed = true;
        }
        if completed {
            self.receiver = None;
            self.cancellation = CancellationToken::default();
        }
    }

    fn record_history(&mut self, action: &str, detail: &str) {
        self.history_events.push(DownloadsReviewHistoryEvent {
            action: action.to_owned(),
            target: "Configured Downloads".to_owned(),
            detail: detail.to_owned(),
        });
    }
}

impl Drop for KuduDownloadsReviewPanel {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}

struct ReviewResultsState<'a> {
    result: &'a DownloadsScanResult,
    filters: &'a mut ReviewFilters,
    selected: &'a mut BTreeSet<String>,
    confirmation: &'a mut String,
    confirmed: &'a mut bool,
    trash_result: Option<&'a DownloadsTrashResult>,
    language: Language,
    busy: bool,
}

fn render_review_results(ui: &mut egui::Ui, state: ReviewResultsState<'_>) -> ReviewAction {
    let ReviewResultsState {
        result,
        filters,
        selected,
        confirmation,
        confirmed,
        trash_result,
        language,
        busy,
    } = state;

    ui.label(render_downloads_template(
        downloads_text(language, "downloads_review_folder"),
        &[("path", &result.directory)],
    ));
    if result.limited {
        ui.colored_label(
            app_material::warning(),
            downloads_text(language, "downloads_review_scan_limit"),
        );
    }

    let mut filters_changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(downloads_text(language, "downloads_review_search"));
        filters_changed |= ui
            .add_enabled(
                !busy,
                egui::TextEdit::singleline(&mut filters.search)
                    .desired_width(180.0)
                    .hint_text(downloads_text(language, "downloads_review_search_hint")),
            )
            .changed();
        ui.add_enabled_ui(!busy, |ui| {
            egui::ComboBox::from_id_salt("downloads_review_kind")
                .width(140.0)
                .selected_text(kind_filter_label(language, filters.kind))
                .show_ui(ui, |ui| {
                    for filter in [
                        KindFilter::All,
                        KindFilter::Installer,
                        KindFilter::Archive,
                        KindFilter::DiskImage,
                        KindFilter::Other,
                    ] {
                        filters_changed |= ui
                            .selectable_value(
                                &mut filters.kind,
                                filter,
                                kind_filter_label(language, filter),
                            )
                            .changed();
                    }
                });
        });
        ui.add_enabled_ui(!busy, |ui| {
            egui::ComboBox::from_id_salt("downloads_review_age")
                .width(150.0)
                .selected_text(age_filter_label(language, filters.age_days))
                .show_ui(ui, |ui| {
                    for days in [0, 30, 90, 180, 365] {
                        filters_changed |= ui
                            .selectable_value(
                                &mut filters.age_days,
                                days,
                                age_filter_label(language, days),
                            )
                            .changed();
                    }
                });
        });
        ui.add_enabled_ui(!busy, |ui| {
            egui::ComboBox::from_id_salt("downloads_review_sort")
                .width(140.0)
                .selected_text(sort_order_label(language, filters.sort))
                .show_ui(ui, |ui| {
                    for order in [SortOrder::Size, SortOrder::Age, SortOrder::Name] {
                        filters_changed |= ui
                            .selectable_value(
                                &mut filters.sort,
                                order,
                                sort_order_label(language, order),
                            )
                            .changed();
                    }
                });
        });
    });

    if filters_changed {
        selected.clear();
        confirmation.clear();
        *confirmed = false;
        filters.shown = PAGE_SIZE;
    }

    let files = filter_downloads(result, filters, current_time_ms());
    let selected_size = result
        .files
        .iter()
        .filter(|file| selected.contains(&file.id))
        .fold(0u64, |sum, file| sum.saturating_add(file.size));
    ui.horizontal_wrapped(|ui| {
        let matches = files.len().to_string();
        let total = result.files.len().to_string();
        let selected_count = selected.len().to_string();
        let selected_bytes = format_bytes(selected_size);
        let skipped = result.skipped.to_string();
        ui.label(render_downloads_template(
            downloads_text(language, "downloads_review_match_summary"),
            &[
                ("matches", &matches),
                ("total", &total),
                ("selected", &selected_count),
                ("size", &selected_bytes),
                ("skipped", &skipped),
            ],
        ));
        if ui
            .add_enabled(
                !busy && !files.is_empty(),
                egui::Button::new(downloads_text(language, "downloads_review_select_all")),
            )
            .clicked()
        {
            *selected = files.iter().map(|file| file.id.clone()).collect();
            confirmation.clear();
            *confirmed = false;
        }
    });

    if files.is_empty() {
        ui.label(if result.files.is_empty() {
            downloads_text(language, "downloads_review_no_files")
        } else {
            downloads_text(language, "downloads_review_no_matches")
        });
    } else {
        let visible_count = files.len().min(filters.shown);
        let row_height = ui.text_style_height(&egui::TextStyle::Body);
        let mut reveal = None;
        egui::ScrollArea::vertical().max_height(320.0).show_rows(
            ui,
            row_height,
            visible_count,
            |ui, rows| {
                for index in rows {
                    let file = files[index];
                    let mut is_selected = selected.contains(&file.id);
                    ui.horizontal(|ui| {
                        let size_mib = format!("{:.2}", file.size as f64 / 1_048_576.0);
                        if ui
                            .add_enabled(
                                !busy,
                                egui::Checkbox::new(
                                    &mut is_selected,
                                    render_downloads_template(
                                        downloads_text(language, "downloads_review_file_row"),
                                        &[
                                            ("name", &file.name),
                                            ("kind", kind_label(language, file.kind)),
                                            ("size", &size_mib),
                                        ],
                                    ),
                                ),
                            )
                            .changed()
                        {
                            if is_selected {
                                selected.insert(file.id.clone());
                            } else {
                                selected.remove(&file.id);
                            }
                            confirmation.clear();
                            *confirmed = false;
                        }
                        if ui
                            .add_enabled(
                                !busy,
                                egui::Button::new(downloads_text(
                                    language,
                                    "downloads_review_show_location",
                                )),
                            )
                            .clicked()
                        {
                            reveal = Some(file.id.clone());
                        }
                    });
                }
            },
        );
        if let Some(id) = reveal {
            return ReviewAction::Reveal(id);
        }
        if visible_count < files.len()
            && ui
                .add_enabled(
                    !busy,
                    egui::Button::new(downloads_text(language, "downloads_review_show_next")),
                )
                .clicked()
        {
            filters.shown = filters.shown.saturating_add(PAGE_SIZE);
        }
    }

    if !selected.is_empty() {
        ui.separator();
        if ui
            .add_enabled(
                !busy,
                egui::Button::new(downloads_text(language, "downloads_review_clear_selection")),
            )
            .clicked()
        {
            selected.clear();
            confirmation.clear();
            *confirmed = false;
        }
        ui.colored_label(
            app_material::warning(),
            downloads_text(language, "downloads_review_recycle_warning"),
        );
        ui.add_enabled_ui(!busy, |ui| {
            ui.checkbox(
                confirmed,
                downloads_text(language, "downloads_review_confirmation_check"),
            );
        });
        let mut trash_clicked = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(render_downloads_template(
                downloads_text(language, "downloads_review_confirmation_phrase"),
                &[("phrase", DOWNLOADS_TRASH_CONFIRMATION)],
            ));
            ui.add_enabled(
                !busy,
                egui::TextEdit::singleline(confirmation).desired_width(250.0),
            );
            if ui
                .add_enabled(
                    !busy && *confirmed && confirmation.as_str() == DOWNLOADS_TRASH_CONFIRMATION,
                    egui::Button::new(downloads_text(language, "downloads_review_move_to_bin")),
                )
                .clicked()
            {
                trash_clicked = true;
            }
        });
        if trash_clicked {
            return ReviewAction::Trash;
        }
    }

    if let Some(result) = trash_result {
        ui.separator();
        let moved = result.trashed_ids.len().to_string();
        let skipped = result.skipped_ids.len().to_string();
        ui.label(render_downloads_template(
            downloads_text(language, "downloads_review_trash_result"),
            &[("moved", &moved), ("skipped", &skipped)],
        ));
        if !result.recovery_paths.is_empty() {
            ui.colored_label(
                app_material::warning(),
                downloads_text(language, "downloads_review_recovery_paths"),
            );
            for path in &result.recovery_paths {
                ui.label(RichText::new(path).monospace());
            }
        }
    }

    ReviewAction::None
}

fn filter_downloads<'a>(
    result: &'a DownloadsScanResult,
    filters: &ReviewFilters,
    now_ms: u64,
) -> Vec<&'a DownloadEntry> {
    let query = filters.search.trim().to_lowercase();
    let cutoff = now_ms.saturating_sub(u64::from(filters.age_days).saturating_mul(86_400_000));
    let mut files = result
        .files
        .iter()
        .filter(|file| {
            (query.is_empty() || file.name.to_lowercase().contains(&query))
                && (filters.kind == KindFilter::All || kind_matches(file.kind, filters.kind))
                && (filters.age_days == 0 || file.modified_unix_ms <= cutoff)
        })
        .collect::<Vec<_>>();
    match filters.sort {
        SortOrder::Age => files.sort_by_key(|file| file.modified_unix_ms),
        SortOrder::Name => files.sort_by_cached_key(|file| file.name.to_lowercase()),
        SortOrder::Size => files.sort_by_key(|file| std::cmp::Reverse(file.size)),
    }
    files
}

fn kind_matches(kind: DownloadKind, filter: KindFilter) -> bool {
    matches!(
        (kind, filter),
        (DownloadKind::Installer, KindFilter::Installer)
            | (DownloadKind::Archive, KindFilter::Archive)
            | (DownloadKind::DiskImage, KindFilter::DiskImage)
            | (DownloadKind::Other, KindFilter::Other)
    )
}

fn downloads_text(language: Language, key: &str) -> &'static str {
    crate::language::text(language, key)
}

fn render_downloads_template(template: &str, values: &[(&str, &str)]) -> String {
    let mut output = String::with_capacity(template.len());
    let mut remaining = template;
    while let Some(start) = remaining.find('{') {
        output.push_str(&remaining[..start]);
        let Some(end) = remaining[start + 1..].find('}') else {
            output.push_str(&remaining[start..]);
            return output;
        };
        let key_end = start + 1 + end;
        let key = &remaining[start + 1..key_end];
        if let Some((_, value)) = values.iter().find(|(name, _)| *name == key) {
            output.push_str(value);
        } else {
            output.push_str(&remaining[start..=key_end]);
        }
        remaining = &remaining[key_end + 1..];
    }
    output.push_str(remaining);
    output
}

pub(super) fn localize_downloads_message(language: Language, message: &str) -> String {
    let text = |key| downloads_text(language, key);
    for (original, key) in [
        (
            "下载目录扫描会话无效。",
            "downloads_review_error_invalid_session",
        ),
        (
            "下载文件回收确认短语不匹配。",
            "downloads_review_error_confirmation",
        ),
        (
            "下载文件选择无效。",
            "downloads_review_error_invalid_selection",
        ),
        (
            "下载路径指向重解析点。",
            "downloads_review_error_reparse_path",
        ),
        (
            "下载文件是硬链接或文件身份不可用。",
            "downloads_review_error_hardlink_identity",
        ),
        (
            "下载目录审查状态锁已损坏。",
            "downloads_review_error_state_lock",
        ),
        (
            "下载目录审查正忙，请稍后重试。",
            "downloads_review_error_busy",
        ),
        (
            "下载目录在扫描期间发生变化，请重新扫描。",
            "downloads_review_error_directory_changed",
        ),
        (
            "下载扫描已过期，请重新扫描。",
            "downloads_review_error_scan_expired",
        ),
        ("下载文件名无效。", "downloads_review_error_invalid_name"),
        (
            "所选下载文件已不在当前扫描结果中。",
            "downloads_review_error_not_in_scan",
        ),
        (
            "下载文件已发生变化，请重新扫描。",
            "downloads_review_error_file_changed",
        ),
        (
            "下载目录已在 Kudu 设置中排除。",
            "downloads_review_error_excluded",
        ),
        (
            "下载目录扫描已取消。",
            "downloads_review_error_scan_cancelled",
        ),
        (
            "Kudu 设置 cleaner.skipRecentMinutes 必须是有限数字。",
            "downloads_review_error_recent_minutes",
        ),
        (
            "Kudu 设置文件不是受支持的普通文件或超过 1 MiB。",
            "downloads_review_error_settings_file",
        ),
        (
            "Kudu 设置文件超过 1 MiB。",
            "downloads_review_error_settings_size",
        ),
        (
            "Kudu 设置 JSON 顶层必须是对象。",
            "downloads_review_error_settings_root",
        ),
        (
            "Kudu 设置 JSON 的 settings 字段必须是对象。",
            "downloads_review_error_settings_object",
        ),
        (
            "Kudu 设置 exclusions 必须是字符串数组。",
            "downloads_review_error_exclusions_array",
        ),
        (
            "Kudu 设置 exclusions 包含非字符串项目。",
            "downloads_review_error_exclusions_item",
        ),
        (
            "Kudu 设置 exclusions 包含空路径。",
            "downloads_review_error_exclusions_empty",
        ),
        (
            "Kudu 设置 showNotificationOnComplete 必须是布尔值。",
            "downloads_review_error_notification_setting",
        ),
        (
            "Kudu 设置 cleaner 字段必须是对象。",
            "downloads_review_error_cleaner_object",
        ),
        (
            "Kudu 设置 cleaner.closeBrowsersBeforeClean 必须是布尔值。",
            "downloads_review_error_close_browsers_setting",
        ),
        (
            "Kudu 下载目录审查目前仅支持 Windows。",
            "downloads_review_error_windows_only",
        ),
        (
            "Windows 下载目录不是普通目录。",
            "downloads_review_error_downloads_folder_type",
        ),
        (
            "Windows 回收站操作结束，但暂存文件仍存在。",
            "downloads_review_error_staged_file_remains",
        ),
        (
            "Windows 回收站操作未完成。",
            "downloads_review_error_recycle_incomplete",
        ),
        ("下载文件目录无效。", "downloads_review_error_file_parent"),
        (
            "Downloads scan cancelled.",
            "downloads_review_notice_scan_cancelled",
        ),
        (
            "Opened the selected file location.",
            "downloads_review_notice_location_opened",
        ),
        (
            "The Downloads scan worker exited unexpectedly.",
            "downloads_review_error_scan_worker",
        ),
        (
            "The recycle worker exited unexpectedly.",
            "downloads_review_error_recycle_worker",
        ),
        (
            "The reveal worker exited unexpectedly.",
            "downloads_review_error_reveal_worker",
        ),
        (
            "The Downloads review worker exited unexpectedly.",
            "downloads_review_error_review_worker",
        ),
    ] {
        if message == original {
            return text(key).to_owned();
        }
    }

    for (prefix, key) in [
        (
            "打开文件身份句柄失败：",
            "downloads_review_error_open_identity",
        ),
        ("读取文件身份失败：", "downloads_review_error_read_identity"),
        ("读取下载目录失败：", "downloads_review_error_read_folder"),
        (
            "Kudu 设置 JSON 无效：",
            "downloads_review_error_invalid_settings_json",
        ),
        (
            "读取 Kudu 设置状态失败：",
            "downloads_review_error_read_settings_state",
        ),
        (
            "读取 Kudu 设置失败：",
            "downloads_review_error_read_settings",
        ),
        (
            "无法读取 Windows 下载目录：",
            "downloads_review_error_read_windows_folder",
        ),
        ("解析下载目录失败：", "downloads_review_error_parse_folder"),
        (
            "创建下载恢复暂存目录失败：",
            "downloads_review_error_create_recovery",
        ),
        (
            "检查回收站暂存文件失败：",
            "downloads_review_error_check_staged",
        ),
    ] {
        if let Some(detail) = message.strip_prefix(prefix) {
            return render_downloads_template(text(key), &[("detail", detail)]);
        }
    }
    if let Some(status) = message
        .strip_prefix("Windows 回收站操作失败（")
        .and_then(|value| value.strip_suffix("）。"))
    {
        return render_downloads_template(
            text("downloads_review_error_recycle_status"),
            &[("status", status)],
        );
    }
    if let Some(status) = message
        .strip_prefix("无法打开下载文件位置（ShellExecuteW ")
        .and_then(|value| value.strip_suffix("）。"))
    {
        return render_downloads_template(
            text("downloads_review_error_shell_execute"),
            &[("status", status)],
        );
    }
    message.to_owned()
}

fn localize_downloads_history_action(language: Language, action: &str) -> String {
    let key = match action {
        "Downloads Review Scan" => "downloads_review_history_action_scan",
        "Recycle Selected Downloads" => "downloads_review_history_action_recycle",
        "Reveal Download Location" => "downloads_review_history_action_reveal",
        "Downloads Review" => "downloads_review_history_action_review",
        _ => return action.to_owned(),
    };
    downloads_text(language, key).to_owned()
}

fn localize_downloads_history_detail(language: Language, action: &str, detail: &str) -> String {
    let text = |key| downloads_text(language, key);
    if action == "Downloads Review Scan" {
        if detail == "Scan cancelled." {
            return text("downloads_review_history_scan_cancelled").to_owned();
        }
        if detail == "Scan failed; see the page for details." {
            return text("downloads_review_history_scan_failed").to_owned();
        }
        if let Some(details) = detail.strip_prefix("Found ") {
            if let Some((files, rest)) = details.split_once(" candidates; skipped ") {
                let (skipped, limited) =
                    if let Some(rest) = rest.strip_suffix("; scan limit reached.") {
                        (
                            rest.strip_suffix(" entries").unwrap_or(rest),
                            text("downloads_review_history_limit_suffix"),
                        )
                    } else {
                        (rest.strip_suffix(" entries.").unwrap_or(rest), "")
                    };
                return render_downloads_template(
                    text("downloads_review_history_scan_result"),
                    &[("files", files), ("skipped", skipped), ("limit", limited)],
                );
            }
        }
    }
    if action == "Recycle Selected Downloads" {
        if detail == "Recycle operation failed; see the page for details." {
            return text("downloads_review_history_recycle_failed").to_owned();
        }
        if let Some(values) = detail.strip_prefix("Moved ") {
            if let Some((moved, rest)) = values.split_once(" items to the Recycle Bin; skipped ") {
                if let Some((skipped, recovery)) = rest.split_once("; ") {
                    let recovery = recovery
                        .strip_suffix(" recovery item(s) need review.")
                        .unwrap_or(recovery);
                    return render_downloads_template(
                        text("downloads_review_history_recycle_result"),
                        &[
                            ("moved", moved),
                            ("skipped", skipped),
                            ("recovery", recovery),
                        ],
                    );
                }
            }
        }
    }
    match detail {
        "Opened a file location." => text("downloads_review_history_location_opened").to_owned(),
        "Could not open the selected location; see the page for details." => {
            text("downloads_review_history_location_failed").to_owned()
        }
        "Operation worker exited unexpectedly." => {
            text("downloads_review_history_worker_stopped").to_owned()
        }
        _ => detail.to_owned(),
    }
}

fn kind_filter_label(language: Language, filter: KindFilter) -> &'static str {
    match filter {
        KindFilter::All => downloads_text(language, "downloads_review_kind_all"),
        KindFilter::Installer => downloads_text(language, "downloads_review_kind_installers"),
        KindFilter::Archive => downloads_text(language, "downloads_review_kind_archives"),
        KindFilter::DiskImage => downloads_text(language, "downloads_review_kind_disk_images"),
        KindFilter::Other => downloads_text(language, "downloads_review_kind_other"),
    }
}

fn kind_label(language: Language, kind: DownloadKind) -> &'static str {
    match kind {
        DownloadKind::Installer => downloads_text(language, "downloads_review_kind_installer"),
        DownloadKind::Archive => downloads_text(language, "downloads_review_kind_archive"),
        DownloadKind::DiskImage => downloads_text(language, "downloads_review_kind_disk_image"),
        DownloadKind::Other => downloads_text(language, "downloads_review_kind_other"),
    }
}

fn age_filter_label(language: Language, days: u32) -> &'static str {
    match days {
        0 => downloads_text(language, "downloads_review_age_any"),
        30 => downloads_text(language, "downloads_review_age_30"),
        90 => downloads_text(language, "downloads_review_age_90"),
        180 => downloads_text(language, "downloads_review_age_180"),
        _ => downloads_text(language, "downloads_review_age_365"),
    }
}

fn sort_order_label(language: Language, order: SortOrder) -> &'static str {
    match order {
        SortOrder::Age => downloads_text(language, "downloads_review_sort_oldest"),
        SortOrder::Name => downloads_text(language, "downloads_review_sort_name"),
        SortOrder::Size => downloads_text(language, "downloads_review_sort_largest"),
    }
}

fn current_time_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}
