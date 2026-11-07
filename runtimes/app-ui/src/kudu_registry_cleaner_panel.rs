use app_core::kudu_history::{
    HistoryCategory, HistoryEntryType, KuduHistoryProvider, ScanHistoryEntry,
};
use app_core::kudu_registry_cleaner::{
    registry_tweak_signature, KuduRegistryCleanerProvider, RegistryEntry, RegistryFixResult,
    RegistryRisk,
};
use eframe::egui::{self, Align2, Color32, RichText, Vec2};
use std::collections::BTreeMap;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

struct ScanOutcome {
    entries: Vec<RegistryEntry>,
}

struct FixOutcome {
    result: RegistryFixResult,
    history_error: Option<String>,
}

enum FixMessage {
    Progress {
        current: usize,
        total: usize,
        label: String,
    },
    Finished(Result<FixOutcome, String>),
}

pub struct KuduRegistryCleanerPanel {
    provider: Arc<dyn KuduRegistryCleanerProvider>,
    history: Arc<dyn KuduHistoryProvider>,
    entries: Vec<RegistryEntry>,
    scanning: bool,
    scanned: bool,
    fixing: bool,
    progress: Option<(usize, usize, String)>,
    result: Option<RegistryFixResult>,
    show_failures: bool,
    show_confirmation: bool,
    expanded_cards: [bool; 6],
    fixing_entry_ids: Vec<String>,
    error: Option<String>,
    scan_receiver: Option<Receiver<Result<ScanOutcome, String>>>,
    fix_receiver: Option<Receiver<FixMessage>>,
}

