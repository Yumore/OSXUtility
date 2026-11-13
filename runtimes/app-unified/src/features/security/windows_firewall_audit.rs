use app_core::kudu_firewall_audit::{
    firewall_rule_is_actionable, FirewallAction, FirewallApplyReport, FirewallIssue, FirewallRisk,
    FirewallRule, FirewallScanReport, KuduFirewallAuditProvider,
};
use eframe::egui::{self, Color32, RichText};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{mpsc, Arc};
use std::thread;
#[cfg(windows)]
use std::time::Duration;

type ScanResult = Result<FirewallScanReport, String>;
type ApplyResult = Result<FirewallApplyReport, String>;
#[cfg(windows)]
type HistoryEvent = (String, String, String);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ProgramFilter {
    All,
    WithProgram,
    WithoutProgram,
    Stale,
}

pub(super) struct KuduFirewallAuditPanel {
    provider: Arc<dyn KuduFirewallAuditProvider>,
    report: Option<FirewallScanReport>,
    scan_receiver: Option<mpsc::Receiver<ScanResult>>,
    apply_receiver: Option<mpsc::Receiver<ApplyResult>>,
    applying_names: BTreeSet<String>,
    applying_action: Option<FirewallAction>,
    apply_result: Option<FirewallApplyReport>,
    error: Option<String>,
    search: String,
    risk_filter: Option<FirewallRisk>,
    program_filter: ProgramFilter,
    show_builtin: bool,
    selected: BTreeSet<String>,
    confirm_action: Option<FirewallAction>,
    shown: usize,
    scan_attempted: bool,
    #[cfg(windows)]
    history_events: Vec<HistoryEvent>,
}

