use crate::activity_task_handle::ActivityTaskHandle;
use crate::language::Language;
use crate::material_card;
use app_core::cancellation::CancellationToken;
use app_core::ccleaner_rule_estimate::{
    CcleanerRuleEstimateProgress, CcleanerRuleEstimateProvider, CcleanerRuleEstimateReport,
    CcleanerRuleEstimateStatus,
};
use app_core::ccleaner_rules::CcleanerRule;
use app_material::ThemeMode;
use eframe::egui;
use std::collections::HashMap;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

enum WorkerMessage {
    Estimate {
        generation: u64,
        result: Result<CcleanerRuleEstimateReport, String>,
    },
}

/// Read-only size estimates for the existing Windows C Cleaner Plus rule sets.
pub(super) struct CcleanerRuleEstimatePanel {
    provider: Arc<dyn CcleanerRuleEstimateProvider>,
    activity_tasks: ActivityTaskHandle,
    rules: Vec<CcleanerRule>,
    builtin_count: usize,
    custom_count: usize,
    rule_load_error: Option<String>,
    cancellation: CancellationToken,
    progress: Arc<Mutex<Option<CcleanerRuleEstimateProgress>>>,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    generation: u64,
    active_generation: Option<u64>,
    report: Option<CcleanerRuleEstimateReport>,
    busy: bool,
    error: Option<String>,
    notice: Option<String>,
}

