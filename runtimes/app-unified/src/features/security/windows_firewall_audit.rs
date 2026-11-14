use app_core::kudu_firewall_audit::{
    firewall_rule_is_actionable, FirewallAction, FirewallApplyReport, FirewallIssue,
    FirewallProfile, FirewallRisk, FirewallRule, FirewallScanReport, KuduFirewallAuditProvider,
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
    pub(super) fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
        let scan_result = self
            .scan_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match scan_result {
            Some(Ok(Ok(report))) => {
                self.history_events.push((
                    crate::language::text(language, "firewall_history_scan_action").to_owned(),
                    crate::language::text(language, "firewall_history_target").to_owned(),
                    crate::language::text(language, "firewall_history_scan_summary")
                        .replace("{total}", &report.total_count.to_string())
                        .replace(
                            "{high}",
                            &report
                                .rules
                                .iter()
                                .filter(|rule| rule.risk == FirewallRisk::High)
                                .count()
                                .to_string(),
                        )
                        .replace(
                            "{medium}",
                            &report
                                .rules
                                .iter()
                                .filter(|rule| rule.risk == FirewallRisk::Medium)
                                .count()
                                .to_string(),
                        ),
                ));
                self.report = Some(report);
                self.scan_receiver = None;
            }
            Some(Ok(Err(error))) => {
                self.history_events.push((
                    crate::language::text(language, "firewall_history_scan_action").to_owned(),
                    crate::language::text(language, "firewall_history_target").to_owned(),
                    crate::language::text(language, "firewall_history_scan_failed")
                        .replace("{error}", &error),
                ));
                self.error = Some(error);
                self.scan_receiver = None;
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                let error = crate::language::text(language, "firewall_scan_stopped").to_owned();
                self.history_events.push((
                    crate::language::text(language, "firewall_history_scan_action").to_owned(),
                    crate::language::text(language, "firewall_history_target").to_owned(),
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
                let action = firewall_action_label(self.applying_action.take(), language);
                self.history_events.push((
                    action.to_owned(),
                    crate::language::text(language, "firewall_history_target").to_owned(),
                    crate::language::text(language, "firewall_history_apply_summary")
                        .replace("{succeeded}", &result.succeeded.to_string())
                        .replace("{failed}", &result.failed.to_string()),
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
                let action = firewall_action_label(self.applying_action.take(), language);
                self.history_events.push((
                    action.to_owned(),
                    crate::language::text(language, "firewall_history_target").to_owned(),
                    crate::language::text(language, "firewall_history_apply_failed")
                        .replace("{error}", &error),
                ));
                self.error = Some(error);
                self.applying_names.clear();
                self.apply_receiver = None;
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                let action = firewall_action_label(self.applying_action.take(), language);
                let error = crate::language::text(language, "firewall_apply_stopped").to_owned();
                self.history_events.push((
                    action.to_owned(),
                    crate::language::text(language, "firewall_history_target").to_owned(),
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

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        host_busy: bool,
        language: crate::language::Language,
    ) {
        let text = |key| crate::language::text(language, key);
        if !host_busy && !self.scan_attempted && self.scan_receiver.is_none() {
            self.start_scan();
        }
        ui.label(text("firewall_description"));
        let busy = host_busy || self.is_busy();
        if self.scan_receiver.is_some() {
            crate::loading(ui, text("firewall_scan_loading"));
        }
        if self.apply_receiver.is_some() {
            crate::loading(ui, text("firewall_apply_loading"));
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!busy, egui::Button::new(text("firewall_scan")))
                .clicked()
            {
                self.start_scan();
            }
        });
        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(result) = &self.apply_result {
            ui.label(
                text("firewall_apply_summary")
                    .replace("{succeeded}", &result.succeeded.to_string())
                    .replace("{failed}", &result.failed.to_string()),
            );
            for failure in &result.errors {
                ui.colored_label(
                    app_material::error(),
                    text("firewall_apply_failure_detail")
                        .replace("{name}", &failure.display_name)
                        .replace("{error}", &failure.reason),
                );
            }
        }
        if let Some(report) = &self.report {
            self.show_report(ui, report.clone(), busy, language);
        }
        self.show_confirmation(ui, host_busy, language);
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

    fn show_report(
        &mut self,
        ui: &mut egui::Ui,
        report: FirewallScanReport,
        busy: bool,
        language: crate::language::Language,
    ) {
        let text = |key| crate::language::text(language, key);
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
        ui.label(
            text("firewall_summary")
                .replace("{total}", &report.rules.len().to_string())
                .replace("{high}", &high.to_string())
                .replace("{medium}", &medium.to_string()),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(text("firewall_stale_count").replace("{}", &stale.to_string()));
            ui.label(text("firewall_unsigned_count").replace("{}", &unsigned.to_string()));
            ui.label(text("firewall_broad_scope_count").replace("{}", &broad_scope.to_string()));
        });
        if report.truncated {
            ui.colored_label(app_material::error(), text("firewall_truncated"));
        }
        for warning in &report.warnings {
            ui.colored_label(app_material::error(), warning);
        }
        ui.horizontal_wrapped(|ui| {
            ui.vertical(|ui| {
                ui.small(text("firewall_search"));
                ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text(text("firewall_search_hint"))
                        .desired_width(240.0),
                );
            });
            ui.vertical(|ui| {
                ui.small(text("firewall_risk"));
                egui::ComboBox::from_id_salt("unified_firewall_risk_filter")
                    .selected_text(firewall_risk_label(language, self.risk_filter))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.risk_filter, None, text("firewall_risk_all"));
                        ui.selectable_value(
                            &mut self.risk_filter,
                            Some(FirewallRisk::High),
                            text("firewall_risk_high"),
                        );
                        ui.selectable_value(
                            &mut self.risk_filter,
                            Some(FirewallRisk::Medium),
                            text("firewall_risk_medium"),
                        );
                        ui.selectable_value(
                            &mut self.risk_filter,
                            Some(FirewallRisk::Low),
                            text("firewall_risk_low"),
                        );
                    });
            });
            ui.vertical(|ui| {
                ui.small(text("firewall_program_path"));
                egui::ComboBox::from_id_salt("unified_firewall_program_filter")
                    .selected_text(program_filter_label(language, self.program_filter))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.program_filter,
                            ProgramFilter::All,
                            text("firewall_program_all"),
                        );
                        ui.selectable_value(
                            &mut self.program_filter,
                            ProgramFilter::WithProgram,
                            text("firewall_program_with_path"),
                        );
                        ui.selectable_value(
                            &mut self.program_filter,
                            ProgramFilter::WithoutProgram,
                            text("firewall_program_without_path"),
                        );
                        ui.selectable_value(
                            &mut self.program_filter,
                            ProgramFilter::Stale,
                            text("firewall_program_stale_path"),
                        );
                    });
            });
        });
        if builtin > 0 {
            ui.checkbox(
                &mut self.show_builtin,
                text("firewall_show_system_rules").replace("{}", &builtin.to_string()),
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
            ui.label(
                text("firewall_matched_selected")
                    .replace("{matched}", &visible.len().to_string())
                    .replace("{selected}", &self.selected.len().to_string())
                    .replace("{total}", &report.rules.len().to_string()),
            );
            if ui
                .add_enabled(
                    !busy && !report.truncated && stale > 0,
                    egui::Button::new(
                        text("firewall_select_stale").replace("{}", &stale.to_string()),
                    ),
                )
                .clicked()
            {
                self.selected = recommended_stale_selection(&report);
            }
            if ui
                .add_enabled(
                    !busy && !report.truncated,
                    egui::Button::new(text("firewall_select_visible_actionable")),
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
            if ui.button(text("firewall_clear_selection")).clicked() {
                self.selected.clear();
            }
        });
        egui::ScrollArea::vertical()
            .max_height(440.0)
            .show(ui, |ui| {
                let mut rendered = 0usize;
                for (risk, label) in [
                    (FirewallRisk::High, text("firewall_group_high")),
                    (FirewallRisk::Medium, text("firewall_group_medium")),
                    (FirewallRisk::Low, text("firewall_group_low")),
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
                        self.show_rule(ui, rule, &report, &name_counts, busy, language);
                        rendered += 1;
                    }
                }
            });
        if visible.len() > self.shown && ui.button(text("firewall_load_more")).clicked() {
            self.shown = self.shown.saturating_add(100);
        }
        ui.horizontal(|ui| {
            let can_apply = !busy && !report.truncated && !self.selected.is_empty();
            if ui
                .add_enabled(
                    can_apply,
                    egui::Button::new(text("firewall_disable_selected")),
                )
                .clicked()
            {
                self.confirm_action = Some(FirewallAction::Disable);
            }
            if ui
                .add_enabled(
                    can_apply,
                    egui::Button::new(text("firewall_delete_selected")),
                )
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
        language: crate::language::Language,
    ) {
        let text = |key| crate::language::text(language, key);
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
                    RichText::new(firewall_risk_badge_label(language, rule.risk)).color(color),
                );
                ui.strong(&rule.input.display_name);
                if rule.builtin {
                    ui.label(text("firewall_system_managed_rule"));
                }
                if name_counts.get(rule.input.name.as_str()) != Some(&1) {
                    ui.label(text("firewall_duplicate_name"));
                }
            });
            ui.label(format!(
                "{} {}",
                text("firewall_issues"),
                rule.issues
                    .iter()
                    .map(|issue| firewall_issue_label(language, *issue))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
            ui.monospace(format!(
                "{}: {}",
                text("firewall_program"),
                if rule.input.program_resolved.is_empty() {
                    text("firewall_any_program")
                } else {
                    &rule.input.program_resolved
                }
            ));
            ui.label(
                text("firewall_rule_scope")
                    .replace("{protocol}", &rule.input.protocol)
                    .replace("{local_port}", &rule.input.local_port)
                    .replace("{remote_address}", &rule.input.remote_address)
                    .replace(
                        "{profiles}",
                        &rule
                            .input
                            .profiles
                            .iter()
                            .map(|profile| firewall_profile_label(language, *profile).to_owned())
                            .collect::<Vec<_>>()
                            .join("/"),
                    ),
            );
        });
    }

    fn show_confirmation(
        &mut self,
        ui: &mut egui::Ui,
        host_busy: bool,
        language: crate::language::Language,
    ) {
        let text = |key| crate::language::text(language, key);
        if let Some(action) = self.confirm_action {
            let mut open = true;
            egui::Window::new(text("firewall_confirmation_title"))
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    ui.label(
                        text("firewall_confirmation_summary")
                            .replace("{action}", firewall_action_verb(language, action))
                            .replace("{count}", &self.selected.len().to_string()),
                    );
                    if action == FirewallAction::Delete {
                        ui.colored_label(app_material::error(), text("firewall_delete_warning"));
                    }
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(!host_busy, egui::Button::new(text("confirm")))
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
                        if ui.button(text("cancel")).clicked() {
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
fn firewall_action_label(
    action: Option<FirewallAction>,
    language: crate::language::Language,
) -> &'static str {
    match action {
        Some(FirewallAction::Disable) => {
            crate::language::text(language, "firewall_history_disable")
        }
        Some(FirewallAction::Delete) => crate::language::text(language, "firewall_history_delete"),
        None => crate::language::text(language, "firewall_history_change"),
    }
}

fn firewall_risk_label(
    language: crate::language::Language,
    risk: Option<FirewallRisk>,
) -> &'static str {
    let key = match risk {
        Some(FirewallRisk::High) => "firewall_risk_high",
        Some(FirewallRisk::Medium) => "firewall_risk_medium",
        Some(FirewallRisk::Low) => "firewall_risk_low",
        None => "firewall_risk_all",
    };
    crate::language::text(language, key)
}

fn firewall_risk_badge_label(
    language: crate::language::Language,
    risk: FirewallRisk,
) -> &'static str {
    let key = match risk {
        FirewallRisk::High => "firewall_badge_high",
        FirewallRisk::Medium => "firewall_badge_medium",
        FirewallRisk::Low => "firewall_badge_low",
    };
    crate::language::text(language, key)
}