impl KuduFirewallAuditPanel {
    #[cfg(windows)]
    pub(super) fn new(provider: Arc<dyn KuduFirewallAuditProvider>) -> Self {
        Self {
            provider,
            report: None,
            scan_receiver: None,
            apply_receiver: None,
            applying_names: BTreeSet::new(),
            applying_action: None,
            apply_result: None,
            error: None,
            search: String::new(),
            risk_filter: None,
            program_filter: ProgramFilter::All,
            show_builtin: false,
            selected: BTreeSet::new(),
            confirm_action: None,
            shown: 100,
            scan_attempted: false,
            #[cfg(windows)]
            history_events: Vec::new(),
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.scan_receiver.is_some() || self.apply_receiver.is_some()
    }

    #[cfg(windows)]
    pub(super) fn refresh_on_entry(&mut self, host_busy: bool) {
        if self.is_busy() {
            return;
        }
        self.scan_attempted = false;
        if !host_busy {
            self.start_scan();
        }
    }

    #[cfg(windows)]
    pub(super) fn take_history_event(&mut self) -> Option<HistoryEvent> {
        if self.history_events.is_empty() {
            None
        } else {
            Some(self.history_events.remove(0))
        }
    }

    #[cfg(windows)]
    pub(super) fn poll(&mut self, context: &egui::Context) {
        let scan_result = self
            .scan_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match scan_result {
            Some(Ok(Ok(report))) => {
                self.history_events.push((
                    "Scan Windows Firewall Rules".to_owned(),
                    "Windows Firewall".to_owned(),
                    format!(
                        "Scanned {} rules; {} high-risk and {} medium-risk.",
                        report.total_count,
                        report
                            .rules
                            .iter()
                            .filter(|rule| rule.risk == FirewallRisk::High)
                            .count(),
                        report
                            .rules
                            .iter()
                            .filter(|rule| rule.risk == FirewallRisk::Medium)
                            .count()
                    ),
                ));
                self.report = Some(report);
                self.scan_receiver = None;
            }
            Some(Ok(Err(error))) => {
                self.history_events.push((
                    "Scan Windows Firewall Rules".to_owned(),
                    "Windows Firewall".to_owned(),
                    format!("Firewall scan failed: {error}"),
                ));
                self.error = Some(error);
                self.scan_receiver = None;
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                let error = "The Windows Firewall scan stopped unexpectedly.".to_owned();
                self.history_events.push((
                    "Scan Windows Firewall Rules".to_owned(),
                    "Windows Firewall".to_owned(),
                    error.clone(),
                ));
                self.error = Some(error);
                self.scan_receiver = None;
            }
            Some(Err(mpsc::TryRecvError::Empty)) => {
                context.request_repaint_after(Duration::from_millis(100));
            }
            None => {}
        }

        let apply_result = self
            .apply_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match apply_result {
            Some(Ok(Ok(result))) => {
                let action = firewall_action_label(self.applying_action.take());
                self.history_events.push((
                    action.to_owned(),
                    "Windows Firewall".to_owned(),
                    format!(
                        "Changed {} rule(s); {} failed.",
                        result.succeeded, result.failed
                    ),
                ));
                if let Some(report) = self.report.as_mut() {
                    prune_completed_firewall_actions(report, &self.applying_names, &result.errors);
                }
                self.applying_names.clear();
                self.apply_result = Some(result);
                self.apply_receiver = None;
                self.selected.clear();
            }
            Some(Ok(Err(error))) => {
                let action = firewall_action_label(self.applying_action.take());
                self.history_events.push((
                    action.to_owned(),
                    "Windows Firewall".to_owned(),
                    format!("Firewall action failed: {error}"),
                ));
                self.error = Some(error);
                self.applying_names.clear();
                self.apply_receiver = None;
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                let action = firewall_action_label(self.applying_action.take());
                let error = "The Windows Firewall action stopped unexpectedly.".to_owned();
                self.history_events.push((
                    action.to_owned(),
                    "Windows Firewall".to_owned(),
                    error.clone(),
                ));
                self.error = Some(error);
                self.applying_names.clear();
                self.apply_receiver = None;
            }
            Some(Err(mpsc::TryRecvError::Empty)) => {
                context.request_repaint_after(Duration::from_millis(100));
            }
            None => {}
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        if !host_busy && !self.scan_attempted && self.scan_receiver.is_none() {
            self.start_scan();
        }
        ui.label("Review enabled inbound allow rules, program paths, signatures, and network scope. Rules are revalidated before changes; deleted rules cannot be restored here.");
        let busy = host_busy || self.is_busy();
        if self.scan_receiver.is_some() {
            crate::loading(ui, "Scanning Windows Firewall rules...");
        }
        if self.apply_receiver.is_some() {
            crate::loading(ui, "Applying Windows Firewall changes...");
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!busy, egui::Button::new("Scan firewall rules"))
                .clicked()
            {
                self.start_scan();
            }
        });
        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(result) = &self.apply_result {
            ui.label(format!(
                "{} firewall rules changed; {} failed. Successful rules were removed from this report.",
                result.succeeded, result.failed
            ));
            for failure in &result.errors {
                ui.colored_label(
                    app_material::error(),
                    format!("{}：{}", failure.display_name, failure.reason),
                );
            }
        }
        if let Some(report) = &self.report {
            self.show_report(ui, report.clone(), busy);
        }
        self.show_confirmation(ui, host_busy);
    }

    fn start_scan(&mut self) {
        if self.is_busy() {
            return;
        }
        self.error = None;
        self.apply_result = None;
        self.report = None;
        self.applying_names.clear();
        self.selected.clear();
        self.confirm_action = None;
        self.shown = 100;
        self.scan_attempted = true;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.scan_receiver = Some(receiver);
        thread::spawn(move || {
            let _ = sender.send(provider.scan());
        });
    }