impl CcleanerRuleEstimatePanel {
    pub(super) fn new(
        provider: Arc<dyn CcleanerRuleEstimateProvider>,
        activity_tasks: ActivityTaskHandle,
        rules: Vec<CcleanerRule>,
        builtin_count: usize,
        custom_count: usize,
        rule_load_error: Option<String>,
    ) -> Self {
        Self {
            provider,
            activity_tasks,
            rules,
            builtin_count,
            custom_count,
            rule_load_error,
            cancellation: CancellationToken::default(),
            progress: Arc::new(Mutex::new(None)),
            receiver: None,
            generation: 0,
            active_generation: None,
            report: None,
            busy: false,
            error: None,
            notice: None,
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.busy
    }

    pub(super) fn set_rule_set(
        &mut self,
        rules: Vec<CcleanerRule>,
        builtin_count: usize,
        custom_count: usize,
    ) {
        self.generation = self.generation.wrapping_add(1);
        if self.busy {
            self.cancellation.cancel();
        }
        self.rules = rules;
        self.builtin_count = builtin_count;
        self.custom_count = custom_count;
        self.progress = Arc::new(Mutex::new(None));
        self.report = None;
        self.error = None;
        self.notice = None;
    }

    pub(super) fn size_estimates_by_identity(&self) -> HashMap<String, u64> {
        self.report
            .as_ref()
            .map(|report| {
                report
                    .estimates
                    .iter()
                    .map(|estimate| (estimate.rule_identity.clone(), estimate.byte_count))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(super) fn set_rule_load_error(&mut self, error: Option<String>) {
        self.rule_load_error = error;
    }

    pub(super) fn refresh_on_entry(&mut self, host_busy: bool, rules_saved: bool) {
        if host_busy || self.busy || !rules_saved {
            return;
        }
        let enabled = self.enabled_rules();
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

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        rules_saved: bool,
        host_busy: bool,
    ) {
        self.poll(ui.ctx());
        material_card(ui, theme, |ui| {
            ui.label(estimate_text(language, "rule_estimate_description"));
            ui.label(estimate_text(language, "rule_estimate_limits"));

            if let Some(error) = &self.rule_load_error {
                ui.colored_label(
                    app_material::warning(),
                    localize_estimate_message(language, error),
                );
            }
            if let Some(error) = &self.error {
                ui.colored_label(
                    app_material::error(),
                    localize_estimate_message(language, error),
                );
            }
            if let Some(notice) = &self.notice {
                ui.colored_label(
                    app_material::warning(),
                    localize_estimate_message(language, notice),
                );
            }
            if !rules_saved {
                ui.colored_label(
                    app_material::warning(),
                    estimate_text(language, "rule_estimate_rules_not_saved"),
                );
            }

            let controls_enabled = rules_saved && !host_busy && !self.busy;
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        controls_enabled && !self.enabled_rules().is_empty(),
                        egui::Button::new(estimate_text(language, "rule_estimate_enabled")),
                    )
                    .clicked()
                {
                    self.start_estimate(self.enabled_rules());
                }
                if ui
                    .add_enabled(
                        controls_enabled && !self.all_rules().is_empty(),
                        egui::Button::new(estimate_text(language, "rule_estimate_all")),
                    )
                    .clicked()
                {
                    self.start_estimate(self.all_rules());
                }
                if ui
                    .add_enabled(
                        self.busy,
                        egui::Button::new(estimate_text(language, "rule_estimate_stop")),
                    )
                    .clicked()
                {
                    self.cancellation.cancel();
                    self.notice = Some(
                        "Stop requested. The current directory entry will finish first.".to_owned(),
                    );
                }
                let built_in = self.builtin_count.to_string();
                let custom = self.custom_count.to_string();
                ui.label(render_estimate_template(
                    estimate_text(language, "rule_estimate_rule_counts"),
                    &[("builtin", &built_in), ("custom", &custom)],
                ));
            });

            if self.busy {
                crate::loading(ui, estimate_text(language, "rule_estimate_loading"));
                if let Some(progress) = self.progress.lock().ok().and_then(|slot| slot.clone()) {
                    let completed = progress.completed_rules.to_string();
                    let total = progress.total_rules.to_string();
                    let entries = progress.visited_entries.to_string();
                    ui.small(render_estimate_template(
                        estimate_text(language, "rule_estimate_progress"),
                        &[
                            ("completed", &completed),
                            ("total", &total),
                            ("entries", &entries),
                            ("rule", &progress.current_rule),
                        ],
                    ));
                }
            }

            if let Some(report) = &self.report {
                ui.separator();
                let size = format_size(report.total_bytes());
                let entries = report.visited_entries.to_string();
                let status = estimate_text(
                    language,
                    match (report.cancelled, report.budget_exhausted) {
                        (true, true) => "rule_estimate_status_stopped_budget",
                        (true, false) => "rule_estimate_status_stopped",
                        (false, true) => "rule_estimate_status_budget",
                        (false, false) => "rule_estimate_status_complete",
                    },
                );
                ui.strong(render_estimate_template(
                    estimate_text(language, "rule_estimate_total"),
                    &[("size", &size), ("entries", &entries), ("status", status)],
                ));
                egui::ScrollArea::vertical()
                    .id_salt("ccleaner_rule_estimate_rows")
                    .max_height(360.0)
                    .show(ui, |ui| {
                        egui::Grid::new("ccleaner_rule_estimate_grid")
                            .striped(true)
                            .show(ui, |ui| {
                                ui.strong(estimate_text(language, "rule_estimate_column_rule"));
                                ui.strong(estimate_text(language, "rule_estimate_column_files"));
                                ui.strong(estimate_text(language, "rule_estimate_column_size"));
                                ui.strong(estimate_text(language, "rule_estimate_column_status"));
                                ui.end_row();
                                for estimate in &report.estimates {
                                    ui.label(&estimate.name).on_hover_text(&estimate.path);
                                    ui.label(estimate.file_count.to_string());
                                    ui.label(format_size(estimate.byte_count));
                                    ui.vertical(|ui| {
                                        ui.label(status_label(language, &estimate.status));
                                        if let Some(detail) = &estimate.detail {
                                            ui.small(localize_estimate_message(language, detail));
                                        }
                                    });
                                    ui.end_row();
                                }
                            });
                    });
            } else if !self.busy {
                ui.small(if self.enabled_rules().is_empty() {
                    estimate_text(language, "rule_estimate_empty_enabled")
                } else {
                    estimate_text(language, "rule_estimate_auto_note")
                });
            }
        });
    }

    fn enabled_rules(&self) -> Vec<CcleanerRule> {
        self.rules
            .iter()
            .filter(|rule| rule.enabled)
            .cloned()
            .collect()
    }

    fn all_rules(&self) -> Vec<CcleanerRule> {
        self.rules.clone()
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
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.active_generation = Some(generation);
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
            let _ = sender.send(WorkerMessage::Estimate { generation, result });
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
                let active_generation = self.active_generation.take();
                if active_generation != Some(self.generation) {
                    return;
                }
                self.error = Some("The rule estimate stopped unexpectedly.".to_owned());
                self.activity_tasks.record_sampled_session_error(
                    "C Cleaner Plus rule estimate",
                    "The rule estimate worker stopped unexpectedly.",
                    3,
                );
                return;
            }
        };
        self.receiver = None;
        self.busy = false;
        self.active_generation = None;
        match message {
            WorkerMessage::Estimate {
                generation,
                result: _,
            } if generation != self.generation => return,
            WorkerMessage::Estimate {
                result: Ok(report), ..
            } => {
                let partial = !report.cancelled
                    && !report.budget_exhausted
                    && report
                        .estimates
                        .iter()
                        .any(|estimate| estimate.status == CcleanerRuleEstimateStatus::Partial);
                if partial {
                    self.activity_tasks.record_sampled_session_error(
                        "C Cleaner Plus rule estimate",
                        "One or more rule paths could not be fully inspected; per-rule details remain in Cleanup.",
                        3,
                    );
                }
                self.notice = Some(if report.cancelled {
                    "Estimate stopped; completed results remain available.".to_owned()
                } else {
                    "Estimate complete. No cleanup action was performed.".to_owned()
                });
                self.report = Some(report);
            }
            WorkerMessage::Estimate {
                result: Err(error), ..
            } => {
                self.activity_tasks.record_sampled_session_error(
                    "C Cleaner Plus rule estimate",
                    "The rule size estimate failed; details remain in Cleanup.",
                    3,
                );
                self.error = Some(error);
            }
        }
    }
}

