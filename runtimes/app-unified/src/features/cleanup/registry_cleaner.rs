use app_core::kudu_history::{
    HistoryCategory, HistoryEntryType, KuduHistoryProvider, ScanHistoryEntry,
};
use app_core::kudu_registry_cleaner::{
    registry_tweak_signature, KuduRegistryCleanerProvider, RegistryEntry, RegistryFixResult,
    RegistryRisk,
};
use app_material::ThemeMode;
use eframe::egui::{self, Align2, Vec2};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Operation {
    Scan,
    Fix,
}

struct FixOutcome {
    result: RegistryFixResult,
    history_error: Option<String>,
}

enum WorkerMessage {
    Scan(Result<Vec<RegistryEntry>, String>),
    FixProgress {
        current: usize,
        total: usize,
        label: String,
    },
    FixFinished(Result<FixOutcome, String>),
}

pub(super) struct KuduRegistryCleanerPanel {
    provider: Arc<dyn KuduRegistryCleanerProvider>,
    history: Arc<dyn KuduHistoryProvider>,
    entries: Vec<RegistryEntry>,
    fixable_entry_ids: BTreeSet<String>,
    scanned: bool,
    operation: Option<Operation>,
    progress: Option<(usize, usize, String)>,
    result: Option<RegistryFixResult>,
    fix_incomplete: bool,
    show_failures: bool,
    show_confirmation: bool,
    expanded_cards: [bool; 6],
    fixing_entry_ids: Vec<String>,
    error: Option<String>,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    history_events: Vec<(String, String, String)>,
    entry_scan_started: bool,
    scan_cancel_requested: bool,
}

