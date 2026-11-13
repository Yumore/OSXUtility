use app_core::cancellation::CancellationToken;
use app_core::kudu_debloater::{
    KuduBloatwareCandidate, KuduBloatwareProgress, KuduBloatwareProgressStatus,
    KuduBloatwareRemovalRequest, KuduDebloaterProvider, MAX_SELECTED_PACKAGES,
    REMOVE_CONFIRMATION_PHRASE, REMOVE_PROVISIONED_CONFIRMATION_PHRASE,
};
use app_core::kudu_history::{
    HistoryCategory, HistoryEntryType, KuduHistoryProvider, ScanHistoryEntry,
};
use app_core::win11_debloat::{Win11DebloatAppRemovalResult, Win11DebloatAppRemovalStatus};
use eframe::egui;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

enum WorkerMessage {
    ScanFinished(Result<Vec<KuduBloatwareCandidate>, String>),
    Progress(KuduBloatwareProgress),
    RemoveFinished {
        result: Result<Vec<Win11DebloatAppRemovalResult>, String>,
        history_result: Option<Result<(), String>>,
        selected_count: usize,
        provisioned_requested: bool,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Operation {
    Scanning,
    Removing,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum CategoryFilter {
    #[default]
    All,
    Microsoft,
    Oem,
    Gaming,
    Media,
    Communication,
    Utility,
}

impl CategoryFilter {
    const ALL: [Self; 7] = [
        Self::All,
        Self::Microsoft,
        Self::Oem,
        Self::Gaming,
        Self::Media,
        Self::Communication,
        Self::Utility,
    ];

    fn category(self) -> Option<&'static str> {
        match self {
            Self::All => None,
            Self::Microsoft => Some("microsoft"),
            Self::Oem => Some("oem"),
            Self::Gaming => Some("gaming"),
            Self::Media => Some("media"),
            Self::Communication => Some("communication"),
            Self::Utility => Some("utility"),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Microsoft => "Microsoft",
            Self::Oem => "OEM",
            Self::Gaming => "Gaming",
            Self::Media => "Media",
            Self::Communication => "Communication",
            Self::Utility => "Utilities",
        }
    }
}

pub(super) struct KuduDebloaterPanel {
    provider: Arc<dyn KuduDebloaterProvider>,
    history: Arc<dyn KuduHistoryProvider>,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    operation: Option<Operation>,
    candidates: Vec<KuduBloatwareCandidate>,
    selected: BTreeSet<String>,
    filter: CategoryFilter,
    search: String,
    progress: Option<KuduBloatwareProgress>,
    results: Vec<Win11DebloatAppRemovalResult>,
    error: Option<String>,
    notice: Option<(bool, String)>,
    has_scanned: bool,
    pending_scan: bool,
    confirmation_open: bool,
    confirm_checked: bool,
    confirmation_phrase: String,
    remove_provisioned: bool,
    provisioned_confirmation_phrase: String,
    cancellation: CancellationToken,
    history_events: Vec<(String, String, String)>,
}

impl KuduDebloaterPanel {
    pub(super) fn new(
        provider: Arc<dyn KuduDebloaterProvider>,
        history: Arc<dyn KuduHistoryProvider>,
    ) -> Self {
        Self {
            provider,
            history,
            receiver: None,
            operation: None,
            candidates: Vec::new(),
            selected: BTreeSet::new(),
            filter: CategoryFilter::All,
            search: String::new(),
            progress: None,
            results: Vec::new(),
            error: None,
            notice: None,
            has_scanned: false,
            pending_scan: false,
            confirmation_open: false,
            confirm_checked: false,
            confirmation_phrase: String::new(),
            remove_provisioned: false,
            provisioned_confirmation_phrase: String::new(),
            cancellation: CancellationToken::default(),
            history_events: Vec::new(),
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.operation.is_some()
    }

    pub(super) fn refresh_on_entry(&mut self) {
        if self.operation.is_none() && !self.confirmation_open {
            self.pending_scan = true;
        }
    }

    pub(super) fn take_history_event(&mut self) -> Option<(String, String, String)> {
        if self.history_events.is_empty() {
            None
        } else {
            Some(self.history_events.remove(0))
        }
    }

    pub(super) fn poll(&mut self, context: &egui::Context, other_operations_busy: bool) {
        let mut messages = Vec::new();
        let mut disconnected = false;
        if let Some(receiver) = &self.receiver {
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
        }

        let mut finished = false;
        for message in messages {
            match message {
                WorkerMessage::ScanFinished(result) => {
                    finished = true;
                    self.operation = None;
                    self.progress = None;
                    self.has_scanned = true;
                    self.selected.clear();
                    match result {
                        Ok(candidates) => {
                            self.candidates = candidates;
                            self.error = None;
                        }
                        Err(error) => {
                            self.candidates.clear();
                            self.error = Some(error);
                        }
                    }
                }
                WorkerMessage::Progress(progress) => self.progress = Some(progress),
                WorkerMessage::RemoveFinished {
                    result,
                    history_result,
                    selected_count,
                    provisioned_requested,
                } => {
                    finished = true;
                    self.operation = None;
                    self.cancellation = CancellationToken::default();
                    self.remove_provisioned = false;
                    self.provisioned_confirmation_phrase.clear();
                    self.confirmation_open = false;
                    self.confirm_checked = false;
                    self.confirmation_phrase.clear();
                    self.progress = None;
                    match result {
                        Ok(results) => {
                            let removed = results
                                .iter()
                                .filter(|item| item.status == Win11DebloatAppRemovalStatus::Removed)
                                .count();
                            let failed = results
                                .iter()
                                .filter(|item| {
                                    matches!(
                                        item.status,
                                        Win11DebloatAppRemovalStatus::Failed
                                            | Win11DebloatAppRemovalStatus::Cancelled
                                    )
                                })
                                .count();
                            let history_failed = matches!(&history_result, Some(Err(_)));
                            self.notice = Some((
                                failed > 0 || history_failed,
                                format!(
                                    "Removal finished: {removed} removed, {failed} failed or cancelled out of {selected_count} selected.{}{}",
                                    if provisioned_requested {
                                        " Provisioned package removal was requested."
                                    } else {
                                        ""
                                    },
                                    if history_failed {
                                        " Kudu history could not be saved."
                                    } else {
                                        ""
                                    }
                                ),
                            ));
                            if let Some(Err(error)) = history_result {
                                self.error = Some(format!(
                                    "Removal completed, but Kudu history could not be saved: {error}"
                                ));
                            }
                            self.results = results;
                            self.selected.clear();
                            self.pending_scan = true;
                            self.history_events.push((
                                if failed > 0 {
                                    "Kudu Debloater removal completed with issues"
                                } else {
                                    "Kudu Debloater apps removed"
                                }
                                .to_owned(),
                                "Windows apps".to_owned(),
                                format!(
                                    "{removed} of {selected_count} selected apps removed; {failed} failed or cancelled; provisioned package removal requested: {}.",
                                    if provisioned_requested { "yes" } else { "no" }
                                ),
                            ));
                        }
                        Err(error) => {
                            self.error = Some(error.clone());
                            self.notice = Some((true, "Kudu Debloater removal failed.".to_owned()));
                            self.history_events.push((
                                "Kudu Debloater removal failed".to_owned(),
                                "Windows apps".to_owned(),
                                "The confirmed app removal did not complete.".to_owned(),
                            ));
                        }
                    }
                }
            }
        }

        if finished {
            self.receiver = None;
        }
        if disconnected {
            self.receiver = None;
            if self.operation.take().is_some() {
                self.progress = None;
                self.cancellation = CancellationToken::default();
                self.confirmation_open = false;
                self.notice = Some((
                    true,
                    "The Debloater worker stopped before returning a result.".to_owned(),
                ));
                self.history_events.push((
                    "Kudu Debloater stopped unexpectedly".to_owned(),
                    "Windows apps".to_owned(),
                    "The background worker ended without a result.".to_owned(),
                ));
            }
        }

        if self.pending_scan && !other_operations_busy && !self.busy() {
            self.pending_scan = false;
            self.start_scan();
        }
        if self.busy() || self.pending_scan {
            context.request_repaint_after(Duration::from_millis(150));
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        other_operations_busy: bool,
    ) {
        let host_busy = other_operations_busy || self.busy();
        egui::ScrollArea::vertical()
            .id_salt("unified_kudu_debloater_page")
            .show(ui, |ui| {
                crate::material_card(ui, theme, |ui| {
                    ui.heading("Kudu Debloater");
                    ui.label(
                        "Review fixed-catalog AppX packages installed for the current user. Removal cannot be undone here.",
                    );
                    ui.colored_label(
                        app_material::warning(),
                        "The default action affects only the current user. Provisioned package removal changes what future users receive and needs a separate confirmation.",
                    );

                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                !host_busy && !self.confirmation_open,
                                egui::Button::new("Refresh app list"),
                            )
                            .clicked()
                        {
                            self.results.clear();
                            self.notice = None;
                            self.pending_scan = true;
                        }
                        if self.operation == Some(Operation::Removing)
                            && ui.button("Stop later removals").clicked()
                        {
                            self.cancellation.cancel();
                        }
                        ui.label(format!(
                            "{} candidates · {} selected / {} maximum",
                            self.candidates.len(),
                            self.selected.len(),
                            MAX_SELECTED_PACKAGES
                        ));
                    });

                    if other_operations_busy && !self.busy() {
                        ui.colored_label(
                            app_material::warning(),
                            "Another Windows maintenance or Security task is running. Debloater work is queued until it finishes.",
                        );
                    }
                    if let Some((warning, notice)) = &self.notice {
                        ui.colored_label(
                            if *warning {
                                app_material::warning()
                            } else {
                                app_material::success()
                            },
                            notice,
                        );
                    }
                    if let Some(error) = &self.error {
                        ui.colored_label(app_material::error(), error);
                    }
                    self.render_progress(ui);
                    self.render_results(ui, theme);

                    if self.operation == Some(Operation::Scanning) || self.pending_scan {
                        crate::loading(ui, "Loading installed Windows apps...");
                    } else if !self.has_scanned {
                        ui.label("Open this page or refresh the app list to scan.");
                    }

                    if self.has_scanned {
                        self.render_candidate_list(ui, host_busy);
                    }
                });
            });
        self.render_confirmation(ui.ctx(), theme, host_busy);
    }

    fn render_progress(&self, ui: &mut egui::Ui) {
        let Some(progress) = &self.progress else {
            return;
        };
        let fraction = if progress.total == 0 {
            0.0
        } else {
            (progress.current as f32 / progress.total as f32).clamp(0.0, 1.0)
        };
        ui.add(
            egui::ProgressBar::new(fraction)
                .show_percentage()
                .text(format!(
                    "{} · {} / {} · {}",
                    progress_status_label(progress.status),
                    progress.current,
                    progress.total,
                    progress.package_name
                )),
        );
    }

    fn render_candidate_list(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        let visible = self.visible_candidates();
        let category_counts =
            self.candidates
                .iter()
                .fold(BTreeMap::<&str, usize>::new(), |mut counts, candidate| {
                    *counts.entry(candidate.category.as_str()).or_default() += 1;
                    counts
                });

        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Search app, package, publisher, or description")
                    .desired_width(300.0),
            );
            for filter in CategoryFilter::ALL {
                let count = filter
                    .category()
                    .and_then(|category| category_counts.get(category).copied())
                    .unwrap_or_else(|| {
                        if filter == CategoryFilter::All {
                            self.candidates.len()
                        } else {
                            0
                        }
                    });
                if filter != CategoryFilter::All && count == 0 {
                    continue;
                }
                ui.selectable_value(
                    &mut self.filter,
                    filter,
                    format!("{} ({count})", filter.label()),
                );
            }
        });

        ui.horizontal_wrapped(|ui| {
            ui.label(format!("{} apps match", visible.len()));
            let can_select = !host_busy && !self.confirmation_open;
            if ui
                .add_enabled(
                    can_select && !visible.is_empty(),
                    egui::Button::new("Select visible"),
                )
                .clicked()
            {
                for candidate in &visible {
                    if self.selected.len() >= MAX_SELECTED_PACKAGES {
                        break;
                    }
                    self.selected.insert(candidate.package_name.clone());
                }
            }
            if ui
                .add_enabled(
                    can_select && !self.selected.is_empty(),
                    egui::Button::new("Clear selection"),
                )
                .clicked()
            {
                self.selected.clear();
            }
            if self.selected.len() == MAX_SELECTED_PACKAGES {
                ui.colored_label(
                    app_material::warning(),
                    "The provider accepts at most 112 packages per removal.",
                );
            }
        });

        if visible.is_empty() {
            if self.operation.is_none() && !self.pending_scan && self.error.is_none() {
                if self.candidates.is_empty() {
                    ui.label("No removable catalog apps were found for the current user.");
                } else {
                    ui.label("No apps match these filters.");
                }
            }
        } else {
            let selection = &mut self.selected;
            let allow_selection = !host_busy && !self.confirmation_open;
            egui::ScrollArea::vertical()
                .id_salt("unified_kudu_debloater_candidates")
                .max_height(480.0)
                .show_rows(ui, 76.0, visible.len(), |ui, row_range| {
                    for index in row_range {
                        let candidate = &visible[index];
                        let selected = selection.contains(&candidate.package_name);
                        let can_select = allow_selection
                            && (selected || selection.len() < MAX_SELECTED_PACKAGES);
                        ui.horizontal(|ui| {
                            let mut checked = selected;
                            if ui
                                .add_enabled_ui(can_select, |ui| ui.checkbox(&mut checked, ""))
                                .inner
                                .changed()
                            {
                                if checked {
                                    selection.insert(candidate.package_name.clone());
                                } else {
                                    selection.remove(&candidate.package_name);
                                }
                            }
                            ui.vertical(|ui| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.strong(&candidate.name);
                                    ui.colored_label(
                                        app_material::primary(),
                                        filter_label(&candidate.category),
                                    );
                                    ui.label(egui::RichText::new(&candidate.publisher).weak());
                                });
                                ui.label(
                                    egui::RichText::new(&candidate.description).small().weak(),
                                );
                                ui.monospace(
                                    egui::RichText::new(&candidate.package_name).small().weak(),
                                );
                            });
                        });
                        ui.separator();
                    }
                });
        }

        if !self.selected.is_empty() {
            ui.horizontal(|ui| {
                ui.label(format!(
                    "{} selected of {} maximum",
                    self.selected.len(),
                    MAX_SELECTED_PACKAGES
                ));
                if ui
                    .add_enabled(
                        !host_busy
                            && !self.confirmation_open
                            && self.selected.len() <= MAX_SELECTED_PACKAGES,
                        egui::Button::new("Review removal…"),
                    )
                    .clicked()
                {
                    self.confirm_checked = false;
                    self.confirmation_phrase.clear();
                    self.remove_provisioned = false;
                    self.provisioned_confirmation_phrase.clear();
                    self.confirmation_open = true;
                }
            });
        }
    }

    fn visible_candidates(&self) -> Vec<KuduBloatwareCandidate> {
        let query = self.search.trim().to_lowercase();
        self.candidates
            .iter()
            .filter(|candidate| {
                self.filter
                    .category()
                    .map_or(true, |category| candidate.category == category)
            })
            .filter(|candidate| {
                query.is_empty()
                    || candidate.name.to_lowercase().contains(&query)
                    || candidate.package_name.to_lowercase().contains(&query)
                    || candidate.publisher.to_lowercase().contains(&query)
                    || candidate.description.to_lowercase().contains(&query)
            })
            .cloned()
            .collect()
    }

    fn render_results(&self, ui: &mut egui::Ui, theme: app_material::ThemeMode) {
        if self.results.is_empty() {
            return;
        }
        let removed = self
            .results
            .iter()
            .filter(|result| result.status == Win11DebloatAppRemovalStatus::Removed)
            .count();
        let absent = self
            .results
            .iter()
            .filter(|result| result.status == Win11DebloatAppRemovalStatus::AlreadyAbsent)
            .count();
        let failed = self
            .results
            .iter()
            .filter(|result| {
                matches!(
                    result.status,
                    Win11DebloatAppRemovalStatus::Failed | Win11DebloatAppRemovalStatus::Cancelled
                )
            })
            .count();
        crate::material_card(ui, theme, |ui| {
            ui.heading("Latest removal results");
            ui.label(format!(
                "Removed {removed} · already absent {absent} · failed or cancelled {failed}"
            ));
            egui::CollapsingHeader::new("View each app")
                .default_open(false)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("unified_kudu_debloater_results")
                        .max_height(200.0)
                        .show(ui, |ui| {
                            for result in &self.results {
                                let color = match result.status {
                                    Win11DebloatAppRemovalStatus::Removed
                                    | Win11DebloatAppRemovalStatus::AlreadyAbsent => {
                                        app_material::success()
                                    }
                                    Win11DebloatAppRemovalStatus::Failed => app_material::error(),
                                    Win11DebloatAppRemovalStatus::Cancelled => {
                                        app_material::warning()
                                    }
                                };
                                ui.colored_label(
                                    color,
                                    format!(
                                        "{} · {}: {}",
                                        result.status.as_str(),
                                        result.app_id,
                                        result.message
                                    ),
                                );
                            }
                        });
                });
        });
    }

    fn render_confirmation(
        &mut self,
        context: &egui::Context,
        theme: app_material::ThemeMode,
        host_busy: bool,
    ) {
        if !self.confirmation_open {
            return;
        }
        let mut open = true;
        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new("Confirm app removal")
            .id(egui::Id::new("unified_kudu_debloater_confirmation"))
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                crate::material_card(ui, theme, |ui| {
                    ui.label(format!(
                        "Remove {} selected AppX packages from the current user. This cannot be undone here.",
                        self.selected.len()
                    ));
                    ui.label("Windows image provisioning stays unchanged unless you authorize it separately.");
                    egui::ScrollArea::vertical()
                        .max_height(220.0)
                        .show(ui, |ui| {
                            for candidate in self.candidates.iter().filter(|candidate| {
                                self.selected.contains(&candidate.package_name)
                            }) {
                                ui.label(format!(
                                    "{} · {} · {}",
                                    candidate.name,
                                    candidate.publisher,
                                    candidate.package_name
                                ));
                            }
                        });
                    ui.add_space(8.0);
                    ui.checkbox(
                        &mut self.confirm_checked,
                        "I reviewed the selected apps and understand the consequences",
                    );
                    ui.label(format!("Type {REMOVE_CONFIRMATION_PHRASE} to continue:"));
                    ui.text_edit_singleline(&mut self.confirmation_phrase);
                    ui.separator();
                    ui.checkbox(
                        &mut self.remove_provisioned,
                        "Also remove these apps from the Windows image",
                    );
                    if self.remove_provisioned {
                        ui.colored_label(
                            app_material::error(),
                            "This affects future users. DISM may take a long time; stopping does not safely interrupt the current step.",
                        );
                        ui.label(format!(
                            "Type {REMOVE_PROVISIONED_CONFIRMATION_PHRASE} to authorize this separately:"
                        ));
                        ui.text_edit_singleline(&mut self.provisioned_confirmation_phrase);
                    } else {
                        self.provisioned_confirmation_phrase.clear();
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                        let authorized = !host_busy
                            && validate_confirmation(
                                self.selected.len(),
                                self.confirm_checked,
                                &self.confirmation_phrase,
                                self.remove_provisioned,
                                &self.provisioned_confirmation_phrase,
                            );
                        if ui
                            .add_enabled(authorized, egui::Button::new("Confirm removal"))
                            .clicked()
                        {
                            confirm = true;
                        }
                    });
                });
            });
        if !open || cancel {
            self.confirmation_open = false;
            self.remove_provisioned = false;
            self.confirm_checked = false;
            self.confirmation_phrase.clear();
            self.provisioned_confirmation_phrase.clear();
        } else if confirm {
            self.start_remove(context);
        }
    }

    fn start_scan(&mut self) {
        if self.busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Scanning);
        self.candidates.clear();
        self.selected.clear();
        self.progress = None;
        self.error = None;
        thread::spawn(move || {
            let result = provider.scan();
            let _ = sender.send(WorkerMessage::ScanFinished(result));
        });
    }

    fn start_remove(&mut self, context: &egui::Context) {
        if self.busy()
            || !validate_confirmation(
                self.selected.len(),
                self.confirm_checked,
                &self.confirmation_phrase,
                self.remove_provisioned,
                &self.provisioned_confirmation_phrase,
            )
        {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let history = Arc::clone(&self.history);
        let scanned_candidates = self.candidates.clone();
        let total_items_found = self.candidates.len();
        let package_names = self.selected.iter().cloned().collect::<Vec<_>>();
        let cancellation = self.cancellation.clone();
        let remove_provisioned = self.remove_provisioned;
        let provisioned_phrase = self.provisioned_confirmation_phrase.clone();
        let confirmation_phrase = self.confirmation_phrase.clone();
        let started_at = Instant::now();
        let (sender, receiver) = mpsc::channel();
        let context = context.clone();
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Removing);
        self.progress = None;
        self.results.clear();
        self.error = None;
        self.notice = None;
        self.confirmation_open = false;
        thread::spawn(move || {
            let progress_sender = sender.clone();
            let progress_context = context.clone();
            let request = KuduBloatwareRemovalRequest {
                package_names: package_names.clone(),
                confirmed: true,
                confirmation_phrase,
                remove_provisioned,
                provisioned_confirmation_phrase: provisioned_phrase,
            };
            let result = provider.remove(&request, &cancellation, &move |progress| {
                let _ = progress_sender.send(WorkerMessage::Progress(progress));
                progress_context.request_repaint();
            });
            let history_result = result.as_ref().ok().map(|results| {
                history.record(build_removal_history_entry(
                    &scanned_candidates,
                    &request.package_names,
                    total_items_found,
                    results,
                    started_at.elapsed(),
                ))
            });
            let _ = sender.send(WorkerMessage::RemoveFinished {
                result,
                history_result,
                selected_count: request.package_names.len(),
                provisioned_requested: request.remove_provisioned,
            });
            context.request_repaint();
        });
    }
}

