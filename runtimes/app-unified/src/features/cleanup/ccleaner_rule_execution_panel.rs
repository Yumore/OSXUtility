use crate::activity_task_handle::ActivityTaskHandle;
use crate::language::{text, Language};
use crate::material_card;
use app_core::cancellation::CancellationToken;
use app_core::ccleaner_rule_execution::{
    CcleanerRuleCleanupCandidate, CcleanerRuleDeleteMode, CcleanerRuleExecutionProgress,
    CcleanerRuleExecutionProvider, CcleanerRuleExecutionReport, CcleanerRuleRiskKind,
    CcleanerRuleScanProgress, CcleanerRuleScanReport,
};
use app_core::ccleaner_rules::CcleanerRule;
use app_material::ThemeMode;
use eframe::egui;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

enum WorkerMessage {
    Scan(u64, Result<CcleanerRuleScanReport, String>),
    Execute(u64, Result<CcleanerRuleExecutionReport, String>),
}

/// Bounded review and execution flow for saved C Cleaner Plus rules.
pub(super) struct CcleanerRuleExecutionPanel {
    provider: Arc<dyn CcleanerRuleExecutionProvider>,
    activity_tasks: ActivityTaskHandle,
    cancellation: CancellationToken,
    scan_progress: Arc<Mutex<Option<CcleanerRuleScanProgress>>>,
    execution_progress: Arc<Mutex<Option<CcleanerRuleExecutionProgress>>>,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    operation: Option<Operation>,
    generation: u64,
    operation_generation: Option<u64>,
    report: Option<CcleanerRuleScanReport>,
    scanned_rules: Option<Vec<CcleanerRule>>,
    selected: Vec<bool>,
    query: String,
    delete_mode: CcleanerRuleDeleteMode,
    create_restore_point: bool,
    acknowledge_risks: bool,
    acknowledge_permanent: bool,
    confirmation_open: bool,
    confirmation: Option<ConfirmationSnapshot>,
    execution_report: Option<CcleanerRuleExecutionReport>,
    error: Option<String>,
    notice: Option<String>,
    history_event: Option<(String, String, String)>,
    history_language: Language,
    mode_for_execution: CcleanerRuleDeleteMode,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Operation {
    Scan,
    Execute,
}

#[derive(Clone)]
struct ConfirmationSnapshot {
    selected: Vec<bool>,
    mode: CcleanerRuleDeleteMode,
    create_restore_point: bool,
    acknowledge_risks: bool,
    acknowledge_permanent: bool,
}

impl CcleanerRuleExecutionPanel {
    pub(super) fn new(
        provider: Arc<dyn CcleanerRuleExecutionProvider>,
        activity_tasks: ActivityTaskHandle,
    ) -> Self {
        Self {
            provider,
            activity_tasks,
            cancellation: CancellationToken::default(),
            scan_progress: Arc::new(Mutex::new(None)),
            execution_progress: Arc::new(Mutex::new(None)),
            receiver: None,
            operation: None,
            generation: 0,
            operation_generation: None,
            report: None,
            scanned_rules: None,
            selected: Vec::new(),
            query: String::new(),
            delete_mode: CcleanerRuleDeleteMode::RecycleBin,
            create_restore_point: false,
            acknowledge_risks: false,
            acknowledge_permanent: false,
            confirmation_open: false,
            confirmation: None,
            execution_report: None,
            error: None,
            notice: None,
            history_event: None,
            history_language: Language::English,
            mode_for_execution: CcleanerRuleDeleteMode::RecycleBin,
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.operation.is_some()
    }

    pub(super) fn invalidate(&mut self) {
        if self.is_busy() {
            self.cancellation.cancel();
        }
        self.generation = self.generation.wrapping_add(1);
        self.report = None;
        self.scanned_rules = None;
        self.selected.clear();
        self.execution_report = None;
        self.acknowledge_risks = false;
        self.acknowledge_permanent = false;
        self.confirmation_open = false;
        self.confirmation = None;
        self.error = None;
        self.notice = None;
    }

    pub(super) fn poll(&mut self, context: &egui::Context) {
        let Some(receiver) = self.receiver.as_ref() else {
            return;
        };
        let message = match receiver.try_recv() {
            Ok(message) => message,
            Err(mpsc::TryRecvError::Empty) => {
                context.request_repaint_after(Duration::from_millis(120));
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.receiver = None;
                let worker_generation = self.operation_generation.take();
                let operation = self.operation.take();
                if worker_generation == Some(self.generation) {
                    let (diagnostic_context, diagnostic_message) = match operation {
                        Some(Operation::Scan) => (
                            "C Cleaner Plus rule scan",
                            "The rule scan worker stopped before returning a result.",
                        ),
                        Some(Operation::Execute) | None => (
                            "C Cleaner Plus rule cleanup",
                            "The rule cleanup worker stopped before returning a result; cleanup state may be unknown.",
                        ),
                    };
                    self.activity_tasks.record_sampled_session_error(
                        diagnostic_context,
                        diagnostic_message,
                        3,
                    );
                    self.error = Some(match operation {
                        Some(Operation::Scan) => {
                            text(self.history_language, "rule_execution_scan_worker_stopped")
                                .to_owned()
                        }
                        Some(Operation::Execute) | None => {
                            text(self.history_language, "rule_execution_worker_stopped").to_owned()
                        }
                    });
                    if operation == Some(Operation::Execute) {
                        self.record_failed_execution();
                    }
                }
                return;
            }
        };
        self.receiver = None;
        let worker_generation = self.operation_generation.take();
        let operation = self.operation.take();
        let message_generation = match &message {
            WorkerMessage::Scan(generation, _) | WorkerMessage::Execute(generation, _) => {
                *generation
            }
        };
        if worker_generation != Some(self.generation) || message_generation != self.generation {
            return;
        }
        match (operation, message) {
            (Some(Operation::Scan), WorkerMessage::Scan(_, Ok(report))) => {
                self.selected = vec![true; report.candidates.len()];
                self.acknowledge_risks = report.risk_warnings.is_empty();
                self.notice = Some(if report.cancelled {
                    text(self.history_language, "rule_execution_scan_cancelled").to_owned()
                } else if report.budget_exhausted {
                    text(self.history_language, "rule_execution_scan_incomplete").to_owned()
                } else if !report.scan_errors.is_empty() {
                    text(self.history_language, "rule_execution_scan_review_errors").to_owned()
                } else {
                    text(self.history_language, "rule_execution_scan_complete").to_owned()
                });
                self.report = Some(report);
                self.execution_report = None;
            }
            (Some(Operation::Scan), WorkerMessage::Scan(_, Err(error))) => {
                self.report = None;
                self.scanned_rules = None;
                self.error = Some(error);
            }
            (Some(Operation::Execute), WorkerMessage::Execute(_, Ok(report))) => {
                self.notice =
                    Some(text(self.history_language, "rule_execution_finished").to_owned());
                self.history_event = Some(execution_history_event(
                    self.history_language,
                    &report,
                    self.mode_for_execution,
                ));
                self.execution_report = Some(report);
                self.report = None;
                self.scanned_rules = None;
                self.selected.clear();
                self.acknowledge_risks = false;
                self.acknowledge_permanent = false;
                self.confirmation = None;
                self.confirmation_open = false;
            }
            (Some(Operation::Execute), WorkerMessage::Execute(_, Err(error))) => {
                self.error = Some(error);
                self.record_failed_execution();
                self.report = None;
                self.scanned_rules = None;
                self.selected.clear();
                self.confirmation = None;
                self.confirmation_open = false;
            }
            _ => {
                self.error =
                    Some(text(self.history_language, "rule_execution_worker_stopped").to_owned());
                if operation == Some(Operation::Execute) {
                    self.record_failed_execution();
                }
            }
        }
    }

    pub(super) fn take_history_event(&mut self) -> Option<(String, String, String)> {
        self.history_event.take()
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        rules: &[CcleanerRule],
        rules_saved: bool,
        host_busy: bool,
    ) {
        self.history_language = language;
        self.poll(ui.ctx());
        if self.report.is_some() && (self.scanned_rules.as_deref() != Some(rules) || !rules_saved) {
            self.invalidate();
            self.notice = Some(text(language, "rule_execution_rules_changed_rescan").to_owned());
        }
        material_card(ui, theme, |ui| {
            ui.heading(text(language, "rule_execution_title"));
            ui.label(text(language, "rule_execution_description"));
            ui.label(text(language, "rule_execution_limits"));
            if !rules_saved {
                ui.colored_label(
                    app_material::warning(),
                    text(language, "rule_execution_rules_not_saved"),
                );
            }
            if let Some(error) = &self.error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some(notice) = &self.notice {
                ui.colored_label(app_material::warning(), notice);
            }

            let enabled_count = rules.iter().filter(|rule| rule.enabled).count();
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !host_busy && !self.is_busy() && rules_saved && enabled_count > 0,
                        egui::Button::new(text(language, "rule_execution_scan")),
                    )
                    .clicked()
                {
                    self.start_scan(rules, language);
                }
                if ui
                    .add_enabled(
                        self.is_busy(),
                        egui::Button::new(text(language, "rule_execution_cancel")),
                    )
                    .clicked()
                {
                    self.cancellation.cancel();
                    self.notice =
                        Some(text(language, "rule_execution_cancel_requested").to_owned());
                }
                if let Some(report) = &self.report {
                    let selected = self.selected_count().to_string();
                    let count = report.candidates.len().to_string();
                    ui.label(
                        text(language, "rule_execution_candidate_counts")
                            .replace("{selected}", &selected)
                            .replace("{count}", &count),
                    );
                } else {
                    ui.label(
                        text(language, "rule_execution_enabled_count")
                            .replace("{count}", &enabled_count.to_string()),
                    );
                }
            });

            match self.operation {
                Some(Operation::Scan) => {
                    crate::loading(ui, text(language, "rule_execution_scanning"));
                    if let Some(progress) =
                        self.scan_progress.lock().ok().and_then(|slot| slot.clone())
                    {
                        let completed = progress.completed_rules.to_string();
                        let total = progress.total_rules.to_string();
                        let entries = progress.visited_entries.to_string();
                        ui.small(
                            text(language, "rule_execution_scan_progress")
                                .replace("{completed}", &completed)
                                .replace("{total}", &total)
                                .replace("{entries}", &entries)
                                .replace("{rule}", &progress.current_rule),
                        );
                    }
                }
                Some(Operation::Execute) => {
                    crate::loading(ui, text(language, "rule_execution_running"));
                    if let Some(progress) = self
                        .execution_progress
                        .lock()
                        .ok()
                        .and_then(|slot| slot.clone())
                    {
                        let completed = progress.completed_items.to_string();
                        let total = progress.total_items.to_string();
                        ui.small(
                            text(language, "rule_execution_progress")
                                .replace("{completed}", &completed)
                                .replace("{total}", &total)
                                .replace("{path}", &progress.current_path),
                        );
                    }
                }
                None => {}
            }

            self.show_scan_report(ui, language, host_busy, rules_saved, rules);
            self.show_execution_report(ui, language);
        });
        self.show_confirmation(ui.ctx(), language, host_busy, rules_saved, rules);
    }

    fn show_scan_report(
        &mut self,
        ui: &mut egui::Ui,
        language: Language,
        host_busy: bool,
        rules_saved: bool,
        rules: &[CcleanerRule],
    ) {
        let Some(report) = self.report.as_ref() else {
            return;
        };
        ui.separator();
        let status_key = if report.cancelled {
            "rule_execution_scan_status_cancelled"
        } else if report.budget_exhausted {
            "rule_execution_scan_status_budget"
        } else if report.scan_errors.is_empty() {
            "rule_execution_scan_status_complete"
        } else {
            "rule_execution_scan_status_errors"
        };
        let count = report.candidates.len().to_string();
        let total_bytes = report.candidates.iter().fold(0_u64, |total, candidate| {
            total.saturating_add(candidate.byte_count)
        });
        ui.strong(
            text(language, "rule_execution_scan_summary")
                .replace("{count}", &count)
                .replace("{size}", &format_size(total_bytes))
                .replace("{status}", text(language, status_key)),
        );

        if !report.risk_warnings.is_empty() {
            ui.colored_label(
                app_material::warning(),
                text(language, "rule_execution_risk_intro"),
            );
            egui::ScrollArea::vertical()
                .id_salt("ccleaner_rule_execution_risks")
                .max_height(120.0)
                .show(ui, |ui| {
                    for warning in report.risk_warnings.iter().take(100) {
                        let kind = risk_label(language, warning.kind);
                        ui.small(format!(
                            "{kind}: {} — {}",
                            warning.rule_name, warning.target
                        ));
                    }
                });
            ui.checkbox(
                &mut self.acknowledge_risks,
                text(language, "rule_execution_acknowledge_risks"),
            );
        }
        if !report.scan_errors.is_empty() {
            ui.colored_label(
                app_material::warning(),
                text(language, "rule_execution_scan_errors")
                    .replace("{count}", &report.scan_errors.len().to_string()),
            );
            egui::ScrollArea::vertical()
                .id_salt("ccleaner_rule_execution_errors")
                .max_height(110.0)
                .show(ui, |ui| {
                    for error in report.scan_errors.iter().take(20) {
                        ui.small(error);
                    }
                });
        }

        let complete =
            !report.cancelled && !report.budget_exhausted && report.scan_errors.is_empty();
        let rules_match = self.scanned_rules.as_deref() == Some(rules);
        let selection_matches_report = self.selected.len() == report.candidates.len();
        let visible = self.visible_candidates(report);
        ui.horizontal_wrapped(|ui| {
            ui.label(text(language, "rule_execution_filter"));
            ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text(text(language, "rule_execution_filter_hint"))
                    .desired_width(240.0),
            );
            if ui
                .button(text(language, "rule_execution_select_visible"))
                .clicked()
            {
                for index in &visible {
                    if let Some(selected) = self.selected.get_mut(*index) {
                        *selected = true;
                    }
                }
            }
            if ui
                .button(text(language, "rule_execution_deselect_visible"))
                .clicked()
            {
                for index in &visible {
                    if let Some(selected) = self.selected.get_mut(*index) {
                        *selected = false;
                    }
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(
                &mut self.delete_mode,
                CcleanerRuleDeleteMode::RecycleBin,
                text(language, "rule_execution_mode_recycle"),
            );
            ui.selectable_value(
                &mut self.delete_mode,
                CcleanerRuleDeleteMode::Permanent,
                text(language, "rule_execution_mode_permanent"),
            );
            ui.checkbox(
                &mut self.create_restore_point,
                text(language, "rule_execution_restore_point"),
            );
            if self.delete_mode == CcleanerRuleDeleteMode::Permanent {
                ui.checkbox(
                    &mut self.acknowledge_permanent,
                    text(language, "rule_execution_acknowledge_permanent"),
                );
            }
        });

        let selected = self.selected_count();
        ui.add_enabled_ui(
            !host_busy
                && !self.is_busy()
                && rules_saved
                && rules_match
                && selection_matches_report
                && complete
                && selected > 0
                && (report.risk_warnings.is_empty() || self.acknowledge_risks)
                && (self.delete_mode != CcleanerRuleDeleteMode::Permanent
                    || self.acknowledge_permanent),
            |ui| {
                if ui
                    .button(text(language, "rule_execution_review_execute"))
                    .clicked()
                {
                    self.confirmation = Some(ConfirmationSnapshot {
                        selected: self.selected.clone(),
                        mode: self.delete_mode,
                        create_restore_point: self.create_restore_point,
                        acknowledge_risks: self.acknowledge_risks,
                        acknowledge_permanent: self.acknowledge_permanent,
                    });
                    self.confirmation_open = true;
                }
            },
        );
        if !complete {
            ui.small(text(language, "rule_execution_incomplete_block"));
        }

        let report = self.report.as_ref().expect("scan report remains available");
        egui::ScrollArea::vertical()
            .id_salt("ccleaner_rule_execution_candidates")
            .max_height(340.0)
            .show_rows(ui, 28.0, visible.len(), |ui, rows| {
                for row in rows {
                    let Some(index) = visible.get(row).copied() else {
                        continue;
                    };
                    let Some(candidate) = report.candidates.get(index) else {
                        continue;
                    };
                    ui.horizontal(|ui| {
                        if let Some(selected) = self.selected.get_mut(index) {
                            ui.checkbox(selected, "");
                        }
                        ui.label(&candidate.rule_name);
                        ui.label(candidate_kind_label(language, candidate));
                        ui.label(format_size(candidate.byte_count));
                        ui.label(&candidate.path).on_hover_text(&candidate.path);
                    });
                }
            });
    }

    fn show_execution_report(&self, ui: &mut egui::Ui, language: Language) {
        let Some(report) = &self.execution_report else {
            return;
        };
        ui.separator();
        let succeeded = report.succeeded_count().to_string();
        let failed = report.failed_count().to_string();
        let bytes = format_size(report.succeeded_bytes());
        ui.strong(
            text(language, "rule_execution_result_summary")
                .replace("{succeeded}", &succeeded)
                .replace("{failed}", &failed)
                .replace("{bytes}", &bytes),
        );
        if report.cancelled {
            ui.colored_label(
                app_material::warning(),
                text(language, "rule_execution_result_cancelled"),
            );
        }
        if let Some(error) = &report.restore_point_error {
            ui.colored_label(
                app_material::warning(),
                text(language, "rule_execution_restore_point_failed").replace("{error}", error),
            );
        } else if report.restore_point_created {
            ui.colored_label(
                app_material::success(),
                text(language, "rule_execution_restore_point_created"),
            );
        }
        egui::ScrollArea::vertical()
            .id_salt("ccleaner_rule_execution_results")
            .max_height(200.0)
            .show(ui, |ui| {
                for item in report.items.iter().take(200) {
                    let color = if item.succeeded {
                        app_material::success()
                    } else {
                        app_material::error()
                    };
                    ui.colored_label(color, &item.path)
                        .on_hover_text(&item.message);
                }
            });
    }

    fn show_confirmation(
        &mut self,
        context: &egui::Context,
        language: Language,
        host_busy: bool,
        rules_saved: bool,
        rules: &[CcleanerRule],
    ) {
        if !self.confirmation_open {
            return;
        }
        let Some(snapshot) = self.confirmation.clone() else {
            self.confirmation_open = false;
            return;
        };
        let Some(report) = &self.report else {
            self.confirmation_open = false;
            self.confirmation = None;
            return;
        };
        let selected = snapshot.selected.iter().filter(|value| **value).count();
        let selected_bytes = report
            .candidates
            .iter()
            .zip(&snapshot.selected)
            .filter(|(_, is_selected)| **is_selected)
            .fold(0_u64, |total, (candidate, _)| {
                total.saturating_add(candidate.byte_count)
            });
        let selected_items = report
            .candidates
            .iter()
            .zip(&snapshot.selected)
            .filter(|(_, selected)| **selected)
            .map(|(candidate, _)| {
                (
                    candidate.rule_name.clone(),
                    candidate.path.clone(),
                    candidate.byte_count,
                )
            })
            .take(30)
            .collect::<Vec<_>>();
        let count = selected.to_string();
        let size = format_size(selected_bytes);
        let mode_text = text(
            language,
            match snapshot.mode {
                CcleanerRuleDeleteMode::RecycleBin => "rule_execution_mode_recycle_short",
                CcleanerRuleDeleteMode::Permanent => "rule_execution_mode_permanent_short",
            },
        );
        let report_complete =
            !report.cancelled && !report.budget_exhausted && report.scan_errors.is_empty();
        let rules_match = self.scanned_rules.as_deref() == Some(rules);
        let selection_matches_report = snapshot.selected.len() == report.candidates.len();
        let risks_acknowledged = report.risk_warnings.is_empty() || snapshot.acknowledge_risks;
        let permanent_acknowledged =
            snapshot.mode != CcleanerRuleDeleteMode::Permanent || snapshot.acknowledge_permanent;
        let can_start = !host_busy
            && !self.is_busy()
            && rules_saved
            && rules_match
            && selection_matches_report
            && report_complete
            && selected > 0
            && risks_acknowledged
            && permanent_acknowledged;
        let more_count = selected.saturating_sub(selected_items.len()).to_string();
        let mut execute = false;
        let mut cancel = false;
        let mut open = self.confirmation_open;
        egui::Window::new(text(language, "rule_execution_confirm_title"))
            .id(egui::Id::new("ccleaner_rule_execution_confirm"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                ui.label(
                    text(language, "rule_execution_confirm_body")
                        .replace("{count}", &count)
                        .replace("{size}", &size),
                );
                ui.label(
                    text(language, "rule_execution_confirm_mode").replace("{mode}", mode_text),
                );
                if snapshot.mode == CcleanerRuleDeleteMode::Permanent {
                    ui.colored_label(
                        app_material::error(),
                        text(language, "rule_execution_confirm_permanent"),
                    );
                }
                if snapshot.create_restore_point {
                    ui.label(text(language, "rule_execution_confirm_restore_point"));
                }
                egui::ScrollArea::vertical()
                    .id_salt("ccleaner_rule_execution_confirm_items")
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for (rule, path, bytes) in &selected_items {
                            ui.label(format!("{rule} · {} · {path}", format_size(*bytes)));
                        }
                    });
                if selected > selected_items.len() {
                    ui.small(
                        text(language, "rule_execution_confirm_more_items")
                            .replace("{count}", &more_count),
                    );
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            can_start,
                            egui::Button::new(text(language, "rule_execution_confirm_start")),
                        )
                        .clicked()
                    {
                        execute = true;
                    }
                    if ui.button(text(language, "rule_execution_cancel")).clicked() {
                        cancel = true;
                    }
                });
            });
        self.confirmation_open = open;
        if cancel || !open {
            self.confirmation_open = false;
            self.confirmation = None;
        } else if execute {
            self.confirmation_open = false;
            self.start_execution(language, rules, rules_saved, host_busy);
        }
    }

    fn start_scan(&mut self, rules: &[CcleanerRule], language: Language) {
        let enabled = rules
            .iter()
            .filter(|rule| rule.enabled)
            .cloned()
            .collect::<Vec<_>>();
        if enabled.is_empty()
            || enabled.len() > app_core::ccleaner_rule_execution::CCLEANER_RULE_EXECUTION_MAX_RULES
        {
            self.error = Some(text(language, "rule_execution_rule_limit").to_owned());
            self.notice = None;
            return;
        }
        self.cancellation = CancellationToken::default();
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.operation_generation = Some(generation);
        self.scan_progress = Arc::new(Mutex::new(None));
        self.execution_report = None;
        self.report = None;
        self.scanned_rules = Some(rules.to_vec());
        self.selected.clear();
        self.confirmation = None;
        self.confirmation_open = false;
        self.error = None;
        self.notice = None;
        self.operation = Some(Operation::Scan);
        self.history_language = language;
        let cancellation = self.cancellation.clone();
        let progress = Arc::clone(&self.scan_progress);
        let provider = Arc::clone(&self.provider);
        let mut activity = self.activity_tasks.begin_cancellable(
            text(language, "rule_execution_activity_scan_title"),
            text(language, "nav_cleanup"),
            cancellation.clone(),
        );
        activity.progress(
            text(language, "rule_execution_activity_scan_stage"),
            Some(0),
            Some(enabled.len() as u64),
            text(language, "rule_execution_activity_scan_started")
                .replace("{count}", &enabled.len().to_string()),
        );
        let activity = Arc::new(Mutex::new(activity));
        let worker_activity = Arc::clone(&activity);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        thread::spawn(move || {
            let result = provider.scan(&enabled, &cancellation, &|update| {
                let completed = update.completed_rules as u64;
                let total = update.total_rules as u64;
                let message = text(language, "rule_execution_activity_scan_progress")
                    .replace("{completed}", &completed.to_string())
                    .replace("{total}", &total.to_string())
                    .replace("{entries}", &update.visited_entries.to_string());
                if let Ok(mut slot) = progress.lock() {
                    *slot = Some(update);
                }
                worker_activity
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .progress(
                        text(language, "rule_execution_activity_scan_stage"),
                        Some(completed),
                        Some(total),
                        message,
                    );
            });
            let (status, summary) = scan_activity_result(language, &result);
            let mut activity = worker_activity
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            activity.progress(
                text(language, "rule_execution_activity_finished_stage"),
                Some(1),
                Some(1),
                summary.clone(),
            );
            if let Ok(report) = &result {
                let warning_count = report
                    .risk_warnings
                    .len()
                    .saturating_add(report.scan_errors.len());
                if warning_count > 0 {
                    activity.log(
                        text(language, "rule_execution_activity_warning_count")
                            .replace("{count}", &warning_count.to_string()),
                    );
                }
                const MAX_ACTIVITY_DETAILS: usize = 40;
                for warning in report.risk_warnings.iter().take(MAX_ACTIVITY_DETAILS) {
                    activity.log(crate::activity_task_reporter::bounded_activity_detail(
                        &format!(
                            "{:?}: {} · {}",
                            warning.kind, warning.rule_name, warning.target
                        ),
                    ));
                }
                let remaining = MAX_ACTIVITY_DETAILS
                    .saturating_sub(report.risk_warnings.len().min(MAX_ACTIVITY_DETAILS));
                for error in report.scan_errors.iter().take(remaining) {
                    activity.log(crate::activity_task_reporter::bounded_activity_detail(
                        error,
                    ));
                }
                let omitted = report
                    .risk_warnings
                    .len()
                    .saturating_sub(MAX_ACTIVITY_DETAILS)
                    .saturating_add(report.scan_errors.len().saturating_sub(remaining));
                if omitted > 0 {
                    activity.log(
                        crate::activity_task_reporter::activity_output_truncated_notice(
                            language, omitted,
                        ),
                    );
                }
            } else if let Err(error) = &result {
                activity.log(crate::activity_task_reporter::bounded_activity_detail(
                    error,
                ));
            }
            activity.finish(status, summary);
            let _ = sender.send(WorkerMessage::Scan(generation, result));
        });
    }

    fn start_execution(
        &mut self,
        language: Language,
        rules: &[CcleanerRule],
        rules_saved: bool,
        host_busy: bool,
    ) {
        let Some(snapshot) = self.confirmation.clone() else {
            self.error = Some(text(language, "rule_execution_scan_incomplete_error").to_owned());
            return;
        };
        let Some(report) = self.report.as_ref() else {
            return;
        };
        let rules_match = self.scanned_rules.as_deref() == Some(rules);
        let selection_matches_report = snapshot.selected.len() == report.candidates.len();
        let risks_acknowledged = report.risk_warnings.is_empty() || snapshot.acknowledge_risks;
        let permanent_acknowledged =
            snapshot.mode != CcleanerRuleDeleteMode::Permanent || snapshot.acknowledge_permanent;
        if host_busy
            || self.is_busy()
            || !rules_saved
            || !rules_match
            || !selection_matches_report
            || report.cancelled
            || report.budget_exhausted
            || !report.scan_errors.is_empty()
            || !risks_acknowledged
            || !permanent_acknowledged
        {
            self.error = Some(text(language, "rule_execution_scan_incomplete_error").to_owned());
            self.confirmation = None;
            return;
        }
        let candidates = report
            .candidates
            .iter()
            .zip(&snapshot.selected)
            .filter(|(_, is_selected)| **is_selected)
            .map(|(candidate, _)| candidate.clone())
            .collect::<Vec<_>>();
        if candidates.is_empty() {
            self.confirmation = None;
            return;
        }
        self.cancellation = CancellationToken::default();
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.operation_generation = Some(generation);
        self.execution_progress = Arc::new(Mutex::new(None));
        self.error = None;
        self.notice = None;
        self.mode_for_execution = snapshot.mode;
        self.history_language = language;
        self.operation = Some(Operation::Execute);
        self.confirmation = None;
        self.confirmation_open = false;
        let cancellation = self.cancellation.clone();
        let progress = Arc::clone(&self.execution_progress);
        let provider = Arc::clone(&self.provider);
        let mode = snapshot.mode;
        let create_restore_point = snapshot.create_restore_point;
        let mut activity = self.activity_tasks.begin_cancellable(
            text(language, "rule_execution_activity_execute_title"),
            text(language, "nav_cleanup"),
            cancellation.clone(),
        );
        activity.progress(
            text(language, "rule_execution_activity_execute_stage"),
            Some(0),
            Some(candidates.len() as u64),
            text(language, "rule_execution_activity_execute_started")
                .replace("{count}", &candidates.len().to_string()),
        );
        let activity = Arc::new(Mutex::new(activity));
        let worker_activity = Arc::clone(&activity);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        thread::spawn(move || {
            let restore_point_result =
                create_restore_point.then(|| provider.create_restore_point());
            let restore_point_created = restore_point_result.as_ref().is_some_and(Result::is_ok);
            let restore_point_error = restore_point_result.and_then(Result::err);
            if create_restore_point {
                let message_key = if restore_point_created {
                    "rule_execution_activity_restore_point_created"
                } else {
                    "rule_execution_activity_restore_point_failed"
                };
                worker_activity
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .log(text(language, message_key));
            }
            let result = if cancellation.is_cancelled() {
                Ok(CcleanerRuleExecutionReport {
                    mode: Some(mode),
                    cancelled: true,
                    ..Default::default()
                })
            } else {
                provider.execute(&candidates, mode, &cancellation, &|update| {
                    let completed = update.completed_items as u64;
                    let total = update.total_items as u64;
                    let message = text(language, "rule_execution_activity_execute_progress")
                        .replace("{completed}", &completed.to_string())
                        .replace("{total}", &total.to_string());
                    if let Ok(mut slot) = progress.lock() {
                        *slot = Some(update);
                    }
                    worker_activity
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .progress(
                            text(language, "rule_execution_activity_execute_stage"),
                            Some(completed),
                            Some(total),
                            message,
                        );
                })
            };
            let result = result.map(|mut report| {
                report.restore_point_created = restore_point_created;
                report.restore_point_error = restore_point_error;
                report
            });
            let (status, summary) = execution_activity_result(language, &result);
            let mut activity = worker_activity
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Ok(report) = &result {
                if let Some(error) = &report.restore_point_error {
                    activity.log(crate::activity_task_reporter::bounded_activity_detail(
                        error,
                    ));
                }
                const MAX_ACTIVITY_DETAILS: usize = 40;
                for item in report.items.iter().take(MAX_ACTIVITY_DETAILS) {
                    let outcome = if item.succeeded { "✓" } else { "✗" };
                    activity.log(crate::activity_task_reporter::bounded_activity_detail(
                        &format!("{outcome} {}: {}", item.path, item.message),
                    ));
                }
                if report.items.len() > MAX_ACTIVITY_DETAILS {
                    activity.log(
                        crate::activity_task_reporter::activity_output_truncated_notice(
                            language,
                            report.items.len() - MAX_ACTIVITY_DETAILS,
                        ),
                    );
                }
            } else if let Err(error) = &result {
                activity.log(crate::activity_task_reporter::bounded_activity_detail(
                    error,
                ));
            }
            activity.progress(
                text(language, "rule_execution_activity_finished_stage"),
                Some(1),
                Some(1),
                summary.clone(),
            );
            activity.finish(status, summary);
            let _ = sender.send(WorkerMessage::Execute(generation, result));
        });
    }

    fn visible_candidates(&self, report: &CcleanerRuleScanReport) -> Vec<usize> {
        let query = self.query.trim().to_lowercase();
        report
            .candidates
            .iter()
            .enumerate()
            .filter(|(_, candidate)| {
                query.is_empty()
                    || candidate.rule_name.to_lowercase().contains(&query)
                    || candidate.path.to_lowercase().contains(&query)
                    || candidate.pattern.to_lowercase().contains(&query)
            })
            .map(|(index, _)| index)
            .collect()
    }

    fn selected_count(&self) -> usize {
        self.selected.iter().filter(|selected| **selected).count()
    }

    fn record_failed_execution(&mut self) {
        self.history_event = Some((
            text(self.history_language, "rule_execution_history_action").to_owned(),
            "Windows".to_owned(),
            text(self.history_language, "rule_execution_history_unknown").to_owned(),
        ));
    }
}

