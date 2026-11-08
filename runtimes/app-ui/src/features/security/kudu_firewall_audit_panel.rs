use app_core::kudu_firewall_audit::{
    firewall_rule_is_actionable, FirewallAction, FirewallApplyReport, FirewallIssue, FirewallRisk,
    FirewallRule, FirewallScanReport, KuduFirewallAuditProvider,
};
use crate::responsive_layout;
use eframe::egui::{self, Color32, RichText};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

type ScanResult = Result<FirewallScanReport, String>;
type ApplyResult = Result<FirewallApplyReport, String>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ProgramFilter {
    All,
    WithProgram,
    WithoutProgram,
    Stale,
}

pub struct KuduFirewallAuditPanel {
    provider: Arc<dyn KuduFirewallAuditProvider>,
    report: Option<FirewallScanReport>,
    scan_receiver: Option<mpsc::Receiver<ScanResult>>,
    apply_receiver: Option<mpsc::Receiver<ApplyResult>>,
    applying_names: BTreeSet<String>,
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
}

impl KuduFirewallAuditPanel {
    pub fn new(provider: Arc<dyn KuduFirewallAuditProvider>) -> Self {
        Self {
            provider,
            report: None,
            scan_receiver: None,
            apply_receiver: None,
            applying_names: BTreeSet::new(),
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
        }
    }

    pub fn is_busy(&self) -> bool {
        self.scan_receiver.is_some() || self.apply_receiver.is_some()
    }

    pub fn refresh_on_entry(&mut self) {
        if self.is_busy() {
            return;
        }
        self.scan_attempted = false;
        self.start_scan();
    }