impl KuduRegistryCleanerPanel {
    pub(super) fn new(
        provider: Arc<dyn KuduRegistryCleanerProvider>,
        history: Arc<dyn KuduHistoryProvider>,
    ) -> Self {
        Self {
            provider,
            history,
            entries: Vec::new(),
            fixable_entry_ids: BTreeSet::new(),
            scanned: false,
            operation: None,
            progress: None,
            result: None,
            fix_incomplete: false,
            show_failures: false,
            show_confirmation: false,
            expanded_cards: [true; 6],
            fixing_entry_ids: Vec::new(),
            error: None,
            receiver: None,
            history_events: Vec::new(),
            entry_scan_started: false,
            scan_cancel_requested: false,
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.operation.is_some()
    }

    pub(super) fn take_history_event(&mut self) -> Option<(String, String, String)> {
        if self.history_events.is_empty() {
            None
        } else {
            Some(self.history_events.remove(0))
        }
    }

    pub(super) fn poll(&mut self, context: &egui::Context) {
        loop {
            let received = self.receiver.as_ref().map(|receiver| receiver.try_recv());
            match received {
                Some(Ok(WorkerMessage::Scan(Ok(entries)))) => {
                    self.operation = None;
                    self.receiver = None;
                    if self.scan_cancel_requested {
                        self.entries.clear();
                        self.fixable_entry_ids.clear();
                        self.scanned = false;
                        self.error = Some(
                            "Registry scan cancelled; partial results were discarded.".to_owned(),
                        );
                    } else {
                        self.fixable_entry_ids = entries
                            .iter()
                            .filter(|entry| entry.selected)
                            .map(|entry| entry.id.clone())
                            .collect();
                        self.entries = entries;
                        self.scanned = true;
                        self.error = None;
                    }
                    self.scan_cancel_requested = false;
                    break;
                }
                Some(Ok(WorkerMessage::Scan(Err(error)))) => {
                    self.operation = None;
                    self.receiver = None;
                    self.scanned = false;
                    self.entries.clear();
                    self.fixable_entry_ids.clear();
                    self.scan_cancel_requested = false;
                    if error != "Operation cancelled" {
                        self.error = Some(format!("Registry scan failed: {error}"));
                    } else {
                        self.error = Some(
                            "Registry scan cancelled; partial results were discarded.".to_owned(),
                        );
                    }
                    break;
                }
                Some(Ok(WorkerMessage::FixProgress {
                    current,
                    total,
                    label,
                })) => {
                    self.progress = Some((current, total, label));
                }
                Some(Ok(WorkerMessage::FixFinished(Ok(outcome)))) => {
                    self.fix_incomplete = outcome.result.fixed.checked_add(outcome.result.failed)
                        != Some(self.fixing_entry_ids.len());
                    settle_registry_fix(&mut self.entries, &self.fixing_entry_ids, &outcome.result);
                    self.fixable_entry_ids
                        .retain(|id| self.entries.iter().any(|entry| &entry.id == id));
                    if self.fix_incomplete {
                        self.entries.clear();
                        self.fixable_entry_ids.clear();
                        self.scanned = false;
                    }
                    self.fixing_entry_ids.clear();
                    self.history_events.push((
                        "Windows registry cleaner".to_owned(),
                        "Apply reviewed registry fixes".to_owned(),
                        format!(
                            "Applied {} change(s); {} item(s) failed.",
                            outcome.result.fixed, outcome.result.failed
                        ),
                    ));
                    self.result = Some(outcome.result);
                    self.operation = None;
                    self.receiver = None;
                    self.progress = None;
                    if let Some(error) = outcome.history_error {
                        self.error = Some(format!(
                            "Registry changes completed, but Kudu history could not be written: {error}"
                        ));
                    }
                    break;
                }
                Some(Ok(WorkerMessage::FixFinished(Err(error)))) => {
                    self.fixing_entry_ids.clear();
                    self.operation = None;
                    self.receiver = None;
                    self.progress = None;
                    self.error = Some(if error == "Operation cancelled" {
                        "Backup was cancelled before any registry changes were applied.".to_owned()
                    } else {
                        format!("Registry repair failed: {error}")
                    });
                    break;
                }
                Some(Err(mpsc::TryRecvError::Disconnected)) => {
                    let operation = self.operation;
                    let (action, error) = match operation {
                        Some(Operation::Scan) => (
                            "Scan registry candidates",
                            "The registry scan worker exited unexpectedly.",
                        ),
                        Some(Operation::Fix) => (
                            "Apply reviewed registry fixes",
                            "The registry repair worker exited unexpectedly; changes may be partial. Rescan before continuing.",
                        ),
                        None => break,
                    };
                    self.fixing_entry_ids.clear();
                    self.operation = None;
                    self.receiver = None;
                    self.progress = None;
                    self.scanned = false;
                    self.entries.clear();
                    self.fixable_entry_ids.clear();
                    self.scan_cancel_requested = false;
                    self.error = Some(error.to_owned());
                    self.history_events.push((
                        "Windows registry cleaner".to_owned(),
                        action.to_owned(),
                        error.to_owned(),
                    ));
                    break;
                }
                Some(Err(mpsc::TryRecvError::Empty)) | None => break,
            }
        }
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    pub(super) fn render(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        other_operations_busy: bool,
    ) {
        if !self.entry_scan_started && !other_operations_busy {
            self.entry_scan_started = true;
            if self.provider.is_available() {
                self.start_scan();
            }
        }
        ui.heading("Registry cleaner");
        ui.label("Review obsolete registry references and advisory settings. Every selected change gets a Kudu backup first; if backup creation or verification fails, no changes are applied.");
        if !self.provider.is_available() {
            ui.colored_label(
                app_material::text_secondary(),
                "Registry scanning is available on Windows only.",
            );
            return;
        }
        crate::material_card(ui, theme, |ui| {
            ui.colored_label(
                app_material::warning(),
                "Advanced operation · registry changes may affect Windows and applications. Review each candidate and the repair outcome before proceeding.",
            );
            ui.label(format!(
                "{} selected candidate(s)",
                self.entries.iter().filter(|entry| entry.selected).count()
            ));
        });

        let selected_count = self.entries.iter().filter(|entry| entry.selected).count();
        let controls_busy = self.is_busy() || other_operations_busy;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!controls_busy, egui::Button::new("Scan registry"))
                .clicked()
            {
                self.start_scan();
            }
            if ui
                .add_enabled(
                    selected_count > 0 && !controls_busy,
                    egui::Button::new(format!("Review fixes ({selected_count})")),
                )
                .clicked()
            {
                self.show_confirmation = true;
            }
        });

