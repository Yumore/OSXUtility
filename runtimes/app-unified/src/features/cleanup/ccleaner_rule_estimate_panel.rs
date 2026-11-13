use crate::material_card;
use app_core::cancellation::CancellationToken;
use app_core::ccleaner_rule_estimate::{
    CcleanerRuleEstimateProgress, CcleanerRuleEstimateProvider, CcleanerRuleEstimateReport,
    CcleanerRuleEstimateStatus,
};
use app_core::ccleaner_rules::CcleanerRule;
use app_material::ThemeMode;
use eframe::egui;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

enum WorkerMessage {
    Estimate(Result<CcleanerRuleEstimateReport, String>),
}

/// Read-only size estimates for the existing Windows C Cleaner Plus rule sets.
pub(super) struct CcleanerRuleEstimatePanel {
    provider: Arc<dyn CcleanerRuleEstimateProvider>,
    builtin_rules: Vec<CcleanerRule>,
    custom_rules: Vec<CcleanerRule>,
    rule_load_error: Option<String>,
    cancellation: CancellationToken,
    progress: Arc<Mutex<Option<CcleanerRuleEstimateProgress>>>,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    report: Option<CcleanerRuleEstimateReport>,
    busy: bool,
    error: Option<String>,
    notice: Option<String>,
}