fn scan_activity_result(
    language: Language,
    result: &Result<CcleanerRuleScanReport, String>,
) -> (app_core::status::OperationStatus, String) {
    match result {
        Err(_) => (
            app_core::status::OperationStatus::Failure,
            text(language, "rule_execution_activity_scan_failed").to_owned(),
        ),
        Ok(report) => {
            let status = if report.cancelled {
                app_core::status::OperationStatus::Cancelled
            } else if report.budget_exhausted || !report.scan_errors.is_empty() {
                app_core::status::OperationStatus::Partial
            } else {
                app_core::status::OperationStatus::Success
            };
            let warnings = report
                .risk_warnings
                .len()
                .saturating_add(report.scan_errors.len());
            let summary = text(language, "rule_execution_activity_scan_summary")
                .replace("{candidates}", &report.candidates.len().to_string())
                .replace("{entries}", &report.visited_entries.to_string())
                .replace("{warnings}", &warnings.to_string());
            (status, summary)
        }
    }
}

fn execution_activity_result(
    language: Language,
    result: &Result<CcleanerRuleExecutionReport, String>,
) -> (app_core::status::OperationStatus, String) {
    match result {
        Err(_) => (
            app_core::status::OperationStatus::Failure,
            text(language, "rule_execution_activity_execute_failed").to_owned(),
        ),
        Ok(report) => {
            let succeeded = report.succeeded_count();
            let failed = report.failed_count();
            let status = if report.cancelled {
                app_core::status::OperationStatus::Cancelled
            } else if succeeded == 0 {
                app_core::status::OperationStatus::Failure
            } else if failed > 0 || report.restore_point_error.is_some() {
                app_core::status::OperationStatus::Partial
            } else {
                app_core::status::OperationStatus::Success
            };
            let summary = text(language, "rule_execution_activity_execute_summary")
                .replace("{succeeded}", &succeeded.to_string())
                .replace("{failed}", &failed.to_string())
                .replace("{bytes}", &format_size(report.succeeded_bytes()));
            (status, summary)
        }
    }
}