        match self.operation {
            Some(Operation::Scan) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Scanning registry references and settings…");
                    if ui.button("Cancel scan").clicked() {
                        self.scan_cancel_requested = true;
                        self.provider.cancel_scan();
                    }
                });
            }
            Some(Operation::Fix) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Creating and verifying the required Kudu backup…");
                    if ui.button("Cancel repair").clicked() {
                        self.provider.cancel_fix();
                    }
                });
                if let Some((current, total, label)) = &self.progress {
                    let fraction = if *total == 0 {
                        0.0
                    } else {
                        (*current as f32 / *total as f32).clamp(0.0, 1.0)
                    };
                    ui.add(
                        egui::ProgressBar::new(fraction)
                            .text(format!("{current}/{total} · {label}")),
                    );
                }
            }
            None => {}
        }
        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }

        if let Some(result) = self.result.clone() {
            self.render_result(ui, theme, &result);
        }
        if self.scanned && self.operation != Some(Operation::Scan) {
            ui.add_enabled_ui(!controls_busy, |ui| self.render_categories(ui, theme));
        } else if !self.scanned && self.operation.is_none() {
            crate::material_card(ui, theme, |ui| {
                ui.strong("No registry scan yet");
                ui.label("Scan to review broken references, security checks, network and service candidates, and scheduled-task suggestions.");
            });
        }
        if self.show_confirmation {
            self.render_confirmation(ui.ctx(), theme, other_operations_busy);
        }
    }

    fn start_scan(&mut self) {
        if self.is_busy() || !self.provider.is_available() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(WorkerMessage::Scan(provider.scan()));
        });
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Scan);
        self.scanned = false;
        self.entries.clear();
        self.fixable_entry_ids.clear();
        self.result = None;
        self.fix_incomplete = false;
        self.error = None;
        self.scan_cancel_requested = false;
        self.show_confirmation = false;
    }

    fn start_fix(&mut self, other_operations_busy: bool) {
        if other_operations_busy || self.is_busy() {
            return;
        }
        let selected = self
            .entries
            .iter()
            .filter(|entry| entry.selected)
            .cloned()
            .collect::<Vec<_>>();
        if selected.is_empty() {
            self.show_confirmation = false;
            return;
        }
        let ids = selected
            .iter()
            .map(|entry| entry.id.clone())
            .collect::<Vec<_>>();
        let selected_count = ids.len();
        let total_found = self.entries.len();
        let provider = Arc::clone(&self.provider);
        let history = Arc::clone(&self.history);
        let (sender, receiver) = mpsc::channel();
        let progress_sender = sender.clone();
        let worker_ids = ids.clone();
        thread::spawn(move || {
            let started = SystemTime::now();
            let result = provider.fix(&worker_ids, &mut |current, total, label| {
                let _ = progress_sender.send(WorkerMessage::FixProgress {
                    current,
                    total,
                    label: label.to_owned(),
                });
            });
            let outcome = result.map(|result| {
                let history_entry = build_registry_history_entry(
                    total_found,
                    started.elapsed().unwrap_or(Duration::ZERO).as_millis() as u64,
                    &selected,
                    &result,
                );
                let history_error = history.record(history_entry).err();
                FixOutcome {
                    result,
                    history_error,
                }
            });
            let _ = sender.send(WorkerMessage::FixFinished(outcome));
        });
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Fix);
        self.progress = Some((
            0,
            selected_count,
            "Creating and verifying Kudu backup…".to_owned(),
        ));
        self.fixing_entry_ids = ids;
        self.result = None;
        self.fix_incomplete = false;
        self.show_failures = false;
        self.error = None;
        self.show_confirmation = false;
    }

    fn render_categories(&mut self, ui: &mut egui::Ui, theme: ThemeMode) {
        if self.entries.is_empty() {
            crate::material_card(ui, theme, |ui| {
                ui.label("No registry issues or advisory items were found.");
            });
            return;
        }
        const TITLES: [&str; 6] = [
            "Registry cleanup",
            "Security checks",
            "Performance",
            "Network security",
            "Services",
            "Scheduled tasks",
        ];
        egui::ScrollArea::vertical()
            .max_height(440.0)
            .show(ui, |ui| {
                for (card_index, title) in TITLES.iter().enumerate() {
                    let indices = self
                        .entries
                        .iter()
                        .enumerate()
                        .filter_map(|(index, entry)| {
                            (entry.entry_type.card_index() == card_index).then_some(index)
                        })
                        .collect::<Vec<_>>();
                    let count = indices.len();
                    let eligible_count = indices
                        .iter()
                        .filter(|index| {
                            self.fixable_entry_ids.contains(&self.entries[**index].id)
                        })
                        .count();
                    let selected = indices
                        .iter()
                        .filter(|index| {
                            self.fixable_entry_ids.contains(&self.entries[**index].id)
                                && self.entries[**index].selected
                        })
                        .count();
                    let high_risk = indices
                        .iter()
                        .filter(|index| self.entries[**index].risk == RegistryRisk::High)
                        .count();
                    let mut select_all = eligible_count > 0 && selected == eligible_count;
                    crate::material_card(ui, theme, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let label = if count == 0 {
                                format!("{title} · Clear")
                            } else {
                                format!(
                                    "{title} · {count} candidates · {selected}/{eligible_count} eligible selected"
                                )
                            };
                            if ui
                                .selectable_label(self.expanded_cards[card_index], label)
                                .clicked()
                            {
                                self.expanded_cards[card_index] = !self.expanded_cards[card_index];
                            }
                            if high_risk > 0 {
                                ui.colored_label(
                                    app_material::error(),
                                    format!("{high_risk} high risk"),
                                );
                            }
                            if eligible_count > 0
                                && ui.checkbox(&mut select_all, "Select all eligible").changed()
                            {
                                self.toggle_category(card_index, select_all);
                            }
                        });
                        if self.expanded_cards[card_index] {
                            for index in &indices {
                                self.render_entry(ui, theme, *index);
                            }
                            if count == 0 {
                                ui.label("No findings in this category.");
                            }
                        }
                    });
                    ui.add_space(6.0);
                }
            });
    }

    fn render_entry(&mut self, ui: &mut egui::Ui, theme: ThemeMode, index: usize) {
        let entry = self.entries[index].clone();
        let fixable = self.fixable_entry_ids.contains(&entry.id);
        let mut selected = entry.selected;
        let colors = app_material::palette(theme);
        let risk_color = match entry.risk {
            RegistryRisk::Low => colors.primary,
            RegistryRisk::Medium => app_material::warning(),
            RegistryRisk::High => app_material::error(),
        };
        crate::material_card(ui, theme, |ui| {
            ui.horizontal(|ui| {
                ui.add_enabled(fixable, egui::Checkbox::new(&mut selected, ""));
                ui.vertical(|ui| {
                    ui.label(&entry.issue);
                    ui.label(
                        egui::RichText::new(&entry.key_path)
                            .monospace()
                            .small()
                            .color(colors.text_secondary),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.colored_label(risk_color, risk_label(entry.risk));
                    ui.colored_label(colors.primary, entry.entry_type.label());
                });
            });
        });
        if !fixable {
            ui.weak("This advisory item is not preapproved for automated repair.");
        }
        if selected != entry.selected {
            self.entries[index].selected = selected;
            if entry.entry_type.is_persistent_tweak() {
                self.persist_tweak(&entry, !selected);
            }
        }
    }

    fn toggle_category(&mut self, card_index: usize, selected: bool) {
        let mut signatures = Vec::new();
        for entry in &mut self.entries {
            if self.fixable_entry_ids.contains(&entry.id)
                && entry.entry_type.card_index() == card_index
            {
                entry.selected = selected;
                if entry.entry_type.is_persistent_tweak() {
                    signatures.push(registry_tweak_signature(&entry.key_path, &entry.value_name));
                }
            }
        }
        if !signatures.is_empty() {
            if let Err(error) = self.provider.set_tweaks_ignored(&signatures, !selected) {
                self.error = Some(format!(
                    "Could not save ignored registry recommendations: {error}"
                ));
            }
        }
    }

    fn persist_tweak(&mut self, entry: &RegistryEntry, ignored: bool) {
        let signature = registry_tweak_signature(&entry.key_path, &entry.value_name);
        if let Err(error) = self.provider.set_tweaks_ignored(&[signature], ignored) {
            self.error = Some(format!(
                "Could not save ignored registry recommendation: {error}"
            ));
        }
    }

    fn render_result(&mut self, ui: &mut egui::Ui, theme: ThemeMode, result: &RegistryFixResult) {
        crate::material_card(ui, theme, |ui| {
            if self.fix_incomplete {
                ui.colored_label(
                    app_material::warning(),
                    "The provider did not report every selected item. Some changes may have applied; rescan before retrying.",
                );
            }
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    app_material::success(),
                    format!("Applied {} change(s)", result.fixed),
                );
                if result.failed > 0 {
                    let label = if self.show_failures {
                        "Hide failure details"
                    } else {
                        "Show failure details"
                    };
                    if ui
                        .link(format!("{} failed · {label}", result.failed))
                        .clicked()
                    {
                        self.show_failures = !self.show_failures;
                    }
                }
            });
            if self.show_failures {
                for failure in &result.failures {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(app_material::error(), &failure.issue);
                        ui.label(&failure.reason);
                    });
                }
            }
        });
    }

    fn render_confirmation(
        &mut self,
        context: &egui::Context,
        theme: ThemeMode,
        other_operations_busy: bool,
    ) {
        let selected_count = self.entries.iter().filter(|entry| entry.selected).count();
        let mut confirmed = false;
        let mut cancelled = false;
        egui::Window::new("Confirm registry changes")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(context, |ui| {
                crate::material_card(ui, theme, |ui| {
                    ui.label(format!(
                        "Apply fixes to {selected_count} selected registry item(s)?"
                    ));
                    ui.colored_label(
                        app_material::warning(),
                        "Changes directly modify the Windows registry and may affect system behavior or recovery policies.",
                    );
                    ui.label("The selected targets will be backed up first. If Kudu cannot create and verify the backup, no changes will be applied.");
                });
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        cancelled = true;
                    }
                    if ui
                        .add_enabled(
                            !other_operations_busy && selected_count > 0,
                            egui::Button::new("Confirm and apply"),
                        )
                        .clicked()
                    {
                        confirmed = true;
                    }
                });
            });
        if cancelled {
            self.show_confirmation = false;
        }
        if confirmed {
            self.start_fix(other_operations_busy);
        }
    }
}