    fn show_report(&mut self, ui: &mut egui::Ui, report: FirewallScanReport, busy: bool) {
        let mut name_counts = BTreeMap::new();
        for rule in &report.rules {
            *name_counts
                .entry(rule.input.name.as_str())
                .or_insert(0usize) += 1;
        }
        let high = report
            .rules
            .iter()
            .filter(|rule| rule.risk == FirewallRisk::High)
            .count();
        let medium = report
            .rules
            .iter()
            .filter(|rule| rule.risk == FirewallRisk::Medium)
            .count();
        let stale = report
            .rules
            .iter()
            .filter(|rule| rule.issues.contains(&FirewallIssue::Stale))
            .count();
        let unsigned = report
            .rules
            .iter()
            .filter(|rule| rule.issues.contains(&FirewallIssue::Unsigned))
            .count();
        let broad_scope = report
            .rules
            .iter()
            .filter(|rule| rule.issues.contains(&FirewallIssue::BroadScope))
            .count();
        let builtin = report
            .rules
            .iter()
            .filter(|rule| rule.builtin && !rule.issues.contains(&FirewallIssue::Stale))
            .count();
        ui.label(format!(
            "Enabled inbound allow rules {} · high risk {} · medium risk {}",
            report.rules.len(),
            high,
            medium
        ));
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("Stale program paths {stale}"));
            ui.label(format!("Unsigned programs {unsigned}"));
            ui.label(format!("Broad public scope {broad_scope}"));
        });
        if report.truncated {
            ui.colored_label(
                app_material::error(),
                "The scan is incomplete, so changes are disabled. Resolve the warnings and rescan.",
            );
        }
        for warning in &report.warnings {
            ui.colored_label(app_material::error(), warning);
        }
        ui.horizontal_wrapped(|ui| {
            ui.vertical(|ui| {
                ui.small("Search");
                ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text("Rule, group, or program")
                        .desired_width(240.0),
                );
            });
            ui.vertical(|ui| {
                ui.small("Risk");
                egui::ComboBox::from_id_salt("unified_firewall_risk_filter")
                    .selected_text(match self.risk_filter {
                        Some(FirewallRisk::High) => "High",
                        Some(FirewallRisk::Medium) => "Medium",
                        Some(FirewallRisk::Low) => "Low",
                        None => "All risks",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.risk_filter, None, "All risks");
                        ui.selectable_value(
                            &mut self.risk_filter,
                            Some(FirewallRisk::High),
                            "High",
                        );
                        ui.selectable_value(
                            &mut self.risk_filter,
                            Some(FirewallRisk::Medium),
                            "Medium",
                        );
                        ui.selectable_value(&mut self.risk_filter, Some(FirewallRisk::Low), "Low");
                    });
            });
            ui.vertical(|ui| {
                ui.small("Program path");
                egui::ComboBox::from_id_salt("unified_firewall_program_filter")
                    .selected_text(match self.program_filter {
                        ProgramFilter::All => "All programs",
                        ProgramFilter::WithProgram => "With path",
                        ProgramFilter::WithoutProgram => "Without path",
                        ProgramFilter::Stale => "Stale path",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.program_filter,
                            ProgramFilter::All,
                            "All programs",
                        );
                        ui.selectable_value(
                            &mut self.program_filter,
                            ProgramFilter::WithProgram,
                            "With path",
                        );
                        ui.selectable_value(
                            &mut self.program_filter,
                            ProgramFilter::WithoutProgram,
                            "Without path",
                        );
                        ui.selectable_value(
                            &mut self.program_filter,
                            ProgramFilter::Stale,
                            "Stale path",
                        );
                    });
            });
        });
        if builtin > 0 {
            ui.checkbox(
                &mut self.show_builtin,
                format!("Show system rules {builtin}"),
            );
        }

        let query = self.search.trim().to_lowercase();
        let visible = report
            .rules
            .iter()
            .filter(|rule| {
                firewall_rule_matches_filters(
                    rule,
                    &query,
                    self.risk_filter,
                    self.program_filter,
                    self.show_builtin,
                )
            })
            .collect::<Vec<_>>();
        ui.horizontal(|ui| {
            ui.label(format!(
                "Matched {} · selected {}/{}",
                visible.len(),
                self.selected.len(),
                report.rules.len()
            ));
            if ui
                .add_enabled(
                    !busy && !report.truncated && stale > 0,
                    egui::Button::new(format!("Select stale paths {stale}")),
                )
                .clicked()
            {
                self.selected = recommended_stale_selection(&report);
            }
            if ui
                .add_enabled(
                    !busy && !report.truncated,
                    egui::Button::new("Select visible actionable rules"),
                )
                .clicked()
            {
                for rule in &visible {
                    if self.selected.len() < report.rules.len()
                        && firewall_rule_is_actionable(rule)
                        && name_counts.get(rule.input.name.as_str()) == Some(&1)
                    {
                        self.selected.insert(rule.input.name.clone());
                    }
                }
            }
            if ui.button("Clear selection").clicked() {
                self.selected.clear();
            }
        });
        egui::ScrollArea::vertical()
            .max_height(440.0)
            .show(ui, |ui| {
                let mut rendered = 0usize;
                for (risk, label) in [
                    (FirewallRisk::High, "High-risk rules"),
                    (FirewallRisk::Medium, "Medium-risk rules"),
                    (FirewallRisk::Low, "Low-risk rules"),
                ] {
                    let group = visible
                        .iter()
                        .copied()
                        .filter(|rule| rule.risk == risk)
                        .collect::<Vec<_>>();
                    if group.is_empty() || rendered >= self.shown {
                        continue;
                    }
                    ui.separator();
                    ui.strong(label);
                    for rule in group.iter().take(self.shown - rendered) {
                        self.show_rule(ui, rule, &report, &name_counts, busy);
                        rendered += 1;
                    }
                }
            });
        if visible.len() > self.shown && ui.button("Load more").clicked() {
            self.shown = self.shown.saturating_add(100);
        }
        ui.horizontal(|ui| {
            let can_apply = !busy && !report.truncated && !self.selected.is_empty();
            if ui
                .add_enabled(can_apply, egui::Button::new("Disable selected rules"))
                .clicked()
            {
                self.confirm_action = Some(FirewallAction::Disable);
            }
            if ui
                .add_enabled(can_apply, egui::Button::new("Delete selected rules"))
                .clicked()
            {
                self.confirm_action = Some(FirewallAction::Delete);
            }
        });
    }

    fn show_rule(
        &mut self,
        ui: &mut egui::Ui,
        rule: &FirewallRule,
        report: &FirewallScanReport,
        name_counts: &BTreeMap<&str, usize>,
        busy: bool,
    ) {
        ui.group(|ui| {
            ui.horizontal(|ui| {
                let eligible = firewall_rule_is_actionable(rule)
                    && !report.truncated
                    && !busy
                    && name_counts.get(rule.input.name.as_str()) == Some(&1)
                    && (self.selected.len() < report.rules.len()
                        || self.selected.contains(&rule.input.name));
                let mut selected = self.selected.contains(&rule.input.name);
                if ui
                    .add_enabled(eligible, egui::Checkbox::new(&mut selected, ""))
                    .changed()
                {
                    if selected {
                        self.selected.insert(rule.input.name.clone());
                    } else {
                        self.selected.remove(&rule.input.name);
                    }
                }
                let color = match rule.risk {
                    FirewallRisk::High => app_material::error(),
                    FirewallRisk::Medium => Color32::from_rgb(160, 93, 0),
                    FirewallRisk::Low => Color32::from_rgb(31, 111, 67),
                };
                ui.label(
                    RichText::new(match rule.risk {
                        FirewallRisk::High => "High risk",
                        FirewallRisk::Medium => "Medium risk",
                        FirewallRisk::Low => "Low risk",
                    })
                    .color(color),
                );
                ui.strong(&rule.input.display_name);
                if rule.builtin {
                    ui.label("System or managed rule");
                }
                if name_counts.get(rule.input.name.as_str()) != Some(&1) {
                    ui.label("Duplicate rule name; changes are disabled");
                }
            });
            ui.label(format!(
                "Issues: {}",
                rule.issues
                    .iter()
                    .map(|issue| match issue {
                        FirewallIssue::Stale => "Program path is stale",
                        FirewallIssue::Unsigned => "Signature is invalid or missing",
                        FirewallIssue::BroadScope => "Public network scope is broad",
                        FirewallIssue::AnyRemote => "Allows all remote addresses",
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
            ui.monospace(format!(
                "Program: {}",
                if rule.input.program_resolved.is_empty() {
                    "Any"
                } else {
                    &rule.input.program_resolved
                }
            ));
            ui.label(format!(
                "Protocol {} · local ports {} · remote addresses {} · profiles {}",
                rule.input.protocol,
                rule.input.local_port,
                rule.input.remote_address,
                rule.input
                    .profiles
                    .iter()
                    .map(|profile| format!("{profile:?}"))
                    .collect::<Vec<_>>()
                    .join("/")
            ));
        });
    }

    fn show_confirmation(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        if let Some(action) = self.confirm_action {
            let mut open = true;
            egui::Window::new("Confirm firewall rule changes")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    ui.label(format!(
                        "This will {} {} selected firewall rules.",
                        if action == FirewallAction::Disable {
                            "disable"
                        } else {
                            "delete"
                        },
                        self.selected.len()
                    ));
                    if action == FirewallAction::Delete {
                        ui.colored_label(
                            app_material::error(),
                            "Deleted rules cannot be restored here. Disabling is safer.",
                        );
                    }
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(!host_busy, egui::Button::new("Confirm"))
                            .clicked()
                        {
                            if let Some(snapshot) = self.report.clone() {
                                let selected = self.selected.iter().cloned().collect::<Vec<_>>();
                                self.applying_names = selected.iter().cloned().collect();
                                self.applying_action = Some(action);
                                let provider = Arc::clone(&self.provider);
                                let (sender, receiver) = mpsc::channel();
                                self.apply_receiver = Some(receiver);
                                self.error = None;
                                self.apply_result = None;
                                thread::spawn(move || {
                                    let _ =
                                        sender.send(provider.apply(&snapshot, &selected, action));
                                });
                            }
                            self.confirm_action = None;
                        }
                        if ui.button("Cancel").clicked() {
                            self.confirm_action = None;
                        }
                    });
                });
            if !open {
                self.confirm_action = None;
            }
        }
    }
}