fn build_removal_history_entry(
    candidates: &[KuduBloatwareCandidate],
    selected_names: &[String],
    total_items_found: usize,
    results: &[Win11DebloatAppRemovalResult],
    duration: Duration,
) -> ScanHistoryEntry {
    let selected_names = selected_names
        .iter()
        .map(|name| name.to_ascii_lowercase())
        .collect::<BTreeSet<_>>();
    let mut categories = BTreeMap::<String, (u64, u64)>::new();
    for candidate in candidates
        .iter()
        .filter(|candidate| selected_names.contains(&candidate.package_name.to_ascii_lowercase()))
    {
        let counts = categories
            .entry(history_category_label(&candidate.category).to_owned())
            .or_default();
        counts.0 += 1;
        if results.iter().any(|result| {
            result.app_id.eq_ignore_ascii_case(&candidate.package_name)
                && result.status == Win11DebloatAppRemovalStatus::Removed
        }) {
            counts.1 += 1;
        }
    }
    let removed = results
        .iter()
        .filter(|result| result.status == Win11DebloatAppRemovalStatus::Removed)
        .count() as u64;
    let skipped = results
        .iter()
        .filter(|result| {
            matches!(
                result.status,
                Win11DebloatAppRemovalStatus::AlreadyAbsent
                    | Win11DebloatAppRemovalStatus::Cancelled
                    | Win11DebloatAppRemovalStatus::Failed
            )
        })
        .count() as u64;
    let failed = results
        .iter()
        .filter(|result| {
            result.status == Win11DebloatAppRemovalStatus::Failed
                || result.message.contains("Windows 映像预配包未能全部移除")
        })
        .count() as u64;
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u128::from(u64::MAX)) as u64;

    ScanHistoryEntry {
        id: format!("debloater-{millis}"),
        entry_type: HistoryEntryType::Debloater,
        timestamp: format_unix_timestamp(millis),
        duration: duration.as_millis().min(u128::from(u64::MAX)) as u64,
        total_items_found: total_items_found as u64,
        total_items_cleaned: removed,
        total_items_skipped: skipped,
        total_space_saved: 0,
        categories: categories
            .into_iter()
            .map(|(name, (items_found, items_cleaned))| HistoryCategory {
                name,
                category_type: None,
                items_found,
                items_cleaned,
                space_saved: 0,
            })
            .collect(),
        error_count: failed,
        scheduled: None,
        schedule_name: None,
        cleaned_from: None,
        cleaned_to: None,
    }
}