fn settle_registry_fix(
    entries: &mut Vec<RegistryEntry>,
    requested_ids: &[String],
    result: &RegistryFixResult,
) {
    let mut selected_issue_counts = BTreeMap::<String, usize>::new();
    for entry in entries
        .iter()
        .filter(|entry| requested_ids.contains(&entry.id))
    {
        *selected_issue_counts
            .entry(entry.issue.clone())
            .or_default() += 1;
    }
    let mut failure_issue_counts = BTreeMap::<String, usize>::new();
    for failure in &result.failures {
        *failure_issue_counts
            .entry(failure.issue.clone())
            .or_default() += 1;
    }
    let failure_count = failure_issue_counts.values().sum::<usize>();
    let result_count_matches = result.fixed.checked_add(result.failed) == Some(requested_ids.len());
    let failures_are_mappable = result_count_matches
        && result.failed == result.failures.len()
        && failure_count == result.failed
        && failure_issue_counts
            .iter()
            .all(|(issue, count)| selected_issue_counts.get(issue) == Some(count));
    for entry in entries.iter_mut() {
        if requested_ids.contains(&entry.id)
            && (!failures_are_mappable || failure_issue_counts.contains_key(&entry.issue))
        {
            entry.selected = false;
        }
    }
    entries.retain(|entry| {
        !requested_ids.contains(&entry.id)
            || !failures_are_mappable
            || failure_issue_counts.contains_key(&entry.issue)
    });
}