fn estimate_text(language: Language, key: &str) -> &'static str {
    crate::language::text(language, key)
}

fn status_label(language: Language, status: &CcleanerRuleEstimateStatus) -> &'static str {
    estimate_text(
        language,
        match status {
            CcleanerRuleEstimateStatus::Complete => "rule_estimate_status_complete_label",
            CcleanerRuleEstimateStatus::Partial => "rule_estimate_status_partial_label",
            CcleanerRuleEstimateStatus::Missing => "rule_estimate_status_missing_label",
            CcleanerRuleEstimateStatus::Skipped => "rule_estimate_status_skipped_label",
        },
    )
}

fn render_estimate_template(template: &str, values: &[(&str, &str)]) -> String {
    let mut output = String::with_capacity(template.len());
    let mut remaining = template;
    while let Some(start) = remaining.find('{') {
        output.push_str(&remaining[..start]);
        let Some(end) = remaining[start + 1..].find('}') else {
            output.push_str(&remaining[start..]);
            return output;
        };
        let key_end = start + 1 + end;
        let key = &remaining[start + 1..key_end];
        if let Some((_, value)) = values.iter().find(|(name, _)| *name == key) {
            output.push_str(value);
        } else {
            output.push_str(&remaining[start..=key_end]);
        }
        remaining = &remaining[key_end + 1..];
    }
    output.push_str(remaining);
    output
}