fn history_category_label(category: &str) -> &'static str {
    match category {
        "microsoft" => "微软",
        "oem" => "OEM",
        "gaming" => "游戏",
        "media" => "媒体",
        "communication" => "通信",
        "utility" => "工具",
        _ => "其他",
    }
}

fn filter_label(category: &str) -> &'static str {
    match category {
        "microsoft" => "Microsoft",
        "oem" => "OEM",
        "gaming" => "Gaming",
        "media" => "Media",
        "communication" => "Communication",
        "utility" => "Utilities",
        _ => "Other",
    }
}

fn progress_status_label(status: KuduBloatwareProgressStatus) -> &'static str {
    match status {
        KuduBloatwareProgressStatus::Removing => "Removing apps",
        KuduBloatwareProgressStatus::RemovingProvisioned => "Removing provisioned packages",
        KuduBloatwareProgressStatus::Removed => "Removed",
        KuduBloatwareProgressStatus::ProvisionedRemoved => "Provisioned package removed",
        KuduBloatwareProgressStatus::AlreadyAbsent => "Already absent",
        KuduBloatwareProgressStatus::Failed => "Removal failed",
        KuduBloatwareProgressStatus::Cancelled => "Cancelled",
    }
}

fn format_unix_timestamp(unix_millis: u64) -> String {
    let seconds = unix_millis / 1_000;
    let days = seconds / 86_400;
    let within_day = seconds % 86_400;
    let (year, month, day) = civil_from_days(days as i64);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        within_day / 3_600,
        within_day / 60 % 60,
        within_day % 60,
        unix_millis % 1_000
    )
}

fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn validate_confirmation(
    selected_count: usize,
    checked: bool,
    phrase: &str,
    remove_provisioned: bool,
    provisioned_phrase: &str,
) -> bool {
    selected_count > 0
        && selected_count <= MAX_SELECTED_PACKAGES
        && checked
        && phrase == REMOVE_CONFIRMATION_PHRASE
        && (!remove_provisioned || provisioned_phrase == REMOVE_PROVISIONED_CONFIRMATION_PHRASE)
}