fn program_filter_label(
    language: crate::language::Language,
    filter: ProgramFilter,
) -> &'static str {
    let key = match filter {
        ProgramFilter::All => "firewall_program_all",
        ProgramFilter::WithProgram => "firewall_program_with_path",
        ProgramFilter::WithoutProgram => "firewall_program_without_path",
        ProgramFilter::Stale => "firewall_program_stale_path",
    };
    crate::language::text(language, key)
}

fn firewall_issue_label(language: crate::language::Language, issue: FirewallIssue) -> &'static str {
    let key = match issue {
        FirewallIssue::Stale => "firewall_issue_stale",
        FirewallIssue::Unsigned => "firewall_issue_unsigned",
        FirewallIssue::BroadScope => "firewall_issue_broad_scope",
        FirewallIssue::AnyRemote => "firewall_issue_any_remote",
    };
    crate::language::text(language, key)
}

fn firewall_profile_label(
    language: crate::language::Language,
    profile: FirewallProfile,
) -> &'static str {
    let key = match profile {
        FirewallProfile::Domain => "firewall_profile_domain",
        FirewallProfile::Private => "firewall_profile_private",
        FirewallProfile::Public => "firewall_profile_public",
        FirewallProfile::Any => "firewall_profile_any",
    };
    crate::language::text(language, key)
}

fn firewall_action_verb(
    language: crate::language::Language,
    action: FirewallAction,
) -> &'static str {
    match action {
        FirewallAction::Disable => crate::language::text(language, "firewall_action_disable"),
        FirewallAction::Delete => crate::language::text(language, "firewall_action_delete"),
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
