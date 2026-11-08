use app_core::cancellation::CancellationToken;
use app_core::ccleaner_rule_estimate::{
    CcleanerRuleEstimateProgress, CcleanerRuleEstimateProvider, CcleanerRuleEstimateReport,
    CcleanerRuleEstimateStatus,
};
use app_core::ccleaner_rules::CcleanerRule;
use eframe::egui;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

enum WorkerMessage {
    Estimate(Result<CcleanerRuleEstimateReport, String>),
}

/// Read-only size estimate for the frozen C Cleaner Plus rule directory.
/// It is separate from cleanup preview and never removes or changes files.
pub struct CcleanerRuleEstimatePanel {
    provider: Arc<dyn CcleanerRuleEstimateProvider>,
    cancellation: CancellationToken,
    progress: Arc<Mutex<Option<CcleanerRuleEstimateProgress>>>,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    report: Option<CcleanerRuleEstimateReport>,
    source_rules: Option<Vec<CcleanerRule>>,
    busy: bool,
    error: Option<String>,
    notice: Option<String>,
}

impl CcleanerRuleEstimatePanel {
    pub fn new(provider: Arc<dyn CcleanerRuleEstimateProvider>) -> Self {
        Self {
            provider,
            cancellation: CancellationToken::default(),
            progress: Arc::new(Mutex::new(None)),
            receiver: None,
            report: None,
            source_rules: None,
            busy: false,
            error: None,
            notice: None,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.busy
    }

    pub(crate) fn current_task_progress(&self) -> Option<crate::background_task_center::PanelTaskProgress> {
        let progress = self.progress.lock().ok()?.clone()?;
        Some(crate::background_task_center::PanelTaskProgress::new(
            "估算清理规则占用",
            Some(progress.completed_rules as u64),
            Some(progress.total_rules as u64),
            format!(
                "当前规则：{}；已访问 {} 项。",
                progress.current_rule, progress.visited_entries
            ),
        ))
    }

    pub fn poll(&mut self, context: &egui::Context) {
        self.poll_worker();
        if self.busy {
            context.request_repaint_after(Duration::from_millis(120));
        }
    }

    pub fn refresh_on_entry(
        &mut self,
        builtin_rules: &[CcleanerRule],
        custom_rules: &[CcleanerRule],
        host_busy: bool,
    ) {
        if host_busy || self.busy {
            return;
        }
        let current_rules = rules_for_estimate(builtin_rules, custom_rules, false);
        let enabled_rules = rules_for_estimate(builtin_rules, custom_rules, true);
        if !enabled_rules.is_empty() {
            self.start_estimate(enabled_rules, current_rules);
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        builtin_rules: &[CcleanerRule],
        custom_rules: &[CcleanerRule],
        host_busy: bool,
    ) {
        self.poll(ui.ctx());
        self.show_contents(ui, builtin_rules, custom_rules, host_busy);
    }

    fn show_contents(
        &mut self,
        ui: &mut egui::Ui,
        builtin_rules: &[CcleanerRule],
        custom_rules: &[CcleanerRule],
        host_busy: bool,
    ) {
        let current_rules = rules_for_estimate(builtin_rules, custom_rules, false);
        if !self.busy
            && self
                .source_rules
                .as_ref()
                .is_some_and(|snapshot| snapshot != &current_rules)
        {
            self.report = None;
            self.source_rules = None;
            self.notice = Some("规则内容或勾选状态已变化，请重新估算。".to_owned());
        }
        ui.label("递归统计规则目录中的普通文件，Glob 仅统计目标目录的直接匹配文件，File 统计单个文件。扫描只读取文件系统，不会修改或删除文件。");
        ui.label("结果表示当前文件大小，不代表实际可清理大小；实际候选仍以清理预览为准。为控制耗时，每次最多 1,000 条规则、150,000 个目录项或 90 秒。扫描只接受固定或可移动本地磁盘，并跳过符号链接和重解析点。");
        ui.add_space(6.0);

        let controls_enabled = !host_busy && !self.busy;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(controls_enabled, egui::Button::new("重新估算已启用规则"))
                .clicked()
            {
                let rules = rules_for_estimate(builtin_rules, custom_rules, true);
                self.start_estimate(rules, current_rules.clone());
            }
            if ui
                .add_enabled(controls_enabled, egui::Button::new("估算全部规则"))
                .clicked()
            {
                let rules = rules_for_estimate(builtin_rules, custom_rules, false);
                self.start_estimate(rules, current_rules.clone());
            }
            if ui
                .add_enabled(self.busy, egui::Button::new("停止估算"))
                .clicked()
            {
                self.cancellation.cancel();
                self.notice = Some("已请求停止估算；当前目录项处理结束后会停止。".to_owned());
            }
        });

        if let Some(error) = &self.error {
            ui.colored_label(crate::material::error(), error);
        }
        if let Some(notice) = &self.notice {
            ui.colored_label(crate::material::primary(), notice);
        }
        if let Some(report) = &self.report {
            ui.label(format!(
                "规则估算合计：{}（重叠规则会重复统计）· 扫描目录项：{}{}{}",
                format_size(report.total_bytes()),
                report.visited_entries,
                if report.cancelled {
                    " · 已取消"
                } else {
                    ""
                },
                if report.budget_exhausted {
                    " · 已达到安全上限"
                } else {
                    ""
                },
            ));
            egui::ScrollArea::vertical()
                .max_height(250.0)
                .show(ui, |ui| {
                    egui::Grid::new("ccleaner-rule-estimate-grid")
                        .striped(true)
                        .show(ui, |ui| {
                            crate::material::table_header(ui, "规则");
                            crate::material::table_header(ui, "文件数");
                            crate::material::table_header(ui, "大小");
                            crate::material::table_header(ui, "状态");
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
            if rules_for_estimate(builtin_rules, custom_rules, true).is_empty() {
                ui.small("没有启用的规则；可估算全部规则。扫描只读取文件，不影响清理预览。");
            } else {
                ui.small("进入页面时自动估算已启用规则；也可重新估算或估算全部规则。扫描只读取文件，不影响清理预览。");
            }
        }
    }

    fn start_estimate(&mut self, rules: Vec<CcleanerRule>, source_rules: Vec<CcleanerRule>) {
        if rules.is_empty() {
            self.error = Some("没有可估算的规则。".to_owned());
            self.notice = None;
            return;
        }
        if rules.len() > app_core::ccleaner_rule_estimate::CCLEANER_RULE_ESTIMATE_MAX_RULES {
            self.error = Some("规则数量超过 1,000 条上限；请缩小估算范围。".to_owned());
            self.notice = None;
            return;
        }
        self.cancellation = CancellationToken::default();
        self.progress = Arc::new(Mutex::new(None));
        self.report = None;
        self.source_rules = Some(source_rules);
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
                self.error = Some("规则大小估算线程意外退出。".to_owned());
                return;
            }
        };
        self.receiver = None;
        self.busy = false;
        match message {
            WorkerMessage::Estimate(Ok(report)) => {
                self.notice = if report.cancelled {
                    Some("估算已取消；显示已完成的部分结果。".to_owned())
                } else {
                    Some("估算完成；此结果不会用于执行清理。".to_owned())
                };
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
        CcleanerRuleEstimateStatus::Complete => "完整",
        CcleanerRuleEstimateStatus::Partial => "部分",
        CcleanerRuleEstimateStatus::Missing => "不存在",
        CcleanerRuleEstimateStatus::Skipped => "跳过",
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

#[cfg(test)]
mod tests {
    use super::rules_for_estimate;
    use app_core::ccleaner_rules::{CcleanerRule, CleanupRuleKind};

    fn rule(name: &str, enabled: bool, is_custom: bool) -> CcleanerRule {
        CcleanerRule {
            name: name.to_owned(),
            path: format!("C:\\Temp\\{name}"),
            kind: CleanupRuleKind::Directory,
            enabled,
            is_custom,
            note: String::new(),
            pattern: String::new(),
        }
    }

    #[test]
    fn estimate_selection_uses_enabled_rules_or_every_rule() {
        let builtin = [
            rule("builtin-on", true, false),
            rule("builtin-off", false, false),
        ];
        let custom = [
            rule("custom-off", false, true),
            rule("custom-on", true, true),
        ];
        let enabled = rules_for_estimate(&builtin, &custom, true);
        assert_eq!(
            enabled
                .iter()
                .map(|item| item.name.as_str())
                .collect::<Vec<_>>(),
            ["builtin-on", "custom-on"]
        );
        let all = rules_for_estimate(&builtin, &custom, false);
        assert_eq!(all.len(), 4);
    }

    #[test]
    fn sizes_are_formatted_with_binary_units() {
        assert_eq!(super::format_size(512), "512 B");
        assert_eq!(super::format_size(1536), "1.5 KiB");
    }
}