fn build_registry_history_entry(
    total_found: usize,
    duration: u64,
    selected_entries: &[RegistryEntry],
    result: &RegistryFixResult,
) -> ScanHistoryEntry {
    let mut by_type = BTreeMap::<String, usize>::new();
    for entry in selected_entries {
        *by_type
            .entry(entry.entry_type.key().to_owned())
            .or_default() += 1;
    }
    let total_selected = selected_entries.len().max(1);
    let categories = by_type
        .into_iter()
        .map(|(name, found)| HistoryCategory {
            name,
            category_type: None,
            items_found: found as u64,
            items_cleaned: ((found as f64 / total_selected as f64) * result.fixed as f64).round()
                as u64,
            space_saved: 0,
        })
        .collect();
    let now = SystemTime::now();
    ScanHistoryEntry {
        id: now
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
            .to_string(),
        entry_type: HistoryEntryType::Registry,
        timestamp: format_utc_timestamp(now),
        duration,
        total_items_found: total_found as u64,
        total_items_cleaned: result.fixed as u64,
        total_items_skipped: result.failed as u64,
        total_space_saved: 0,
        categories,
        error_count: result.failed as u64,
        scheduled: None,
        schedule_name: None,
        cleaned_from: None,
        cleaned_to: None,
    }
}

fn format_utc_timestamp(time: SystemTime) -> String {
    let elapsed = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let days = (elapsed.as_secs() / 86_400) as i64;
    let seconds_in_day = elapsed.as_secs() % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        seconds_in_day / 3_600,
        (seconds_in_day % 3_600) / 60,
        seconds_in_day % 60,
        elapsed.subsec_millis()
    )
}

fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
    let shifted = days_since_epoch + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    (year + i64::from(month <= 2), month, day)
}

fn risk_label(risk: RegistryRisk) -> &'static str {
    match risk {
        RegistryRisk::Low => "Low",
        RegistryRisk::Medium => "Medium",
        RegistryRisk::High => "High",
    }
}