impl KuduRegistryCleanerPanel {
    pub fn new(
        provider: Arc<dyn KuduRegistryCleanerProvider>,
        history: Arc<dyn KuduHistoryProvider>,
    ) -> Self {
        Self {
            provider,
            history,
            entries: Vec::new(),
            scanning: false,
            scanned: false,
            fixing: false,
            progress: None,
            result: None,
            show_failures: false,
            show_confirmation: false,
            expanded_cards: [true, true, true, true, true, true],
            fixing_entry_ids: Vec::new(),
            error: None,
            scan_receiver: None,
            fix_receiver: None,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.scanning || self.fixing
    }

    pub(crate) fn current_task_progress(&self) -> Option<crate::background_task_center::PanelTaskProgress> {
        let (current, total, label) = self.progress.as_ref()?;
        Some(crate::background_task_center::PanelTaskProgress::new(
            "修复注册表项目",
            Some(*current as u64),
            Some(*total as u64),
            label.clone(),
        ))
    }

    pub fn reset_expansion_entry(&mut self) {
        self.expanded_cards = [true; 6];
    }

    pub fn poll(&mut self, context: &egui::Context) {
        self.poll_workers();
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    pub fn refresh_on_entry(&mut self) {
        if !self.is_busy() && self.provider.is_available() {
            self.start_scan();
        }
    }

    pub fn show_with_busy(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.add_enabled_ui(!host_busy, |ui| self.render_contents(ui, host_busy));
    }

    fn render_contents(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.label("扫描注册表中的过时引用与安全建议；修复前会按 Kudu 设置创建备份，备份失败时不会执行修改，所有修改都需要逐项选择并再次确认。");
        if !self.provider.is_available() {
            ui.colored_label(
                crate::material::text_secondary(),
                "注册表扫描仅支持 Windows。",
            );
            return;
        }
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("高级功能")
                        .strong()
                        .color(Color32::from_rgb(245, 158, 11)),
                );
                ui.label("注册表修改可能影响 Windows 或应用；请先检查候选项和修复结果。");
            });
        });
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !host_busy && !self.is_busy(),
                    egui::Button::new("⌕  扫描注册表"),
                )
                .clicked()
            {
                self.start_scan();
            }
            let selected = self.entries.iter().filter(|entry| entry.selected).count();
            if ui
                .add_enabled(
                    selected > 0 && !host_busy && !self.is_busy(),
                    egui::Button::new(format!("修复选中 ({selected})")),
                )
                .clicked()
            {
                self.show_confirmation = true;
            }
        });

        if let Some(error) = &self.error {
            ui.colored_label(Color32::from_rgb(190, 45, 38), error);
        }
        if self.scanning {
            if ui.button("取消扫描").clicked() {
                self.provider.cancel_scan();
            }
        }
        if self.fixing {
            if ui.button("取消修复").clicked() {
                self.provider.cancel_fix();
            }
        }

        if let Some(result) = self.result.clone() {
            self.render_result(ui, &result);
        }

        if self.scanned && !self.scanning {
            ui.add_enabled_ui(!self.fixing, |ui| self.render_cards(ui));
        } else if !self.scanned && !self.scanning {
            ui.add_space(8.0);
            ui.group(|ui| {
                ui.strong("尚未扫描");
                ui.label("开始扫描以检查无效注册表引用、安全设置、网络和服务候选项。");
            });
        }

        if self.show_confirmation {
            self.render_confirmation(&ui.ctx().clone(), host_busy);
        }
    }

    fn start_scan(&mut self) {
        if self.is_busy() {
            return;
        }
        self.scanning = true;
        self.scanned = false;
        self.entries.clear();
        self.result = None;
        self.error = None;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = provider.scan().map(|entries| ScanOutcome { entries });
            let _ = sender.send(result);
        });
        self.scan_receiver = Some(receiver);
    }

    fn start_fix(&mut self, host_busy: bool) {
        if host_busy || self.is_busy() {
            return;
        }
        self.show_confirmation = false;
        let selected_entries = self
            .entries
            .iter()
            .filter(|entry| entry.selected)
            .cloned()
            .collect::<Vec<_>>();
        if selected_entries.is_empty() {
            return;
        }
        let ids = selected_entries
            .iter()
            .map(|entry| entry.id.clone())
            .collect::<Vec<_>>();
        let total_found = self.entries.len();
        self.fixing = true;
        self.fixing_entry_ids.clone_from(&ids);
        self.result = None;
        self.show_failures = false;
        self.error = None;
        self.progress = Some((0, ids.len(), "正在创建注册表备份…".to_owned()));
        let provider = Arc::clone(&self.provider);
        let history = Arc::clone(&self.history);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let started = SystemTime::now();
            let result = provider.fix(&ids, &mut |current, total, label| {
                let _ = sender.send(FixMessage::Progress {
                    current,
                    total,
                    label: label.to_owned(),
                });
            });
            let outcome = result.map(|result| {
                let history_entry = build_registry_history_entry(
                    total_found,
                    started.elapsed().unwrap_or(Duration::ZERO).as_millis() as u64,
                    &selected_entries,
                    &result,
                );
                let history_error = history.record(history_entry).err();
                FixOutcome {
                    result,
                    history_error,
                }
            });
            let _ = sender.send(FixMessage::Finished(outcome));
        });
        self.fix_receiver = Some(receiver);
    }

    fn poll_workers(&mut self) {
        if let Some(received) = self.scan_receiver.as_ref().map(Receiver::try_recv) {
            match received {
                Ok(Ok(outcome)) => {
                    self.entries = outcome.entries;
                    self.scanned = true;
                    self.scanning = false;
                    self.scan_receiver = None;
                    self.error = None;
                }
                Ok(Err(error)) => {
                    self.scanning = false;
                    self.scan_receiver = None;
                    if error != "Operation cancelled" {
                        self.error = Some(format!("注册表扫描失败：{error}"));
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.scanning = false;
                    self.scan_receiver = None;
                    self.error = Some("注册表扫描线程意外结束。".to_owned());
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if self.fix_receiver.is_some() {
            loop {
                let received = self.fix_receiver.as_ref().map(Receiver::try_recv);
                match received {
                    Some(Ok(FixMessage::Progress {
                        current,
                        total,
                        label,
                    })) => {
                        self.progress = Some((current, total, label));
                    }
                    Some(Ok(FixMessage::Finished(Ok(outcome)))) => {
                        settle_registry_fix(
                            &mut self.entries,
                            &self.fixing_entry_ids,
                            &outcome.result,
                        );
                        self.fixing_entry_ids.clear();
                        self.result = Some(outcome.result);
                        self.fixing = false;
                        self.fix_receiver = None;
                        self.progress = None;
                        if let Some(error) = outcome.history_error {
                            self.error =
                                Some(format!("注册表修复已完成，但写入历史记录失败：{error}"));
                        }
                        break;
                    }
                    Some(Ok(FixMessage::Finished(Err(error)))) => {
                        self.fixing_entry_ids.clear();
                        self.fixing = false;
                        self.fix_receiver = None;
                        self.progress = None;
                        self.error = Some(if error == "Operation cancelled" {
                            "注册表备份已取消；未执行修改，候选项仍保留。".to_owned()
                        } else {
                            format!("注册表修复失败：{error}")
                        });
                        break;
                    }
                    Some(Err(TryRecvError::Disconnected)) => {
                        self.fixing_entry_ids.clear();
                        self.fixing = false;
                        self.fix_receiver = None;
                        self.progress = None;
                        self.error = Some("注册表修复线程意外结束。".to_owned());
                        break;
                    }
                    Some(Err(TryRecvError::Empty)) | None => break,
                }
            }
        }
    }

    fn render_result(&mut self, ui: &mut egui::Ui, result: &RegistryFixResult) {
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("已修复 {} 项", result.fixed))
                        .color(Color32::from_rgb(34, 197, 94)),
                );
                if result.failed > 0 {
                    let label = if self.show_failures {
                        "隐藏失败详情"
                    } else {
                        "显示失败详情"
                    };
                    if ui
                        .link(format!("{} 项失败 — {label}", result.failed))
                        .clicked()
                    {
                        self.show_failures = !self.show_failures;
                    }
                }
            });
            if self.show_failures {
                for failure in &result.failures {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(Color32::from_rgb(239, 68, 68), "●");
                        ui.vertical(|ui| {
                            ui.label(&failure.issue);
                            ui.colored_label(Color32::from_rgb(220, 100, 100), &failure.reason);
                        });
                    });
                }
            }
        });
    }

    fn render_cards(&mut self, ui: &mut egui::Ui) {
        if self.entries.is_empty() {
            ui.group(|ui| {
                ui.label("没有发现注册表问题或建议项。扫描结果为空。");
            });
            return;
        }
        let cards = [
            "注册表清理",
            "安全检查",
            "性能建议",
            "网络安全",
            "服务审计",
            "计划任务",
        ];
        for (card_index, card_title) in cards.iter().enumerate() {
            let indices = self
                .entries
                .iter()
                .enumerate()
                .filter_map(|(index, entry)| {
                    (entry.entry_type.card_index() == card_index).then_some(index)
                })
                .collect::<Vec<_>>();
            let selected = indices
                .iter()
                .filter(|index| self.entries[**index].selected)
                .count();
            let count = indices.len();
            let high_risk = indices
                .iter()
                .filter(|index| self.entries[**index].risk == RegistryRisk::High)
                .count();
            let color = if count == 0 {
                Color32::from_rgb(34, 197, 94)
            } else {
                card_color(card_index)
            };
            let header = format!(
                "{}{}",
                card_title,
                if count == 0 {
                    " · 全部正常".to_owned()
                } else {
                    format!(" · {count} 项 · 已选 {selected}")
                }
            );
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .selectable_label(
                            self.expanded_cards[card_index],
                            RichText::new(header).strong().color(color),
                        )
                        .clicked()
                    {
                        self.expanded_cards[card_index] = !self.expanded_cards[card_index];
                    }
                    if high_risk > 0 {
                        ui.colored_label(
                            Color32::from_rgb(239, 68, 68),
                            format!("高风险 {high_risk}"),
                        );
                    }
                    if count > 0 {
                        let mut all_selected = selected == count;
                        if ui.checkbox(&mut all_selected, "").changed() {
                            self.toggle_card(card_index, all_selected);
                        }
                    }
                });
                if self.expanded_cards[card_index] {
                    for index in indices {
                        self.render_entry(ui, index);
                    }
                    if count == 0 {
                        ui.label("当前检查没有发现问题。");
                    }
                }
            });
            ui.add_space(4.0);
        }
    }

    fn render_entry(&mut self, ui: &mut egui::Ui, index: usize) {
        let mut persistence = None;
        ui.horizontal(|ui| {
            let entry = &mut self.entries[index];
            let changed = ui.checkbox(&mut entry.selected, "").changed();
            ui.vertical(|ui| {
                ui.label(&entry.issue);
                ui.label(
                    RichText::new(&entry.key_path)
                        .monospace()
                        .small()
                        .color(crate::material::text_secondary()),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.colored_label(risk_color(entry.risk), risk_label(entry.risk));
                ui.colored_label(
                    card_color(entry.entry_type.card_index()),
                    entry.entry_type.label(),
                );
            });
            if changed && entry.entry_type.is_persistent_tweak() {
                let signature = registry_tweak_signature(&entry.key_path, &entry.value_name);
                persistence = Some((signature, !entry.selected));
            }
        });
        if let Some((signature, ignored)) = persistence {
            if let Err(error) = self.provider.set_tweaks_ignored(&[signature], ignored) {
                self.error = Some(format!("保存注册表建议忽略状态失败：{error}"));
            }
        }
    }

    fn toggle_card(&mut self, card_index: usize, selected_now: bool) {
        let mut signatures = Vec::new();
        for entry in &mut self.entries {
            if entry.entry_type.card_index() == card_index {
                entry.selected = selected_now;
                if entry.entry_type.is_persistent_tweak() {
                    signatures.push(registry_tweak_signature(&entry.key_path, &entry.value_name));
                }
            }
        }
        if !signatures.is_empty() {
            if let Err(error) = self.provider.set_tweaks_ignored(&signatures, !selected_now) {
                self.error = Some(format!("保存注册表建议忽略状态失败：{error}"));
            }
        }
    }

    fn render_confirmation(&mut self, context: &egui::Context, host_busy: bool) {
        let selected_count = self.entries.iter().filter(|entry| entry.selected).count();
        let mut confirmed = false;
        let mut cancelled = false;
        egui::Window::new("确认注册表修复")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(context, |ui| {
                ui.label(format!("确定修复选中的 {selected_count} 项注册表设置吗？"));
                ui.label(
                    "修复会直接更改注册表；系统策略可能影响可恢复性。无法创建备份时不会应用修复。",
                );
                ui.horizontal(|ui| {
                    if ui.button("取消").clicked() {
                        cancelled = true;
                    }
                    if ui
                        .add_enabled(!host_busy, egui::Button::new("确认修复"))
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
            self.start_fix(host_busy);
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
    // A cancelled or malformed partial result cannot identify which requested
    // entries succeeded, so keep those candidates available for a fresh scan.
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

fn card_color(index: usize) -> Color32 {
    match index {
        0 => Color32::from_rgb(245, 158, 11),
        1 => Color32::from_rgb(168, 85, 247),
        2 => Color32::from_rgb(20, 184, 166),
        3 => Color32::from_rgb(99, 102, 241),
        4 => Color32::from_rgb(251, 146, 60),
        _ => Color32::from_rgb(163, 230, 53),
    }
}

fn risk_color(risk: RegistryRisk) -> Color32 {
    match risk {
        RegistryRisk::Low => Color32::from_rgb(34, 197, 94),
        RegistryRisk::Medium => Color32::from_rgb(245, 158, 11),
        RegistryRisk::High => Color32::from_rgb(239, 68, 68),
    }
}

fn risk_label(risk: RegistryRisk) -> &'static str {
    match risk {
        RegistryRisk::Low => "低",
        RegistryRisk::Medium => "中",
        RegistryRisk::High => "高",
    }
}

#[cfg(test)]
mod tests {
    use super::{build_registry_history_entry, format_utc_timestamp, settle_registry_fix};
    use app_core::kudu_history::HistoryEntryType;
    use app_core::kudu_registry_cleaner::{
        RegistryEntry, RegistryEntryType, RegistryFixFailure, RegistryFixResult, RegistryRisk,
    };
    use std::time::{Duration, UNIX_EPOCH};

    fn entry(entry_type: RegistryEntryType) -> RegistryEntry {
        RegistryEntry {
            id: "id".to_owned(),
            entry_type,
            key_path: "HKLM\\Software\\X".to_owned(),
            value_name: "Enabled".to_owned(),
            issue: "finding".to_owned(),
            risk: RegistryRisk::Low,
            selected: true,
            fix: None,
        }
    }

    #[test]
    fn writes_registry_history_with_upstream_category_distribution() {
        let selected = vec![
            entry(RegistryEntryType::Obsolete),
            entry(RegistryEntryType::Obsolete),
            entry(RegistryEntryType::Network),
        ];
        let history = build_registry_history_entry(
            8,
            25,
            &selected,
            &RegistryFixResult {
                fixed: 2,
                failed: 1,
                failures: Vec::new(),
            },
        );
        assert_eq!(history.entry_type, HistoryEntryType::Registry);
        assert_eq!(history.total_items_found, 8);
        assert_eq!(history.total_items_skipped, 1);
        assert_eq!(history.categories[0].name, "network");
        assert_eq!(history.categories[0].items_cleaned, 1);
        assert_eq!(history.categories[1].name, "obsolete");
        assert_eq!(history.categories[1].items_cleaned, 1);
    }

    #[test]
    fn formats_utc_timestamps_for_history_records() {
        assert_eq!(
            format_utc_timestamp(UNIX_EPOCH + Duration::from_millis(1_767_225_600_007)),
            "2026-01-01T00:00:00.007Z"
        );
    }

    #[test]
    fn removes_only_confirmed_successes_and_retains_failed_candidates() {
        let mut entries = vec![
            entry(RegistryEntryType::Obsolete),
            entry(RegistryEntryType::Network),
        ];
        entries[0].id = "fixed".to_owned();
        entries[0].issue = "fixed finding".to_owned();
        entries[1].id = "failed".to_owned();
        entries[1].issue = "failed finding".to_owned();
        let requested = vec!["fixed".to_owned(), "failed".to_owned()];
        let result = RegistryFixResult {
            fixed: 1,
            failed: 1,
            failures: vec![RegistryFixFailure {
                issue: "failed finding".to_owned(),
                reason: "target changed".to_owned(),
            }],
        };

        settle_registry_fix(&mut entries, &requested, &result);

        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "failed");
        assert!(!entries[0].selected);
    }

    #[test]
    fn retains_requested_candidates_when_failure_details_are_incomplete() {
        let mut candidate = entry(RegistryEntryType::Obsolete);
        candidate.id = "requested".to_owned();
        let mut entries = vec![candidate];
        let requested = vec!["requested".to_owned()];
        let result = RegistryFixResult {
            fixed: 0,
            failed: 1,
            failures: Vec::new(),
        };

        settle_registry_fix(&mut entries, &requested, &result);

        assert_eq!(entries.len(), 1);
        assert!(!entries[0].selected);
    }

    #[test]
    fn retains_requested_candidates_when_result_counts_do_not_match() {
        let mut candidate = entry(RegistryEntryType::Obsolete);
        candidate.id = "requested".to_owned();
        let mut entries = vec![candidate];
        let requested = vec!["requested".to_owned()];

        settle_registry_fix(&mut entries, &requested, &RegistryFixResult::default());

        assert_eq!(entries.len(), 1);
        assert!(!entries[0].selected);
    }
}