impl CcleanerRuleEstimatePanel {
    pub(super) fn new(
        provider: Arc<dyn CcleanerRuleEstimateProvider>,
        builtin_rules: Vec<CcleanerRule>,
        custom_rules: Vec<CcleanerRule>,
        rule_load_error: Option<String>,
    ) -> Self {
        Self {
            provider,
            builtin_rules,
            custom_rules,
            rule_load_error,
            cancellation: CancellationToken::default(),
            progress: Arc::new(Mutex::new(None)),
            receiver: None,
            report: None,
            busy: false,
            error: None,
            notice: None,
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.busy
    }

    pub(super) fn refresh_on_entry(&mut self, host_busy: bool) {
        if host_busy || self.busy {
            return;
        }
        let enabled = rules_for_estimate(&self.builtin_rules, &self.custom_rules, true);
        if !enabled.is_empty() {
            self.start_estimate(enabled);
        }
    }

    pub(super) fn poll(&mut self, context: &egui::Context) {
        self.poll_worker();
        if self.busy {
            context.request_repaint_after(Duration::from_millis(120));
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, theme: ThemeMode, host_busy: bool) {
        self.poll(ui.ctx());
        material_card(ui, theme, |ui| {
            ui.label("Estimate the current on-disk size of C Cleaner Plus cleanup rules. This is a read-only estimate; it does not predict recoverable space or execute cleanup.");
            ui.label("The Windows provider skips reparse points and non-local paths, and limits each run to 1,000 rules, 150,000 entries, or 90 seconds. Overlapping rules may count the same files more than once.");

            if let Some(error) = &self.rule_load_error {
                ui.colored_label(app_material::warning(), error);
            }
            if let Some(error) = &self.error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some(notice) = &self.notice {
                ui.colored_label(app_material::warning(), notice);
            }

            let controls_enabled = !host_busy && !self.busy;
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        controls_enabled && !self.enabled_rules().is_empty(),
                        egui::Button::new("Estimate enabled rules"),
                    )
                    .clicked()
                {
                    self.start_estimate(self.enabled_rules());
                }
                if ui
                    .add_enabled(
                        controls_enabled && !self.all_rules().is_empty(),
                        egui::Button::new("Estimate all rules"),
                    )
                    .clicked()
                {
                    self.start_estimate(self.all_rules());
                }
                if ui
                    .add_enabled(self.busy, egui::Button::new("Stop estimate"))
                    .clicked()
                {
                    self.cancellation.cancel();
                    self.notice = Some(
                        "Stop requested. The current directory entry will finish first.".to_owned(),
                    );
                }
                ui.label(format!(
                    "{} built-in · {} custom rules",
                    self.builtin_rules.len(),
                    self.custom_rules.len()
                ));
            });

            if self.busy {
                crate::loading(ui, "Estimating rule sizes...");
                if let Some(progress) = self.progress.lock().ok().and_then(|slot| slot.clone()) {
                    ui.small(format!(
                        "{} / {} rules · {} entries · {}",
                        progress.completed_rules,
                        progress.total_rules,
                        progress.visited_entries,
                        progress.current_rule
                    ));
                }
            }

            if let Some(report) = &self.report {
                ui.separator();
                ui.strong(format!(
                    "Estimated total: {} · {} entries visited{}{}",
                    format_size(report.total_bytes()),
                    report.visited_entries,
                    if report.cancelled { " · stopped" } else { "" },
                    if report.budget_exhausted {
                        " · safety limit reached"
                    } else {
                        ""
                    }
                ));
                egui::ScrollArea::vertical()
                    .id_salt("ccleaner_rule_estimate_rows")
                    .max_height(360.0)
                    .show(ui, |ui| {
                        egui::Grid::new("ccleaner_rule_estimate_grid")
                            .striped(true)
                            .show(ui, |ui| {
                                ui.strong("Rule");
                                ui.strong("Files");
                                ui.strong("Size");
                                ui.strong("Status");
                                ui.end_row();
                                for estimate in &report.estimates {
                                    ui.label(&estimate.name).on_hover_text(&estimate.path);
                                    ui.label(estimate.file_count.to_string());
                                    ui.label(format_size(estimate.byte_count));
                                    ui.vertical(|ui| {
                                        ui.label(status_label(&estimate.status));
                                        if let Some(detail) = &estimate.detail {
                                            ui.small(detail);
                                        }
                                    });
                                    ui.end_row();
                                }
                            });
                    });
            } else if !self.busy {
                ui.small(if self.enabled_rules().is_empty() {
                    "No enabled rules are available. You can estimate the full rule set."
                } else {
                    "Opening this tab estimates enabled rules automatically. The result is never used to start cleanup."
                });
            }
        });
    }

    fn enabled_rules(&self) -> Vec<CcleanerRule> {
        rules_for_estimate(&self.builtin_rules, &self.custom_rules, true)
    }

    fn all_rules(&self) -> Vec<CcleanerRule> {
        rules_for_estimate(&self.builtin_rules, &self.custom_rules, false)
    }

    fn start_estimate(&mut self, rules: Vec<CcleanerRule>) {
        if rules.is_empty() {
            self.error = Some("There are no rules to estimate.".to_owned());
            self.notice = None;
            return;
        }
        if rules.len() > app_core::ccleaner_rule_estimate::CCLEANER_RULE_ESTIMATE_MAX_RULES {
            self.error = Some(
                "The estimate is limited to 1,000 rules. Narrow the rule set first.".to_owned(),
            );
            self.notice = None;
            return;
        }
        self.cancellation = CancellationToken::default();
        self.progress = Arc::new(Mutex::new(None));
        self.report = None;
        self.error = None;
        self.notice = None;
        self.busy = true;

        let cancellation = self.cancellation.clone();
        let progress = Arc::clone(&self.progress);
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        thread::spawn(move || {
            let result = provider.estimate(&rules, &cancellation, &|update| {
                if let Ok(mut slot) = progress.lock() {
                    *slot = Some(update);
                }
            });
            let _ = sender.send(WorkerMessage::Estimate(result));
        });
    }

    fn poll_worker(&mut self) {
        let Some(receiver) = self.receiver.as_ref() else {
            return;
        };
        let message = match receiver.try_recv() {
            Ok(message) => message,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.receiver = None;
                self.busy = false;
                self.error = Some("The rule estimate stopped unexpectedly.".to_owned());
                return;
            }
        };
        self.receiver = None;
        self.busy = false;
        match message {
            WorkerMessage::Estimate(Ok(report)) => {
                self.notice = Some(if report.cancelled {
                    "Estimate stopped; completed results remain available.".to_owned()
                } else {
                    "Estimate complete. No cleanup action was performed.".to_owned()
                });
                self.report = Some(report);
            }
            WorkerMessage::Estimate(Err(error)) => self.error = Some(error),
        }
    }
}

fn rules_for_estimate(
    builtin_rules: &[CcleanerRule],
    custom_rules: &[CcleanerRule],
    enabled_only: bool,
) -> Vec<CcleanerRule> {
    builtin_rules
        .iter()
        .chain(custom_rules)
        .filter(|rule| !enabled_only || rule.enabled)
        .cloned()
        .collect()
}

fn status_label(status: &CcleanerRuleEstimateStatus) -> &'static str {
    match status {
        CcleanerRuleEstimateStatus::Complete => "Complete",
        CcleanerRuleEstimateStatus::Partial => "Partial",
        CcleanerRuleEstimateStatus::Missing => "Missing",
        CcleanerRuleEstimateStatus::Skipped => "Skipped",
    }
}

fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut size = bytes as f64;
    let mut unit = 0usize;
    while size >= 1024.0 && unit + 1 < UNITS.len() {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} B", bytes)
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}