fn risk_label(language: Language, risk: CcleanerRuleRiskKind) -> &'static str {
    text(
        language,
        match risk {
            CcleanerRuleRiskKind::DiagnosticDump => "rule_execution_risk_dump",
            CcleanerRuleRiskKind::DriveRoot => "rule_execution_risk_drive_root",
            CcleanerRuleRiskKind::ProtectedDirectory => "rule_execution_risk_protected",
            CcleanerRuleRiskKind::ExecutableGlob => "rule_execution_risk_executable_glob",
        },
    )
}

fn candidate_kind_label(
    language: Language,
    candidate: &CcleanerRuleCleanupCandidate,
) -> &'static str {
    match candidate.kind {
        app_core::ccleaner_rule_execution::CcleanerRuleCandidateKind::File => {
            text(language, "rule_manager_kind_file")
        }
        app_core::ccleaner_rule_execution::CcleanerRuleCandidateKind::Directory => {
            text(language, "rule_manager_kind_directory")
        }
    }
}

fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn execution_history_event(
    language: Language,
    report: &CcleanerRuleExecutionReport,
    mode: CcleanerRuleDeleteMode,
) -> (String, String, String) {
    let succeeded = report.succeeded_count().to_string();
    let failed = report.failed_count().to_string();
    let bytes = format_size(report.succeeded_bytes());
    let mode = text(
        language,
        match mode {
            CcleanerRuleDeleteMode::RecycleBin => "rule_execution_mode_recycle_short",
            CcleanerRuleDeleteMode::Permanent => "rule_execution_mode_permanent_short",
        },
    );
    let mut summary = text(language, "rule_execution_history_summary")
        .replace("{succeeded}", &succeeded)
        .replace("{failed}", &failed)
        .replace("{bytes}", &bytes);
    summary.push_str(" · ");
    summary.push_str(mode);
    if report.cancelled {
        summary.push_str(" · ");
        summary.push_str(text(language, "rule_execution_result_cancelled"));
    }
    (
        text(language, "rule_execution_history_action").to_owned(),
        text(language, "rule_execution_history_target").to_owned(),
        summary,
    )
}
