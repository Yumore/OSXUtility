use crate::activity_task_handle::ActivityTaskHandle;
use crate::activity_task_reporter::ActivityTaskReporter;
use app_core::cancellation::CancellationToken;
use app_core::kudu_history::{
    HistoryCategory, HistoryEntryType, KuduHistoryProvider, ScanHistoryEntry,
};
use app_core::kudu_registry_cleaner::{
    registry_tweak_signature, KuduRegistryCleanerProvider, RegistryEntry, RegistryEntryType,
    RegistryFixResult, RegistryRisk,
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
    activity_tasks: ActivityTaskHandle,
    activity: Option<ActivityTaskReporter>,
    activity_cancellation: Option<CancellationToken>,
    activity_cancel_dispatched: bool,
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
        activity_tasks: ActivityTaskHandle,
        provider: Arc<dyn KuduRegistryCleanerProvider>,
        history: Arc<dyn KuduHistoryProvider>,
    ) -> Self {
        Self {
            activity_tasks,
            activity: None,
            activity_cancellation: None,
            activity_cancel_dispatched: false,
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

    pub(super) fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
        loop {
            let received = self.receiver.as_ref().map(|receiver| receiver.try_recv());
            let provider_can_still_be_cancelled = matches!(
                received.as_ref(),
                Some(Err(mpsc::TryRecvError::Empty)) | Some(Ok(WorkerMessage::FixProgress { .. }))
            );
            if provider_can_still_be_cancelled && self.activity_cancelled() {
                self.dispatch_provider_cancellation();
            }
            match received {
                Some(Ok(WorkerMessage::Scan(Ok(entries)))) => {
                    let cancelled = self.scan_cancel_requested;
                    let (status, summary) = if cancelled {
                        (
                            app_core::status::OperationStatus::Cancelled,
                            crate::language::text(
                                language,
                                "registry_cleaner_error_scan_cancelled",
                            )
                            .to_owned(),
                        )
                    } else {
                        (
                            app_core::status::OperationStatus::Success,
                            registry_cleaner_text(
                                language,
                                "registry_cleaner_activity_scan_summary",
                                &[("count", entries.len().to_string())],
                            ),
                        )
                    };
                    self.finish_activity(status, summary);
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
                    let cancelled = self.scan_cancel_requested || error == "Operation cancelled";
                    if error != "Operation cancelled" {
                        if let Some(activity) = self.activity.as_ref() {
                            activity.log(crate::activity_task_reporter::bounded_activity_detail(
                                &error,
                            ));
                        }
                    }
                    let (status, summary) = if cancelled {
                        (
                            app_core::status::OperationStatus::Cancelled,
                            crate::language::text(
                                language,
                                "registry_cleaner_error_scan_cancelled",
                            )
                            .to_owned(),
                        )
                    } else {
                        (
                            app_core::status::OperationStatus::Failure,
                            crate::language::text(language, "registry_cleaner_activity_failed")
                                .to_owned(),
                        )
                    };
                    self.finish_activity(status, summary);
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
                    if let Some(activity) = self.activity.as_mut() {
                        let stage =
                            crate::language::text(language, "registry_cleaner_activity_fix_stage");
                        activity.progress(stage, Some(current as u64), Some(total as u64), stage);
                    }
                    self.progress = Some((current, total, label));
                }
                Some(Ok(WorkerMessage::FixFinished(Ok(outcome)))) => {
                    let cancelled = self.activity_cancel_dispatched;
                    self.fix_incomplete = outcome.result.fixed.checked_add(outcome.result.failed)
                        != Some(self.fixing_entry_ids.len());
                    let has_history_error = outcome.history_error.is_some();
                    let status = if cancelled {
                        app_core::status::OperationStatus::Cancelled
                    } else if outcome.result.fixed == 0 && outcome.result.failed > 0 {
                        app_core::status::OperationStatus::Failure
                    } else if outcome.result.failed > 0 || self.fix_incomplete || has_history_error
                    {
                        app_core::status::OperationStatus::Partial
                    } else {
                        app_core::status::OperationStatus::Success
                    };
                    let summary_key = if has_history_error {
                        "registry_cleaner_activity_fix_history_summary"
                    } else {
                        "registry_cleaner_activity_fix_summary"
                    };
                    let summary = registry_cleaner_text(
                        language,
                        summary_key,
                        &[
                            ("fixed", outcome.result.fixed.to_string()),
                            ("failed", outcome.result.failed.to_string()),
                        ],
                    );
                    if let Some(error) = &outcome.history_error {
                        if let Some(activity) = self.activity.as_ref() {
                            activity.log(crate::activity_task_reporter::bounded_activity_detail(
                                error,
                            ));
                        }
                    }
                    const MAX_ACTIVITY_DETAILS: usize = 40;
                    for failure in outcome.result.failures.iter().take(MAX_ACTIVITY_DETAILS) {
                        if let Some(activity) = self.activity.as_mut() {
                            activity.log(crate::activity_task_reporter::bounded_activity_detail(
                                &format!("{}: {}", failure.issue, failure.reason),
                            ));
                        }
                    }
                    if outcome.result.failures.len() > MAX_ACTIVITY_DETAILS {
                        if let Some(activity) = self.activity.as_mut() {
                            activity.log(
                                crate::activity_task_reporter::activity_output_truncated_notice(
                                    language,
                                    outcome.result.failures.len() - MAX_ACTIVITY_DETAILS,
                                ),
                            );
                        }
                    }
                    self.finish_activity(status, summary);
                    settle_registry_fix(&mut self.entries, &self.fixing_entry_ids, &outcome.result);
                    self.fixable_entry_ids
                        .retain(|id| self.entries.iter().any(|entry| &entry.id == id));
                    if self.fix_incomplete {
                        self.entries.clear();
                        self.fixable_entry_ids.clear();
                        self.scanned = false;
                    }
                    self.fixing_entry_ids.clear();
                    let detail = registry_cleaner_text(
                        language,
                        "registry_cleaner_history_applied",
                        &[
                            ("fixed", outcome.result.fixed.to_string()),
                            ("failed", outcome.result.failed.to_string()),
                        ],
                    );
                    self.record_history(language, "registry_cleaner_target_apply", detail);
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
                    let cancelled =
                        self.activity_cancel_dispatched || error == "Operation cancelled";
                    if error != "Operation cancelled" {
                        if let Some(activity) = self.activity.as_ref() {
                            activity.log(crate::activity_task_reporter::bounded_activity_detail(
                                &error,
                            ));
                        }
                    }
                    let (status, summary) = if cancelled {
                        (
                            app_core::status::OperationStatus::Cancelled,
                            crate::language::text(language, "registry_cleaner_activity_cancelled")
                                .to_owned(),
                        )
                    } else {
                        (
                            app_core::status::OperationStatus::Failure,
                            crate::language::text(language, "registry_cleaner_activity_failed")
                                .to_owned(),
                        )
                    };
                    self.finish_activity(status, summary);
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
                    let cancellation_requested = self.scan_cancel_requested;
                    let (status, summary) = match operation {
                        Some(Operation::Scan) if cancellation_requested => (
                            app_core::status::OperationStatus::Cancelled,
                            crate::language::text(
                                language,
                                "registry_cleaner_error_scan_cancelled",
                            )
                            .to_owned(),
                        ),
                        Some(Operation::Scan) => (
                            app_core::status::OperationStatus::Failure,
                            crate::language::text(language, "registry_cleaner_activity_failed")
                                .to_owned(),
                        ),
                        Some(Operation::Fix) => (
                            app_core::status::OperationStatus::Unknown,
                            crate::language::text(language, "registry_cleaner_error_fix_worker")
                                .to_owned(),
                        ),
                        None => break,
                    };
                    self.finish_activity(status, summary);
                    let (target_key, error_key) = match operation {
                        Some(Operation::Scan) => (
                            "registry_cleaner_target_scan",
                            "registry_cleaner_error_scan_worker",
                        ),
                        Some(Operation::Fix) => (
                            "registry_cleaner_target_apply",
                            "registry_cleaner_error_fix_worker",
                        ),
                        None => break,
                    };
                    let error = crate::language::text(language, error_key).to_owned();
                    self.fixing_entry_ids.clear();
                    self.operation = None;
                    self.receiver = None;
                    self.progress = None;
                    self.scanned = false;
                    self.entries.clear();
                    self.fixable_entry_ids.clear();
                    self.scan_cancel_requested = false;
                    self.error = Some(error.clone());
                    self.record_history(language, target_key, error);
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
        language: crate::language::Language,
        other_operations_busy: bool,
    ) {
        if !self.entry_scan_started && !other_operations_busy {
            self.entry_scan_started = true;
            if self.provider.is_available() {
                self.start_scan(language);
            }
        }
        ui.heading(crate::language::text(language, "registry_cleaner_tab"));
        ui.label(crate::language::text(
            language,
            "registry_cleaner_description",
        ));
        if !self.provider.is_available() {
            ui.colored_label(
                app_material::text_secondary(),
                crate::language::text(language, "registry_cleaner_windows_only"),
            );
            return;
        }
        crate::material_card(ui, theme, |ui| {
            ui.colored_label(
                app_material::warning(),
                crate::language::text(language, "registry_cleaner_warning"),
            );
            ui.label(registry_cleaner_text(
                language,
                "registry_cleaner_selected_count",
                &[(
                    "count",
                    self.entries
                        .iter()
                        .filter(|entry| entry.selected)
                        .count()
                        .to_string(),
                )],
            ));
        });

        let selected_count = self.entries.iter().filter(|entry| entry.selected).count();
        let controls_busy = self.is_busy() || other_operations_busy;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !controls_busy,
                    egui::Button::new(crate::language::text(language, "registry_cleaner_scan")),
                )
                .clicked()
            {
                self.start_scan(language);
            }
            if ui
                .add_enabled(
                    selected_count > 0 && !controls_busy,
                    egui::Button::new(registry_cleaner_text(
                        language,
                        "registry_cleaner_review_fixes",
                        &[("count", selected_count.to_string())],
                    )),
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
                    ui.label(crate::language::text(
                        language,
                        "registry_cleaner_progress_scan",
                    ));
                    if ui
                        .button(crate::language::text(
                            language,
                            "registry_cleaner_cancel_scan",
                        ))
                        .clicked()
                    {
                        self.request_cancel();
                    }
                });
            }
            Some(Operation::Fix) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::language::text(
                        language,
                        "registry_cleaner_progress_backup",
                    ));
                    if ui
                        .button(crate::language::text(
                            language,
                            "registry_cleaner_cancel_repair",
                        ))
                        .clicked()
                    {
                        self.request_cancel();
                    }
                });
                if let Some((current, total, label)) = &self.progress {
                    let fraction = if *total == 0 {
                        0.0
                    } else {
                        (*current as f32 / *total as f32).clamp(0.0, 1.0)
                    };
                    ui.add(egui::ProgressBar::new(fraction).text(registry_cleaner_text(
                        language,
                        "registry_cleaner_progress_summary",
                        &[
                            ("current", current.to_string()),
                            ("total", total.to_string()),
                            (
                                "label",
                                localized_registry_progress_message(language, label),
                            ),
                        ],
                    )));
                }
            }
            None => {}
        }
        if let Some(error) = &self.error {
            ui.colored_label(
                app_material::error(),
                localized_registry_message(language, error),
            );
        }

        if let Some(result) = self.result.clone() {
            self.render_result(ui, theme, language, &result);
        }
        if self.scanned && self.operation != Some(Operation::Scan) {
            ui.add_enabled_ui(!controls_busy, |ui| {
                self.render_categories(ui, theme, language)
            });
        } else if !self.scanned && self.operation.is_none() {
            crate::material_card(ui, theme, |ui| {
                ui.strong(crate::language::text(
                    language,
                    "registry_cleaner_no_scan_title",
                ));
                ui.label(crate::language::text(
                    language,
                    "registry_cleaner_no_scan_description",
                ));
            });
        }
        if self.show_confirmation {
            self.render_confirmation(ui.ctx(), theme, language, other_operations_busy);
        }
    }

    fn start_scan(&mut self, language: crate::language::Language) {
        if self.is_busy() || !self.provider.is_available() {
            return;
        }
        let cancellation = CancellationToken::default();
        let stage = crate::language::text(language, "registry_cleaner_progress_scan");
        let mut activity = self.activity_tasks.begin_cancellable(
            crate::language::text(language, "registry_cleaner_target_scan"),
            crate::language::text(language, "nav_cleanup"),
            cancellation.clone(),
        );
        activity.progress(stage, None, None, stage);
        self.activity = Some(activity);
        self.activity_cancellation = Some(cancellation);
        self.activity_cancel_dispatched = false;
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

    fn start_fix(&mut self, other_operations_busy: bool, language: crate::language::Language) {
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
        let cancellation = CancellationToken::default();
        let stage = crate::language::text(language, "registry_cleaner_activity_fix_stage");
        let mut activity = self.activity_tasks.begin_cancellable(
            crate::language::text(language, "registry_cleaner_target_apply"),
            crate::language::text(language, "nav_cleanup"),
            cancellation.clone(),
        );
        activity.progress(stage, Some(0), Some(selected_count as u64), stage);
        self.activity = Some(activity);
        self.activity_cancellation = Some(cancellation);
        self.activity_cancel_dispatched = false;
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

    fn activity_cancelled(&self) -> bool {
        self.activity_cancellation
            .as_ref()
            .is_some_and(CancellationToken::is_cancelled)
    }

    fn request_cancel(&mut self) {
        if let Some(cancellation) = &self.activity_cancellation {
            cancellation.cancel();
        }
        self.dispatch_provider_cancellation();
    }

    fn dispatch_provider_cancellation(&mut self) {
        if self.activity_cancel_dispatched {
            return;
        }
        match self.operation {
            Some(Operation::Scan) => {
                self.scan_cancel_requested = true;
                self.provider.cancel_scan();
            }
            Some(Operation::Fix) => self.provider.cancel_fix(),
            None => return,
        }
        self.activity_cancel_dispatched = true;
    }

    fn finish_activity(&mut self, status: app_core::status::OperationStatus, summary: String) {
        if let Some(mut activity) = self.activity.take() {
            activity.finish(status, summary);
        }
        self.activity_cancellation = None;
        self.activity_cancel_dispatched = false;
    }

    fn render_categories(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
        if self.entries.is_empty() {
            crate::material_card(ui, theme, |ui| {
                ui.label(crate::language::text(
                    language,
                    "registry_cleaner_no_findings",
                ));
            });
            return;
        }
        const TITLE_KEYS: [&str; 6] = [
            "registry_cleaner_category_cleanup",
            "registry_cleaner_category_security",
            "registry_cleaner_category_performance",
            "registry_cleaner_category_network",
            "registry_cleaner_category_services",
            "registry_cleaner_category_tasks",
        ];
        egui::ScrollArea::vertical()
            .max_height(440.0)
            .show(ui, |ui| {
                for (card_index, title_key) in TITLE_KEYS.iter().enumerate() {
                    let title = crate::language::text(language, title_key);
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
                        .filter(|index| self.fixable_entry_ids.contains(&self.entries[**index].id))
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
                                registry_cleaner_text(
                                    language,
                                    "registry_cleaner_category_clear",
                                    &[
                                        ("category", title.to_owned()),
                                        (
                                            "clear",
                                            crate::language::text(
                                                language,
                                                "registry_cleaner_clear",
                                            )
                                            .to_owned(),
                                        ),
                                    ],
                                )
                            } else {
                                registry_cleaner_text(
                                    language,
                                    "registry_cleaner_category_summary",
                                    &[
                                        ("category", title.to_owned()),
                                        ("count", count.to_string()),
                                        ("selected", selected.to_string()),
                                        ("eligible", eligible_count.to_string()),
                                    ],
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
                                    registry_cleaner_text(
                                        language,
                                        "registry_cleaner_high_risk_count",
                                        &[("count", high_risk.to_string())],
                                    ),
                                );
                            }
                            if eligible_count > 0
                                && ui
                                    .checkbox(
                                        &mut select_all,
                                        crate::language::text(
                                            language,
                                            "registry_cleaner_select_all_eligible",
                                        ),
                                    )
                                    .changed()
                            {
                                self.toggle_category(card_index, select_all);
                            }
                        });
                        if self.expanded_cards[card_index] {
                            for index in &indices {
                                self.render_entry(ui, theme, language, *index);
                            }
                            if count == 0 {
                                ui.label(crate::language::text(
                                    language,
                                    "registry_cleaner_no_category_findings",
                                ));
                            }
                        }
                    });
                    ui.add_space(6.0);
                }
            });
    }

    fn render_entry(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        index: usize,
    ) {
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
                    ui.colored_label(risk_color, registry_risk_label(language, entry.risk));
                    ui.colored_label(
                        colors.primary,
                        registry_entry_type_label(language, entry.entry_type),
                    );
                });
            });
        });
        if !fixable {
            ui.weak(crate::language::text(
                language,
                "registry_cleaner_advisory_not_fixable",
            ));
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

    fn render_result(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        result: &RegistryFixResult,
    ) {
        crate::material_card(ui, theme, |ui| {
            if self.fix_incomplete {
                ui.colored_label(
                    app_material::warning(),
                    crate::language::text(language, "registry_cleaner_incomplete_result"),
                );
            }
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    app_material::success(),
                    registry_cleaner_text(
                        language,
                        "registry_cleaner_applied_count",
                        &[("count", result.fixed.to_string())],
                    ),
                );
                if result.failed > 0 {
                    let label = if self.show_failures {
                        crate::language::text(language, "registry_cleaner_hide_failures")
                    } else {
                        crate::language::text(language, "registry_cleaner_show_failures")
                    };
                    if ui
                        .link(registry_cleaner_text(
                            language,
                            "registry_cleaner_failure_count_link",
                            &[
                                ("count", result.failed.to_string()),
                                ("label", label.to_owned()),
                            ],
                        ))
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
        language: crate::language::Language,
        other_operations_busy: bool,
    ) {
        let selected_count = self.entries.iter().filter(|entry| entry.selected).count();
        let mut confirmed = false;
        let mut cancelled = false;
        egui::Window::new(crate::language::text(
            language,
            "registry_cleaner_confirm_title",
        ))
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(context, |ui| {
            crate::material_card(ui, theme, |ui| {
                ui.label(registry_cleaner_text(
                    language,
                    "registry_cleaner_confirm_count",
                    &[("count", selected_count.to_string())],
                ));
                ui.colored_label(
                    app_material::warning(),
                    crate::language::text(language, "registry_cleaner_confirm_warning"),
                );
                ui.label(crate::language::text(
                    language,
                    "registry_cleaner_backup_guarantee",
                ));
            });
            ui.horizontal(|ui| {
                if ui
                    .button(crate::language::text(language, "registry_cleaner_cancel"))
                    .clicked()
                {
                    cancelled = true;
                }
                if ui
                    .add_enabled(
                        !other_operations_busy && selected_count > 0,
                        egui::Button::new(crate::language::text(
                            language,
                            "registry_cleaner_confirm_apply",
                        )),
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
            self.start_fix(other_operations_busy, language);
        }
    }

    fn record_history(
        &mut self,
        language: crate::language::Language,
        target_key: &str,
        detail: String,
    ) {
        self.history_events.push((
            crate::language::text(language, "registry_cleaner_history_action").to_owned(),
            crate::language::text(language, target_key).to_owned(),
            detail,
        ));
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

fn registry_risk_label(language: crate::language::Language, risk: RegistryRisk) -> &'static str {
    crate::language::text(
        language,
        match risk {
            RegistryRisk::Low => "registry_cleaner_risk_low",
            RegistryRisk::Medium => "registry_cleaner_risk_medium",
            RegistryRisk::High => "registry_cleaner_risk_high",
        },
    )
}

fn registry_entry_type_label(
    language: crate::language::Language,
    entry_type: RegistryEntryType,
) -> &'static str {
    crate::language::text(
        language,
        match entry_type {
            RegistryEntryType::Obsolete => "registry_cleaner_type_obsolete",
            RegistryEntryType::Invalid => "registry_cleaner_type_invalid",
            RegistryEntryType::Orphaned => "registry_cleaner_type_orphaned",
            RegistryEntryType::Broken => "registry_cleaner_type_broken",
            RegistryEntryType::Vulnerability | RegistryEntryType::Privacy => {
                "registry_cleaner_type_security"
            }
            RegistryEntryType::Performance => "registry_cleaner_type_performance",
            RegistryEntryType::Network => "registry_cleaner_type_network",
            RegistryEntryType::Service => "registry_cleaner_type_service",
            RegistryEntryType::Task => "registry_cleaner_type_task",
        },
    )
}

fn localized_registry_message(language: crate::language::Language, message: &str) -> String {
    let exact_key = match message {
        "Registry scan cancelled; partial results were discarded." => {
            Some("registry_cleaner_error_scan_cancelled")
        }
        "The registry scan worker exited unexpectedly." => {
            Some("registry_cleaner_error_scan_worker")
        }
        "The registry repair worker exited unexpectedly; changes may be partial. Rescan before continuing." => {
            Some("registry_cleaner_error_fix_worker")
        }
        "Registry scanning is available on Windows only." => {
            Some("registry_cleaner_windows_only")
        }
        "Backup was cancelled before any registry changes were applied." => {
            Some("registry_cleaner_error_backup_cancelled")
        }
        "Kudu 注册表清理仅支持 Windows。" | "Kudu 注册表设置仅支持 Windows。" => {
            Some("registry_cleaner_windows_only")
        }
        "注册表忽略项数量或签名长度超出限制。" => {
            Some("registry_cleaner_error_ignore_limit")
        }
        "Kudu 注册表忽略项更新锁已损坏。" => {
            Some("registry_cleaner_error_ignore_lock")
        }
        "Kudu 注册表扫描会话锁已损坏。" => {
            Some("registry_cleaner_error_scan_lock")
        }
        _ => None,
    };
    if let Some(key) = exact_key {
        return crate::language::text(language, key).to_owned();
    }

    for (prefix, key) in [
        (
            "Registry scan failed: ",
            "registry_cleaner_error_scan_detail",
        ),
        (
            "Registry repair failed: ",
            "registry_cleaner_error_fix_detail",
        ),
        (
            "Registry changes completed, but Kudu history could not be written: ",
            "registry_cleaner_error_history_detail",
        ),
        (
            "Could not save ignored registry recommendations: ",
            "registry_cleaner_error_ignore_detail",
        ),
        (
            "Could not save ignored registry recommendation: ",
            "registry_cleaner_error_ignore_detail",
        ),
        (
            "注册表备份失败，未执行任何修改：",
            "registry_cleaner_error_backup_detail",
        ),
    ] {
        if let Some(detail) = message.strip_prefix(prefix) {
            return registry_cleaner_text(language, key, &[("detail", detail.to_owned())]);
        }
    }
    message.to_owned()
}

fn localized_registry_progress_message(
    language: crate::language::Language,
    message: &str,
) -> String {
    let exact_key = match message {
        "Creating and verifying Kudu backup…" => Some("registry_cleaner_progress_backup"),
        "没有可修复的已选候选项" => Some("registry_cleaner_progress_nothing_to_fix"),
        "完成" => Some("registry_cleaner_progress_complete"),
        "注册表备份失败或已取消，未执行任何修改" => {
            Some("registry_cleaner_progress_backup_failed")
        }
        _ => None,
    };
    if let Some(key) = exact_key {
        return crate::language::text(language, key).to_owned();
    }
    if let Some(issue) = message.strip_prefix("正在处理：") {
        return registry_cleaner_text(
            language,
            "registry_cleaner_progress_processing",
            &[("issue", issue.to_owned())],
        );
    }
    message.to_owned()
}

fn registry_cleaner_text(
    language: crate::language::Language,
    key: &str,
    values: &[(&str, String)],
) -> String {
    let template = crate::language::text(language, key);
    let mut rendered = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        rendered.push_str(&rest[..open]);
        rest = &rest[open..];
        let Some(close) = rest.find('}') else {
            rendered.push_str(rest);
            return rendered;
        };
        let name = &rest[1..close];
        if let Some((_, replacement)) = values.iter().find(|(candidate, _)| *candidate == name) {
            rendered.push_str(replacement);
        } else {
            rendered.push_str(&rest[..=close]);
        }
        rest = &rest[close + 1..];
    }
    rendered.push_str(rest);
    rendered
}