#[cfg(windows)]
fn firewall_action_label(action: Option<FirewallAction>) -> &'static str {
    match action {
        Some(FirewallAction::Disable) => "Disable Windows Firewall Rules",
        Some(FirewallAction::Delete) => "Delete Windows Firewall Rules",
        None => "Change Windows Firewall Rules",
    }
}

fn firewall_rule_matches_filters(
    rule: &FirewallRule,
    query: &str,
    risk_filter: Option<FirewallRisk>,
    program_filter: ProgramFilter,
    show_builtin: bool,
) -> bool {
    let stale = !rule.input.program_resolved.is_empty()
        && !rule.input.program_exists
        && rule.issues.contains(&FirewallIssue::Stale);
    if !show_builtin && rule.builtin && !stale {
        return false;
    }
    if risk_filter.is_some_and(|risk| rule.risk != risk) {
        return false;
    }
    let has_program = !rule.input.program_resolved.is_empty();
    match program_filter {
        ProgramFilter::All => {}
        ProgramFilter::WithProgram if !has_program => return false,
        ProgramFilter::WithoutProgram if has_program => return false,
        ProgramFilter::Stale if !stale => return false,
        _ => {}
    }
    query.is_empty()
        || rule.input.name.to_lowercase().contains(query)
        || rule.input.display_name.to_lowercase().contains(query)
        || rule.input.group.to_lowercase().contains(query)
        || rule.input.program_resolved.to_lowercase().contains(query)
}

fn recommended_stale_selection(report: &FirewallScanReport) -> BTreeSet<String> {
    let mut name_counts = BTreeMap::new();
    for rule in &report.rules {
        *name_counts
            .entry(rule.input.name.as_str())
            .or_insert(0usize) += 1;
    }
    report
        .rules
        .iter()
        .filter(|rule| {
            rule.issues.contains(&FirewallIssue::Stale)
                && firewall_rule_is_actionable(rule)
                && name_counts.get(rule.input.name.as_str()) == Some(&1)
        })
        .map(|rule| rule.input.name.clone())
        .collect()
}

#[cfg(windows)]
fn prune_completed_firewall_actions(
    report: &mut FirewallScanReport,
    requested_names: &BTreeSet<String>,
    failures: &[app_core::kudu_firewall_audit::FirewallApplyFailure],
) {
    let failed_names = failures
        .iter()
        .map(|failure| failure.name.as_str())
        .collect::<BTreeSet<_>>();
    report.rules.retain(|rule| {
        !requested_names.contains(&rule.input.name)
            || failed_names.contains(rule.input.name.as_str())
    });
    report.total_count = report.rules.len();
}