fn localize_estimate_message(language: Language, message: &str) -> String {
    let text = |key| estimate_text(language, key);
    for (original, key) in [
        (
            "Estimate the current on-disk size of C Cleaner Plus cleanup rules. This is a read-only estimate; it does not predict recoverable space or execute cleanup.",
            "rule_estimate_description",
        ),
        (
            "The Windows provider skips reparse points and non-local paths, and limits each run to 1,000 rules, 150,000 entries, or 90 seconds. Overlapping rules may count the same files more than once.",
            "rule_estimate_limits",
        ),
        ("There are no rules to estimate.", "rule_estimate_error_no_rules"),
        (
            "The estimate is limited to 1,000 rules. Narrow the rule set first.",
            "rule_estimate_error_rule_limit",
        ),
        (
            "The rule estimate stopped unexpectedly.",
            "rule_estimate_error_worker_stopped",
        ),
        (
            "Stop requested. The current directory entry will finish first.",
            "rule_estimate_notice_stop_requested",
        ),
        (
            "Estimate stopped; completed results remain available.",
            "rule_estimate_notice_stopped",
        ),
        (
            "Estimate complete. No cleanup action was performed.",
            "rule_estimate_notice_complete",
        ),
        (
            "C Cleaner Plus 规则估算目前仅支持 Windows。",
            "rule_estimate_error_windows_only",
        ),
        ("估算已取消。", "rule_estimate_detail_cancelled"),
        (
            "扫描已达到 90 秒或 150,000 项安全上限。",
            "rule_estimate_detail_global_budget",
        ),
        (
            "估算期间收到取消请求；当前大小可能不完整。",
            "rule_estimate_detail_cancelled_partial",
        ),
        ("扫描已取消。", "rule_estimate_detail_scan_cancelled"),
        ("扫描已达到安全上限。", "rule_estimate_detail_scan_budget"),
        ("规则路径无法解析。", "rule_estimate_detail_path_invalid"),
        (
            "仅支持固定或可移动本地磁盘路径。",
            "rule_estimate_detail_local_paths_only",
        ),
        ("目标是符号链接，已跳过。", "rule_estimate_detail_target_symlink"),
        (
            "规则目标类型与路径不匹配。",
            "rule_estimate_detail_kind_mismatch",
        ),
        (
            "不允许估算整个磁盘根目录。",
            "rule_estimate_detail_drive_root",
        ),
        (
            "目标路径包含重解析点。",
            "rule_estimate_detail_reparse_path",
        ),
        (
            "已取消；显示停止前已统计的部分大小。",
            "rule_estimate_detail_partial_cancelled",
        ),
        (
            "达到扫描安全上限；显示已扫描部分的估算值。",
            "rule_estimate_detail_partial_budget",
        ),
        ("目标不存在。", "rule_estimate_detail_missing"),
        (
            "目标文件是重解析点，已跳过。",
            "rule_estimate_detail_file_reparse",
        ),
        (
            "达到 150,000 个目录项安全上限；估算可能不完整。",
            "rule_estimate_detail_entry_budget",
        ),
        (
            "文件系统调用返回时已超过 90 秒安全时限；估算可能不完整。",
            "rule_estimate_detail_time_budget",
        ),
    ] {
        if message == original {
            return text(key).to_owned();
        }
    }

    if let Some(count) = message
        .strip_prefix("规则数量超过 ")
        .and_then(|value| value.strip_suffix(" 条上限；请缩小估算范围。"))
    {
        return text("rule_estimate_error_rule_limit_dynamic").replace("{count}", count);
    }
    for (prefix, key) in [
        ("读取目标属性失败：", "rule_estimate_error_target_metadata"),
        ("读取文件属性失败：", "rule_estimate_error_file_metadata"),
        (
            "读取目录属性失败：",
            "rule_estimate_error_directory_metadata",
        ),
        ("读取匹配目录失败：", "rule_estimate_error_match_directory"),
        ("读取目录项失败：", "rule_estimate_error_directory_entry"),
        ("规则数量超过 ", "rule_estimate_error_rule_limit_detail"),
    ] {
        if let Some(detail) = message.strip_prefix(prefix) {
            return render_estimate_template(text(key), &[("detail", detail)]);
        }
    }
    for (prefix, key) in [
        (
            "匹配文件是重解析点，已跳过：",
            "rule_estimate_detail_match_reparse",
        ),
        ("读取路径属性失败：", "rule_estimate_error_path_metadata"),
    ] {
        if let Some(path) = message.strip_prefix(prefix) {
            return render_estimate_template(text(key), &[("path", path)]);
        }
    }
    for (prefix, key) in [
        ("读取匹配文件属性失败 ", "rule_estimate_error_match_file"),
        ("读取目录失败 ", "rule_estimate_error_directory"),
        ("读取项目属性失败 ", "rule_estimate_error_entry_metadata"),
    ] {
        if let Some(details) = message.strip_prefix(prefix) {
            if let Some((path, error)) = details.split_once("：") {
                return render_estimate_template(text(key), &[("path", path), ("error", error)]);
            }
        }
    }
    if let Some((depth, path)) = message
        .strip_prefix("目录深度达到 ")
        .and_then(|value| value.split_once(" 层，已停止向下扫描："))
    {
        return render_estimate_template(
            text("rule_estimate_detail_depth_limit"),
            &[("depth", depth), ("path", path)],
        );
    }
    message.to_owned()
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
