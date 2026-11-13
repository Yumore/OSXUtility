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

    pub(super) fn take_history_events(&mut self) -> Vec<DownloadsReviewHistoryEvent> {
        std::mem::take(&mut self.history_events)
    }

    /// Renders the standalone page while preserving this panel's scan and review state.
    pub(super) fn render(&mut self, ui: &mut egui::Ui, theme: ThemeMode, host_busy: bool) {
        if !self.entry_refresh_started && !host_busy {
            self.entry_refresh_started = true;
            self.start_scan();
        }
        self.show_contents(ui, theme, host_busy);
    }

    fn show_contents(&mut self, ui: &mut egui::Ui, theme: ThemeMode, host_busy: bool) {
        self.render_header(ui, theme);
        self.render_toolbar(ui, theme, host_busy);
        self.render_feedback(ui, theme);
        self.render_activity(ui, theme);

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
                self.render_empty_state(ui, theme);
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

    fn render_header(&self, ui: &mut egui::Ui, theme: ThemeMode) {
        crate::material_card(ui, theme, |ui| {
            ui.label("Review regular files in the configured Downloads folder. Filter and select files before moving them to the Windows Recycle Bin.");
            ui.add_space(6.0);
            ui.strong(RichText::new("Safety scope").color(app_material::primary()));
            ui.label("Only top-level files are scanned. Incomplete downloads, directories, reparse points, and hard links are skipped. Before recycling, the provider rechecks the scan session and file identity, stages each file in the Downloads folder, then sends it to the Recycle Bin.");
        });
    }

    fn render_toolbar(&mut self, ui: &mut egui::Ui, theme: ThemeMode, host_busy: bool) {
        crate::material_card(ui, theme, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.is_busy() && !host_busy,
                        egui::Button::new("Scan downloads"),
                    )
                    .clicked()
                {
                    self.start_scan();
                }
                if self.active_operation == Some(ActiveOperation::Scan)
                    && ui.button("Stop scan").clicked()
                {
                    self.cancellation.cancel();
                    self.notice = None;
                }
            });
        });
    }

    fn render_feedback(&mut self, ui: &mut egui::Ui, theme: ThemeMode) {
        if let Some(error) = self.error.clone() {
            crate::material_card(ui, theme, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(app_material::error(), error);
                    if ui.small_button("Dismiss").clicked() {
                        self.error = None;
                    }
                });
            });
        }
        if let Some(notice) = &self.notice {
            crate::material_card(ui, theme, |ui| {
                ui.label(RichText::new(notice).color(app_material::text_secondary()));
            });
        }
    }

    fn render_activity(&self, ui: &mut egui::Ui, theme: ThemeMode) {
        let message = match self.active_operation {
            Some(ActiveOperation::Scan) => Some("Scanning the configured Downloads folder…"),
            Some(ActiveOperation::Trash) => Some("Rechecking and moving selected files…"),
            Some(ActiveOperation::Reveal) => Some("Opening the selected file location…"),
            None => None,
        };
        if let Some(message) = message {
            crate::material_card(ui, theme, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(message);
                });
            });
        }
    }

    fn render_empty_state(&self, ui: &mut egui::Ui, theme: ThemeMode) {
        crate::material_card(ui, theme, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(22.0);
                ui.label(RichText::new("⇩").size(36.0).color(app_material::primary()));
                ui.heading("Review your Downloads folder");
                ui.label("Scan to filter files by name, type, and age.");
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
        busy,
    } = state;

    ui.label(format!("Downloads folder: {}", result.directory));
    if result.limited {
        ui.colored_label(
            app_material::warning(),
            "The scan reached its limit of 10,000 entries or 30 seconds. Only scanned top-level files are shown.",
        );
    }

    let mut filters_changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.label("Search");
        filters_changed |= ui
            .add_enabled(
                !busy,
                egui::TextEdit::singleline(&mut filters.search)
                    .desired_width(180.0)
                    .hint_text("File name"),
            )
            .changed();
        ui.add_enabled_ui(!busy, |ui| {
            egui::ComboBox::from_id_salt("downloads_review_kind")
                .width(140.0)
                .selected_text(kind_filter_label(filters.kind))
                .show_ui(ui, |ui| {
                    for filter in [
                        KindFilter::All,
                        KindFilter::Installer,
                        KindFilter::Archive,
                        KindFilter::DiskImage,
                        KindFilter::Other,
                    ] {
                        filters_changed |= ui
                            .selectable_value(&mut filters.kind, filter, kind_filter_label(filter))
                            .changed();
                    }
                });
        });
        ui.add_enabled_ui(!busy, |ui| {
            egui::ComboBox::from_id_salt("downloads_review_age")
                .width(150.0)
                .selected_text(age_filter_label(filters.age_days))
                .show_ui(ui, |ui| {
                    for (days, label) in [
                        (0, "Any age"),
                        (30, "Over 30 days"),
                        (90, "Over 90 days"),
                        (180, "Over 180 days"),
                        (365, "Over 365 days"),
                    ] {
                        filters_changed |= ui
                            .selectable_value(&mut filters.age_days, days, label)
                            .changed();
                    }
                });
        });
        ui.add_enabled_ui(!busy, |ui| {
            egui::ComboBox::from_id_salt("downloads_review_sort")
                .width(140.0)
                .selected_text(sort_order_label(filters.sort))
                .show_ui(ui, |ui| {
                    for order in [SortOrder::Size, SortOrder::Age, SortOrder::Name] {
                        filters_changed |= ui
                            .selectable_value(&mut filters.sort, order, sort_order_label(order))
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
        ui.label(format!(
            "{} of {} files match · {} selected ({}) · {} skipped",
            files.len(),
            result.files.len(),
            selected.len(),
            format_bytes(selected_size),
            result.skipped
        ));
        if ui
            .add_enabled(
                !busy && !files.is_empty(),
                egui::Button::new("Select all matching"),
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
            "No regular files are available to review."
        } else {
            "No files match. Adjust the search or filters and try again."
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
                        if ui
                            .add_enabled(
                                !busy,
                                egui::Checkbox::new(
                                    &mut is_selected,
                                    format!(
                                        "{} · {} · {:.2} MB",
                                        file.name,
                                        kind_label(file.kind),
                                        file.size as f64 / 1_048_576.0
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
                            .add_enabled(!busy, egui::Button::new("Show location"))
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
                .add_enabled(!busy, egui::Button::new("Show next 50"))
                .clicked()
        {
            filters.shown = filters.shown.saturating_add(PAGE_SIZE);
        }
    }

    if !selected.is_empty() {
        ui.separator();
        if ui
            .add_enabled(!busy, egui::Button::new("Clear selection"))
            .clicked()
        {
            selected.clear();
            confirmation.clear();
            *confirmed = false;
        }
        ui.colored_label(
            app_material::warning(),
            "Selected files will move to the Windows Recycle Bin and can be restored there. If recycling fails, the provider attempts to restore the original file name and reports any staged file that needs manual review.",
        );
        ui.add_enabled_ui(!busy, |ui| {
            ui.checkbox(
                confirmed,
                "I confirm moving the selected downloads to the Recycle Bin",
            );
        });
        let mut trash_clicked = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("Type {DOWNLOADS_TRASH_CONFIRMATION}"));
            ui.add_enabled(
                !busy,
                egui::TextEdit::singleline(confirmation).desired_width(250.0),
            );
            if ui
                .add_enabled(
                    !busy && *confirmed && confirmation.as_str() == DOWNLOADS_TRASH_CONFIRMATION,
                    egui::Button::new("Move to Recycle Bin"),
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
        ui.label(format!(
            "Recycle Bin result: {} moved; {} skipped.",
            result.trashed_ids.len(),
            result.skipped_ids.len()
        ));
        if !result.recovery_paths.is_empty() {
            ui.colored_label(
                app_material::warning(),
                "These staged files need manual review or recovery:",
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

fn kind_filter_label(filter: KindFilter) -> &'static str {
    match filter {
        KindFilter::All => "All types",
        KindFilter::Installer => "Installers",
        KindFilter::Archive => "Archives",
        KindFilter::DiskImage => "Disk images",
        KindFilter::Other => "Other",
    }
}

fn kind_label(kind: DownloadKind) -> &'static str {
    match kind {
        DownloadKind::Installer => "Installer",
        DownloadKind::Archive => "Archive",
        DownloadKind::DiskImage => "Disk image",
        DownloadKind::Other => "Other",
    }
}

fn age_filter_label(days: u32) -> &'static str {
    match days {
        0 => "Any age",
        30 => "Over 30 days",
        90 => "Over 90 days",
        180 => "Over 180 days",
        _ => "Over 365 days",
    }
}

fn sort_order_label(order: SortOrder) -> &'static str {
    match order {
        SortOrder::Age => "Oldest first",
        SortOrder::Name => "Name",
        SortOrder::Size => "Largest first",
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