    pub fn poll(&mut self, context: &egui::Context) {
        let scan_result = self
            .scan_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match scan_result {
            Some(Ok(Ok(report))) => {
                self.report = Some(report);
                self.scan_receiver = None;
            }
            Some(Ok(Err(error))) => {
                self.error = Some(error);
                self.scan_receiver = None;
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.error = Some("防火墙扫描任务意外结束。".to_owned());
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
                if let Some(report) = self.report.as_mut() {
                    prune_completed_firewall_actions(report, &self.applying_names, &result.errors);
                }
                self.applying_names.clear();
                self.apply_result = Some(result);
                self.apply_receiver = None;
                self.selected.clear();
            }
            Some(Ok(Err(error))) => {
                self.error = Some(error);
                self.applying_names.clear();
                self.apply_receiver = None;
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.error = Some("防火墙处置任务意外结束。".to_owned());
                self.applying_names.clear();
                self.apply_receiver = None;
            }
            Some(Err(mpsc::TryRecvError::Empty)) => {
                context.request_repaint_after(Duration::from_millis(100));
            }
            None => {}
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        if !host_busy && !self.scan_attempted && self.scan_receiver.is_none() {
            self.start_scan();
        }
        ui.label("审查启用的入站允许规则及其程序路径、签名和网络范围。禁用或删除前会重新核对规则；删除无法由本页面恢复。");
        let busy = host_busy || self.is_busy();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!busy, egui::Button::new("扫描防火墙规则"))
                .clicked()
            {
                self.start_scan();
            }
        });
        if let Some(error) = &self.error {
            ui.colored_label(crate::material::error(), error);
        }
        if let Some(result) = &self.apply_result {
            ui.label(format!(
                "处置完成：成功 {} 条，失败 {} 条。成功项已从当前列表移除。",
                result.succeeded, result.failed
            ));
            for failure in &result.errors {
                ui.colored_label(
                    crate::material::error(),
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
            "入站允许规则 {} 条 · 高风险 {} 条 · 中风险 {} 条",
            report.rules.len(),
            high,
            medium
        ));
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("失效程序 {stale}"));
            ui.label(format!("无签名 {unsigned}"));
            ui.label(format!("公共网络范围过宽 {broad_scope}"));
        });
        if report.truncated {
            ui.colored_label(
                crate::material::error(),
                "扫描结果不完整，已禁止处置。请解决读取问题后重试。",
            );
        }
        for warning in &report.warnings {
            ui.colored_label(crate::material::error(), warning);
        }
        responsive_layout::field_row(ui, |ui| {
            responsive_layout::field_group(ui, "搜索", 220.0, |ui, width| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text("搜索规则、分组或程序")
                        .desired_width(width.min(260.0)),
                );
            });
            responsive_layout::field_group(ui, "风险", 100.0, |ui, width| {
                egui::ComboBox::from_id_source("kudu_firewall_risk_filter")
                    .width(width.min(140.0))
                    .selected_text(match self.risk_filter {
                        Some(FirewallRisk::High) => "高风险",
                        Some(FirewallRisk::Medium) => "中风险",
                        Some(FirewallRisk::Low) => "低风险",
                        None => "全部风险",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.risk_filter, None, "全部风险");
                        ui.selectable_value(&mut self.risk_filter, Some(FirewallRisk::High), "高风险");
                        ui.selectable_value(
                            &mut self.risk_filter,
                            Some(FirewallRisk::Medium),
                            "中风险",
                        );
                        ui.selectable_value(&mut self.risk_filter, Some(FirewallRisk::Low), "低风险");
                    });
            });
            responsive_layout::field_group(ui, "程序路径", 110.0, |ui, width| {
                egui::ComboBox::from_id_source("kudu_firewall_program_filter")
                    .width(width.min(160.0))
                    .selected_text(match self.program_filter {
                        ProgramFilter::All => "全部程序",
                        ProgramFilter::WithProgram => "有程序路径",
                        ProgramFilter::WithoutProgram => "无程序路径",
                        ProgramFilter::Stale => "失效程序路径",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.program_filter, ProgramFilter::All, "全部程序");
                        ui.selectable_value(
                            &mut self.program_filter,
                            ProgramFilter::WithProgram,
                            "有程序路径",
                        );
                        ui.selectable_value(
                            &mut self.program_filter,
                            ProgramFilter::WithoutProgram,
                            "无程序路径",
                        );
                        ui.selectable_value(
                            &mut self.program_filter,
                            ProgramFilter::Stale,
                            "失效程序路径",
                        );
                    });
            });
        });
        if builtin > 0 {
            ui.checkbox(&mut self.show_builtin, format!("显示系统规则 {builtin}"));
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
                "匹配 {} 条 · 已选择 {}/{} 条",
                visible.len(),
                self.selected.len(),
                report.rules.len()
            ));
            if ui
                .add_enabled(
                    !busy && !report.truncated && stale > 0,
                    egui::Button::new(format!("选择失效路径 {stale}")),
                )
                .clicked()
            {
                self.selected = recommended_stale_selection(&report);
            }
            if ui
                .add_enabled(
                    !busy && !report.truncated,
                    egui::Button::new("选择可见风险项"),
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
            if ui.button("清除选择").clicked() {
                self.selected.clear();
            }
        });
        egui::ScrollArea::vertical()
            .max_height(440.0)
            .show(ui, |ui| {
                let mut rendered = 0usize;
                for (risk, label) in [
                    (FirewallRisk::High, "高风险规则"),
                    (FirewallRisk::Medium, "中风险规则"),
                    (FirewallRisk::Low, "低风险规则"),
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
        if visible.len() > self.shown && ui.button("加载更多").clicked() {
            self.shown = self.shown.saturating_add(100);
        }
        ui.horizontal(|ui| {
            let can_apply = !busy && !report.truncated && !self.selected.is_empty();
            if ui
                .add_enabled(can_apply, egui::Button::new("禁用所选规则"))
                .clicked()
            {
                self.confirm_action = Some(FirewallAction::Disable);
            }
            if ui
                .add_enabled(can_apply, egui::Button::new("删除所选规则"))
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
                    FirewallRisk::High => crate::material::error(),
                    FirewallRisk::Medium => Color32::from_rgb(160, 93, 0),
                    FirewallRisk::Low => Color32::from_rgb(31, 111, 67),
                };
                ui.label(
                    RichText::new(match rule.risk {
                        FirewallRisk::High => "高风险",
                        FirewallRisk::Medium => "中风险",
                        FirewallRisk::Low => "低风险",
                    })
                    .color(color),
                );
                ui.strong(&rule.input.display_name);
                if rule.builtin {
                    ui.label("系统/托管规则");
                }
                if name_counts.get(rule.input.name.as_str()) != Some(&1) {
                    ui.label("重名规则不可处置");
                }
            });
            ui.label(format!(
                "问题：{}",
                rule.issues
                    .iter()
                    .map(|issue| match issue {
                        FirewallIssue::Stale => "程序路径失效",
                        FirewallIssue::Unsigned => "签名无效或缺失",
                        FirewallIssue::BroadScope => "公共网络范围过宽",
                        FirewallIssue::AnyRemote => "允许所有远程地址",
                    })
                    .collect::<Vec<_>>()
                    .join("、")
            ));
            ui.monospace(format!(
                "程序：{}",
                if rule.input.program_resolved.is_empty() {
                    "任意"
                } else {
                    &rule.input.program_resolved
                }
            ));
            ui.label(format!(
                "协议 {} · 本地端口 {} · 远程地址 {} · 配置 {}",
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
            egui::Window::new("确认防火墙规则处置")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    ui.label(format!(
                        "将{}所选 {} 条防火墙规则。",
                        if action == FirewallAction::Disable {
                            "禁用"
                        } else {
                            "删除"
                        },
                        self.selected.len()
                    ));
                    if action == FirewallAction::Delete {
                        ui.colored_label(
                            crate::material::error(),
                            "删除后无法由本页面恢复，建议优先禁用。",
                        );
                    }
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(!host_busy, egui::Button::new("确认执行"))
                            .clicked()
                        {
                            if let Some(snapshot) = self.report.clone() {
                                let selected = self.selected.iter().cloned().collect::<Vec<_>>();
                                self.applying_names = selected.iter().cloned().collect();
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
                        if ui.button("取消").clicked() {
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

#[cfg(test)]
mod tests {
    use super::{
        firewall_rule_matches_filters, prune_completed_firewall_actions,
        recommended_stale_selection, ProgramFilter,
    };
    use app_core::kudu_firewall_audit::{
        classify_firewall_rule, prepare_firewall_actions, FirewallApplyFailure, FirewallIssue,
        FirewallProfile, FirewallRisk, FirewallRuleInput, FirewallScanReport, FirewallSignature,
    };
    use std::collections::BTreeSet;

    fn rule_input(name: &str) -> FirewallRuleInput {
        FirewallRuleInput {
            name: name.to_owned(),
            display_name: format!("Display {name}"),
            description: String::new(),
            group: "Vendor Group".to_owned(),
            profiles: vec![FirewallProfile::Private],
            protocol: "TCP".to_owned(),
            local_port: "443".to_owned(),
            remote_address: "Any".to_owned(),
            program: String::new(),
            program_resolved: String::new(),
            program_exists: false,
            signature: FirewallSignature::NotApplicable,
            is_system_path: false,
            is_managed: false,
            enabled: true,
        }
    }

    fn stale_rule(name: &str, builtin: bool) -> app_core::kudu_firewall_audit::FirewallRule {
        let mut input = rule_input(name);
        input.program_resolved = format!("C:\\Apps\\{name}.exe");
        input.program_exists = false;
        input.is_system_path = builtin;
        classify_firewall_rule(input)
    }

    #[test]
    fn filters_match_legacy_builtin_program_risk_and_search_behavior() {
        let stale_builtin = stale_rule("stale-system", true);
        let regular = classify_firewall_rule({
            let mut input = rule_input("vendor-rule");
            input.display_name = "Vendor Display".to_owned();
            input.program_resolved = "C:\\Apps\\vendor.exe".to_owned();
            input.program_exists = true;
            input.group = "Vendor Network".to_owned();
            input.remote_address = "Any".to_owned();
            input.profiles = vec![FirewallProfile::Public];
            input.signature = FirewallSignature::Unsigned;
            input
        });
        let non_stale_builtin = classify_firewall_rule({
            let mut input = rule_input("builtin");
            input.is_managed = true;
            input
        });
        assert!(firewall_rule_matches_filters(
            &stale_builtin,
            "",
            None,
            ProgramFilter::Stale,
            false
        ));
        assert!(!firewall_rule_matches_filters(
            &non_stale_builtin,
            "",
            None,
            ProgramFilter::All,
            false
        ));
        assert!(firewall_rule_matches_filters(
            &non_stale_builtin,
            "",
            None,
            ProgramFilter::All,
            true
        ));
        assert!(firewall_rule_matches_filters(
            &regular,
            "vendor network",
            Some(FirewallRisk::Medium),
            ProgramFilter::WithProgram,
            true
        ));
        assert!(!firewall_rule_matches_filters(
            &regular,
            "description-only",
            None,
            ProgramFilter::All,
            true
        ));
    }

    #[test]
    fn recommended_selection_includes_all_unique_stale_builtins_above_one_hundred() {
        let mut rules = vec![stale_rule("builtin-stale", true)];
        rules.extend((0..101).map(|index| stale_rule(&format!("stale-{index}"), false)));
        rules.push(stale_rule("stale-0", false));
        let report = FirewallScanReport {
            total_count: rules.len(),
            rules,
            ..Default::default()
        };
        let selected = recommended_stale_selection(&report);
        assert_eq!(selected.len(), 101);
        assert!(selected.contains("builtin-stale"));
        assert!(selected.contains("stale-100"));
        assert!(!selected.contains("stale-0"));
        let selected_names = selected.into_iter().collect::<Vec<_>>();
        let prepared = prepare_firewall_actions(&report, &selected_names).unwrap();
        assert_eq!(prepared.len(), 101);
    }

    #[test]
    fn pruning_keeps_failed_selected_rules_and_unselected_rules() {
        let first = classify_firewall_rule({
            let mut input = rule_input("delete-success");
            input.remote_address = "Any".to_owned();
            input
        });
        let failed = classify_firewall_rule({
            let mut input = rule_input("disable-failed");
            input.remote_address = "Any".to_owned();
            input
        });
        let untouched = classify_firewall_rule({
            let mut input = rule_input("untouched");
            input.remote_address = "Any".to_owned();
            input
        });
        let mut report = FirewallScanReport {
            total_count: 3,
            rules: vec![first, failed, untouched],
            ..Default::default()
        };
        let requested = ["delete-success".to_owned(), "disable-failed".to_owned()]
            .into_iter()
            .collect::<BTreeSet<_>>();
        prune_completed_firewall_actions(
            &mut report,
            &requested,
            &[FirewallApplyFailure {
                name: "disable-failed".to_owned(),
                display_name: "Failed rule".to_owned(),
                reason: "blocked".to_owned(),
            }],
        );
        assert_eq!(report.total_count, 2);
        assert_eq!(
            report
                .rules
                .iter()
                .map(|rule| rule.input.name.as_str())
                .collect::<Vec<_>>(),
            vec!["disable-failed", "untouched"]
        );
        assert!(report.rules[0].issues.contains(&FirewallIssue::AnyRemote));
    }
}
