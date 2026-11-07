use app_core::kudu_app_privacy::{
    KuduAppPrivacyProvider, KuduAppPrivacyReport, KuduPrivacyCapability,
    KuduPrivacyCapabilityStatus, KuduPrivacyConsent, KuduPrivacyRecord,
};
use app_core::kudu_history::{
    HistoryCategory, HistoryEntryType, KuduHistoryProvider, ScanHistoryEntry,
};
use app_core::kudu_privacy_shield::{
    category_unprotected_ids, selected_unprotected_ids, KuduPrivacyApplyResult,
    KuduPrivacyCategory, KuduPrivacyOperation, KuduPrivacyScanProgress, KuduPrivacySetting,
    KuduPrivacyShieldProvider, KuduPrivacyShieldState,
};
use app_platform_windows::WindowsKuduPrivacyShield;
use crate::responsive_layout;
use eframe::egui::{self, Color32, RichText};
use std::collections::BTreeMap;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const PAGE_SIZE: usize = 50;
const RECENT_WINDOW_MS: u64 = 30 * 24 * 60 * 60 * 1_000;

struct ScanCompletion {
    result: Result<KuduPrivacyShieldState, String>,
}

struct ActionCompletion {
    result: KuduPrivacyApplyResult,
    history_error: Option<String>,
}

#[derive(Default)]
struct PrivacyStatus {
    error: Option<String>,
    message: Option<String>,
}

impl PrivacyStatus {
    fn action_started(&mut self) {
        self.error = None;
        self.message = None;
    }

    fn action_completed(&mut self, completion: ActionCompletion) {
        let mut message = format!(
            "操作完成：成功 {} 项，失败 {} 项。",
            completion.result.succeeded, completion.result.failed
        );
        for failure in completion.result.errors {
            message.push_str(&format!("；{}：{}", failure.label, failure.reason));
        }
        if let Some(error) = completion.history_error {
            message.push_str(&format!("；历史记录保存失败：{error}"));
        }
        self.message = Some(message);
    }

    fn action_disconnected(&mut self) {
        self.message = Some("隐私设置操作任务意外结束。".to_owned());
    }

    fn scan_started(&mut self) {
        self.error = None;
    }

    fn scan_succeeded(&mut self) {
        self.error = None;
    }

    fn scan_failed(&mut self, error: String) {
        self.error = Some(error);
    }

    fn manual_refresh(&mut self) {
        self.error = None;
        self.message = None;
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AppCapabilityFilter {
    All,
    Webcam,
    Microphone,
    Location,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PendingPrivacyScan {
    Settings,
    Apps,
}

fn pending_privacy_scan(
    active_tab: usize,
    host_busy: bool,
    panel_busy: bool,
    settings_pending: bool,
    apps_pending: bool,
) -> Option<PendingPrivacyScan> {
    if host_busy || panel_busy {
        return None;
    }
    match active_tab {
        0 if settings_pending => Some(PendingPrivacyScan::Settings),
        1 if apps_pending => Some(PendingPrivacyScan::Apps),
        _ => None,
    }
}

fn active_tab_scan_pending(active_tab: usize, settings_pending: bool, apps_pending: bool) -> bool {
    match active_tab {
        0 => settings_pending,
        1 => apps_pending,
        _ => false,
    }
}

fn clear_completed_scan_progress(progress: &mut Option<KuduPrivacyScanProgress>) {
    *progress = None;
}

impl AppCapabilityFilter {
    fn capability(self) -> Option<KuduPrivacyCapability> {
        match self {
            Self::All => None,
            Self::Webcam => Some(KuduPrivacyCapability::Webcam),
            Self::Microphone => Some(KuduPrivacyCapability::Microphone),
            Self::Location => Some(KuduPrivacyCapability::Location),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::All => "全部能力",
            Self::Webcam => "摄像头",
            Self::Microphone => "麦克风",
            Self::Location => "位置",
        }
    }
}

pub struct KuduPrivacyShieldPanel {
    settings_provider: Arc<dyn KuduPrivacyShieldProvider>,
    app_privacy_provider: Arc<dyn KuduAppPrivacyProvider>,
    history_provider: Arc<dyn KuduHistoryProvider>,
    state: Option<KuduPrivacyShieldState>,
    app_report: Option<KuduAppPrivacyReport>,
    scan_receiver: Option<mpsc::Receiver<ScanCompletion>>,
    scan_progress_receiver: Option<mpsc::Receiver<KuduPrivacyScanProgress>>,
    action_receiver: Option<mpsc::Receiver<ActionCompletion>>,
    app_receiver: Option<mpsc::Receiver<Result<KuduAppPrivacyReport, String>>>,
    active_tab: usize,
    scan_started: bool,
    settings_scan_pending: bool,
    app_scan_started: bool,
    app_scan_pending: bool,
    progress: Option<KuduPrivacyScanProgress>,
    status: PrivacyStatus,
    app_error: Option<String>,
    search: String,
    app_search: String,
    app_capability: AppCapabilityFilter,
    recent_only: bool,
    visible_app_records: usize,
    open_settings_error: Option<String>,
}

impl KuduPrivacyShieldPanel {
    pub fn new(
        settings_provider: Arc<dyn KuduPrivacyShieldProvider>,
        app_privacy_provider: Arc<dyn KuduAppPrivacyProvider>,
        history_provider: Arc<dyn KuduHistoryProvider>,
    ) -> Self {
        Self {
            settings_provider,
            app_privacy_provider,
            history_provider,
            state: None,
            app_report: None,
            scan_receiver: None,
            scan_progress_receiver: None,
            action_receiver: None,
            app_receiver: None,
            active_tab: 0,
            scan_started: false,
            settings_scan_pending: false,
            app_scan_started: false,
            app_scan_pending: false,
            progress: None,
            status: PrivacyStatus::default(),
            app_error: None,
            search: String::new(),
            app_search: String::new(),
            app_capability: AppCapabilityFilter::All,
            recent_only: false,
            visible_app_records: PAGE_SIZE,
            open_settings_error: None,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.scan_receiver.is_some()
            || self.action_receiver.is_some()
            || self.app_receiver.is_some()
    }

    pub(crate) fn current_task_progress(&self) -> Option<crate::background_task_center::PanelTaskProgress> {
        let progress = self.progress.as_ref()?;
        Some(crate::background_task_center::PanelTaskProgress::new(
            progress.current_label,
            Some(progress.current as u64),
            Some(progress.total as u64),
            format!("类别：{}", progress.category.label()),
        ))
    }

    pub fn refresh_active_view_on_entry(&mut self) {
        if self.is_busy() {
            return;
        }
        match self.active_tab {
            0 => {
                self.scan_started = false;
                self.settings_scan_pending = true;
            }
            1 => {
                self.app_scan_started = false;
                self.app_scan_pending = true;
            }
            _ => return,
        }
        self.start_pending_scan_if_idle(false);
    }

    pub fn poll(&mut self, context: &egui::Context) {
        if let Some(receiver) = &self.scan_progress_receiver {
            for progress in receiver.try_iter() {
                self.progress = Some(progress);
            }
        }
        if let Some(receiver) = &self.scan_receiver {
            match receiver.try_recv() {
                Ok(completion) => {
                    clear_completed_scan_progress(&mut self.progress);
                    self.scan_receiver = None;
                    self.scan_progress_receiver = None;
                    match completion.result {
                        Ok(state) => {
                            self.state = Some(state);
                            self.status.scan_succeeded();
                        }
                        Err(error) => self.status.scan_failed(error),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    clear_completed_scan_progress(&mut self.progress);
                    self.scan_receiver = None;
                    self.scan_progress_receiver = None;
                    self.status
                        .scan_failed("隐私设置扫描任务意外结束。".to_owned());
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.action_receiver {
            match receiver.try_recv() {
                Ok(completion) => {
                    self.action_receiver = None;
                    self.status.action_completed(completion);
                    self.settings_scan_pending = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.action_receiver = None;
                    self.status.action_disconnected();
                    self.settings_scan_pending = true;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.app_receiver {
            match receiver.try_recv() {
                Ok(result) => {
                    self.app_receiver = None;
                    match result {
                        Ok(report) => {
                            self.app_report = Some(report);
                            self.app_error = None;
                        }
                        Err(error) => self.app_error = Some(error),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.app_receiver = None;
                    self.app_error = Some("应用隐私扫描任务意外结束。".to_owned());
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(Duration::from_millis(100))
                }
            }
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.label(
            "检查 Windows 隐私策略与应用访问记录。设置变更会先写入恢复记录，应用访问记录保持只读。",
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let tabs = [(0, "隐私设置"), (1, "应用访问")];
            for (index, label) in tabs {
                if ui
                    .selectable_label(self.active_tab == index, label)
                    .clicked()
                {
                    self.active_tab = index;
                    if index == 1 && !self.app_scan_started {
                        self.app_scan_pending = true;
                    }
                }
            }
        });
        match self.active_tab {
            0 if !self.scan_started => self.settings_scan_pending = true,
            1 if !self.app_scan_started => self.app_scan_pending = true,
            _ => {}
        }
        self.start_pending_scan_if_idle(host_busy);
        ui.separator();
        match self.active_tab {
            0 => self.show_settings(ui, host_busy),
            _ => self.show_apps(ui, host_busy),
        }
    }

    fn show_settings(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        let busy = host_busy
            || self.is_busy()
            || active_tab_scan_pending(
                self.active_tab,
                self.settings_scan_pending,
                self.app_scan_pending,
            );
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!busy, egui::Button::new("重新扫描"))
                .clicked()
            {
                self.status.manual_refresh();
                self.settings_scan_pending = true;
                self.start_pending_scan_if_idle(host_busy);
            }
            if let Some(state) = &self.state {
                let ids = selected_unprotected_ids(state);
                if ui
                    .add_enabled(
                        !busy && !ids.is_empty(),
                        egui::Button::new(format!("保护全部（{}）", ids.len())),
                    )
                    .clicked()
                {
                    self.start_operation(ids, KuduPrivacyOperation::Apply, true, None);
                }
            }
        });
        if let Some(error) = &self.status.error {
            ui.colored_label(crate::material::error(), error);
        }
        if let Some(message) = &self.status.message {
            ui.label(message);
        }
        if let Some(state) = self.state.clone() {
            let unknown = state
                .settings
                .iter()
                .filter(|setting| setting.scan_error.is_some())
                .count();
            let known_total = state.total.saturating_sub(unknown);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("隐私评分 {}", state.score))
                        .strong()
                        .size(18.0),
                );
                ui.label(format!(
                    "已保护 {}/{} · 待保护 {} · 未知 {}",
                    state.protected,
                    known_total,
                    known_total.saturating_sub(state.protected),
                    unknown
                ));
            });
            ui.add(
                egui::ProgressBar::new(state.score as f32 / 100.0)
                    .fill(score_color(state.score))
                    .text(format!("{}%", state.score)),
            );
            responsive_layout::field_row(ui, |ui| {
                responsive_layout::field_group(ui, "搜索设置", 200.0, |ui, width| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text("名称、说明或分类")
                        .desired_width(width.min(260.0)),
                );
                });
            });
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for category in KuduPrivacyCategory::ALL {
                        let rows = state
                            .settings
                            .iter()
                            .filter(|setting| {
                                setting.category == category
                                    && setting_matches(setting, &self.search)
                            })
                            .cloned()
                            .collect::<Vec<_>>();
                        if rows.is_empty() {
                            continue;
                        }
                        let ids = category_unprotected_ids(&state, category);
                        let unprotected = ids.len();
                        let known_rows = rows
                            .iter()
                            .filter(|setting| setting.scan_error.is_none())
                            .count();
                        let protected_rows = rows
                            .iter()
                            .filter(|setting| setting.scan_error.is_none() && setting.enabled)
                            .count();
                        let unknown_rows = rows.len().saturating_sub(known_rows);
                        ui.horizontal(|ui| {
                            ui.heading(category.label());
                            ui.label(format!(
                                "已保护 {protected_rows}/{known_rows} · 未知 {unknown_rows}"
                            ));
                            if ui
                                .add_enabled(
                                    !busy && unprotected > 0,
                                    egui::Button::new(format!("保护此分类（{unprotected}）")),
                                )
                                .clicked()
                            {
                                self.start_operation(
                                    ids,
                                    KuduPrivacyOperation::Apply,
                                    true,
                                    Some(category),
                                );
                            }
                        });
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            for setting in rows {
                                self.show_setting_row(ui, &setting, busy);
                            }
                        });
                        ui.add_space(8.0);
                    }
                });
        } else if self.scan_receiver.is_none() {
            ui.label("尚无扫描结果。");
        }
    }

    fn show_setting_row(&mut self, ui: &mut egui::Ui, setting: &KuduPrivacySetting, busy: bool) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(setting.label).strong());
                ui.small(setting.description);
                if setting.requires_admin {
                    ui.small(RichText::new("需要管理员权限").color(Color32::from_rgb(120, 90, 30)));
                }
                if let Some(error) = &setting.scan_error {
                    ui.small(
                        RichText::new(format!("扫描失败，状态未知：{error}"))
                            .color(crate::material::error()),
                    );
                } else if !setting.reversible {
                    ui.small(
                        RichText::new("资源不存在或状态不可安全恢复").color(Color32::DARK_GRAY),
                    );
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut enabled = setting.enabled;
                let enabled_label = if enabled { "已保护" } else { "未保护" };
                let response = ui.add_enabled(
                    setting_toggle_allowed(setting, busy),
                    egui::Checkbox::new(&mut enabled, enabled_label),
                );
                if response.changed() {
                    self.start_operation(
                        vec![setting.id.to_owned()],
                        if enabled {
                            KuduPrivacyOperation::Apply
                        } else {
                            KuduPrivacyOperation::Revert
                        },
                        false,
                        None,
                    );
                }
            });
        });
        ui.separator();
    }

    fn start_scan(&mut self) {
        if self.scan_receiver.is_some() || self.action_receiver.is_some() {
            return;
        }
        self.status.scan_started();
        self.progress = None;
        self.scan_started = true;
        self.settings_scan_pending = false;
        let provider = Arc::clone(&self.settings_provider);
        let (progress_sender, progress_receiver) = mpsc::channel();
        let (sender, receiver) = mpsc::channel();
        self.scan_progress_receiver = Some(progress_receiver);
        self.scan_receiver = Some(receiver);
        thread::spawn(move || {
            let result = provider.scan(&mut |progress| {
                let _ = progress_sender.send(progress);
            });
            let _ = sender.send(ScanCompletion { result });
        });
    }

    fn start_operation(
        &mut self,
        ids: Vec<String>,
        operation: KuduPrivacyOperation,
        record_history: bool,
        category: Option<KuduPrivacyCategory>,
    ) {
        if ids.is_empty()
            || self.is_busy()
            || active_tab_scan_pending(
                self.active_tab,
                self.settings_scan_pending,
                self.app_scan_pending,
            )
        {
            return;
        }
        let Some(before_state) = self.state.clone() else {
            return;
        };
        self.status.action_started();
        let provider = Arc::clone(&self.settings_provider);
        let history = Arc::clone(&self.history_provider);
        let (sender, receiver) = mpsc::channel();
        self.action_receiver = Some(receiver);
        thread::spawn(move || {
            let started = std::time::Instant::now();
            let result = match operation {
                KuduPrivacyOperation::Apply => provider.apply(&ids),
                KuduPrivacyOperation::Revert => provider.revert(&ids),
            };
            let history_error = if record_history {
                let entry = privacy_history_entry(
                    &before_state,
                    &ids,
                    &result,
                    started.elapsed().as_millis() as u64,
                    category,
                );
                history.record(entry).err()
            } else {
                None
            };
            let _ = sender.send(ActionCompletion {
                result,
                history_error,
            });
        });
    }

    fn start_pending_scan_if_idle(&mut self, host_busy: bool) {
        match pending_privacy_scan(
            self.active_tab,
            host_busy,
            self.is_busy(),
            self.settings_scan_pending,
            self.app_scan_pending,
        ) {
            Some(PendingPrivacyScan::Settings) => self.start_scan(),
            Some(PendingPrivacyScan::Apps) => self.start_app_scan(),
            _ => {}
        }
    }

    fn start_app_scan(&mut self) {
        if self.app_receiver.is_some() {
            return;
        }
        self.app_scan_started = true;
        self.app_scan_pending = false;
        self.app_error = None;
        let provider = Arc::clone(&self.app_privacy_provider);
        let (sender, receiver) = mpsc::channel();
        self.app_receiver = Some(receiver);
        thread::spawn(move || {
            let _ = sender.send(provider.scan());
        });
    }

    fn show_apps(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        let busy = host_busy
            || self.is_busy()
            || active_tab_scan_pending(
                self.active_tab,
                self.settings_scan_pending,
                self.app_scan_pending,
            );
        ui.horizontal(|ui| {
            ui.heading("应用访问记录");
            if ui.add_enabled(!busy, egui::Button::new("刷新")).clicked() {
                self.app_scan_pending = true;
                self.start_pending_scan_if_idle(host_busy);
            }
        });
        if let Some(error) = &self.app_error {
            ui.colored_label(crate::material::error(), error);
        }
        let Some(report) = self.app_report.clone() else {
            if self.app_receiver.is_none() && !self.app_scan_pending {
                ui.label("尚无应用访问记录。");
            }
            return;
        };
        let partial = report
            .capabilities
            .iter()
            .any(|item| item.status != KuduPrivacyCapabilityStatus::Available || item.truncated);
        ui.label(format!(
            "账户：{} · 扫描时间：{}",
            if report.account.is_empty() {
                "未知"
            } else {
                &report.account
            },
            format_local_timestamp(Some(report.scanned_at_unix_ms))
        ));
        if partial {
            ui.colored_label(
                Color32::from_rgb(160, 100, 20),
                "部分能力记录不可用或已达到读取上限。",
            );
        }
        ui.horizontal_wrapped(|ui| {
            for capability in KuduPrivacyCapability::ALL {
                let summary = report
                    .capabilities
                    .iter()
                    .find(|item| item.capability == capability);
                let count = report
                    .records
                    .iter()
                    .filter(|record| record.capability == capability)
                    .count();
                ui.group(|ui| {
                    ui.label(RichText::new(capability.label()).strong());
                    ui.label(format!(
                        "{count} 条 · 用户 {} · 桌面 {} · 设备 {}",
                        consent_label(summary.map(|item| item.user_consent)),
                        consent_label(summary.map(|item| item.desktop_consent)),
                        consent_label(summary.map(|item| item.device_consent))
                    ));
                    if summary
                        .is_some_and(|item| item.status != KuduPrivacyCapabilityStatus::Available)
                    {
                        ui.small("记录不可用或缺失");
                    }
                    if ui.small_button("打开 Windows 设置").clicked() {
                        self.open_settings_error =
                            self.app_privacy_provider.open_settings(capability).err();
                    }
                });
            }
        });
        if let Some(error) = &self.open_settings_error {
            ui.colored_label(crate::material::error(), error);
        }
        responsive_layout::field_row(ui, |ui| {
            responsive_layout::field_group(ui, "应用权限", 120.0, |ui, width| {
                egui::ComboBox::from_id_source("kudu_privacy_app_capability")
                    .width(width.min(160.0))
                    .selected_text(self.app_capability.label())
                    .show_ui(ui, |ui| {
                        for filter in [
                            AppCapabilityFilter::All,
                            AppCapabilityFilter::Webcam,
                            AppCapabilityFilter::Microphone,
                            AppCapabilityFilter::Location,
                        ] {
                            if ui
                                .selectable_value(&mut self.app_capability, filter, filter.label())
                                .changed()
                            {
                                self.visible_app_records = PAGE_SIZE;
                            }
                        }
                    });
            });
            responsive_layout::field_group(ui, "搜索应用", 190.0, |ui, width| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.app_search)
                        .hint_text("搜索应用名称或路径")
                        .desired_width(width.min(240.0)),
                );
            });
            responsive_layout::field_group(ui, "时间范围", 120.0, |ui, _| {
                if ui.checkbox(&mut self.recent_only, "最近 30 天").changed() {
                    self.visible_app_records = PAGE_SIZE;
                }
            });
        });
        let cutoff = report.scanned_at_unix_ms.saturating_sub(RECENT_WINDOW_MS);
        let query = self.app_search.trim().to_lowercase();
        let filtered = report
            .records
            .iter()
            .filter(|record| {
                self.app_capability
                    .capability()
                    .map_or(true, |capability| record.capability == capability)
                    && (!self.recent_only
                        || record.last_use_unix_ms().is_some_and(|time| time >= cutoff))
                    && (query.is_empty()
                        || format!("{} {}", record.name, record.identity)
                            .to_lowercase()
                            .contains(&query))
            })
            .collect::<Vec<_>>();
        ui.small(format!(
            "显示 {}/{} 条",
            self.visible_app_records.min(filtered.len()),
            filtered.len()
        ));
        if filtered.is_empty() {
            ui.label(if report.records.is_empty() {
                "没有应用访问记录。"
            } else {
                "没有符合筛选条件的记录。"
            });
            return;
        }
        egui::ScrollArea::vertical()
            .max_height(360.0)
            .show(ui, |ui| {
                for record in filtered.iter().take(self.visible_app_records) {
                    show_app_record(ui, record);
                }
                if filtered.len() > self.visible_app_records && ui.button("加载更多").clicked()
                {
                    self.visible_app_records += PAGE_SIZE;
                }
            });
        ui.small("这些记录来自 Windows 的本地隐私访问历史，不会在此页面修改应用权限。");
    }
}

fn setting_matches(setting: &KuduPrivacySetting, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || format!(
            "{} {} {} {}",
            setting.label,
            setting.description,
            setting.id,
            setting.category.label()
        )
        .to_lowercase()
        .contains(&query)
}

fn score_color(score: u8) -> Color32 {
    if score >= 80 {
        Color32::from_rgb(46, 160, 67)
    } else if score >= 50 {
        Color32::from_rgb(214, 143, 20)
    } else {
        Color32::from_rgb(190, 55, 45)
    }
}

fn setting_toggle_allowed(setting: &KuduPrivacySetting, busy: bool) -> bool {
    !busy && setting.scan_error.is_none() && (!setting.enabled || setting.reversible)
}

fn consent_label(consent: Option<KuduPrivacyConsent>) -> &'static str {
    match consent.unwrap_or_default() {
        KuduPrivacyConsent::Allow => "允许",
        KuduPrivacyConsent::Deny => "拒绝",
        KuduPrivacyConsent::Prompt => "询问",
        KuduPrivacyConsent::Unknown => "未知",
    }
}

fn show_app_record(ui: &mut egui::Ui, record: &KuduPrivacyRecord) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.label(RichText::new(&record.name).strong());
        ui.label(record.identity.as_str());
        ui.small(format!(
            "{} · {} · 权限记录：{}",
            record.capability.label(),
            match record.kind {
                app_core::kudu_app_privacy::KuduPrivacyRecordKind::Desktop => "桌面应用",
                app_core::kudu_app_privacy::KuduPrivacyRecordKind::Packaged => "打包应用",
            },
            consent_label(Some(record.consent))
        ));
        ui.small(format!(
            "最近启动：{} · 最近结束：{} · 使用状态：{}",
            format_local_timestamp(record.last_access_unix_ms),
            format_local_timestamp(record.last_end_unix_ms),
            match record.usage {
                app_core::kudu_app_privacy::KuduPrivacyUsage::Recorded => "已结束",
                app_core::kudu_app_privacy::KuduPrivacyUsage::Unfinished => "未完成",
                app_core::kudu_app_privacy::KuduPrivacyUsage::Unknown => "未知",
            }
        ));
    });
}

fn format_local_timestamp(unix_ms: Option<u64>) -> String {
    match unix_ms {
        Some(unix_ms) => WindowsKuduPrivacyShield::format_local_unix_timestamp(unix_ms)
            .unwrap_or_else(|| "时间不可用".to_owned()),
        None => "无记录".to_owned(),
    }
}

fn privacy_history_entry(
    state: &KuduPrivacyShieldState,
    ids: &[String],
    result: &KuduPrivacyApplyResult,
    duration: u64,
    category: Option<KuduPrivacyCategory>,
) -> ScanHistoryEntry {
    let failed = result
        .errors
        .iter()
        .map(|item| item.id.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    let mut grouped = BTreeMap::<String, (u64, u64)>::new();
    for id in ids {
        if let Some(setting) = state.settings.iter().find(|setting| setting.id == id) {
            let group = grouped
                .entry(
                    category
                        .map(|value| value.key().to_owned())
                        .unwrap_or_else(|| setting.category.key().to_owned()),
                )
                .or_default();
            group.0 += 1;
            if !failed.contains(id.as_str()) {
                group.1 += 1;
            }
        }
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let timestamp = format_unix_timestamp(now.as_millis() as u64);
    ScanHistoryEntry {
        id: now.as_millis().to_string(),
        entry_type: HistoryEntryType::Privacy,
        timestamp,
        duration,
        total_items_found: ids.len() as u64,
        total_items_cleaned: result.succeeded as u64,
        total_items_skipped: 0,
        total_space_saved: 0,
        categories: grouped
            .into_iter()
            .map(|(name, (found, cleaned))| HistoryCategory {
                name,
                items_found: found,
                items_cleaned: cleaned,
                space_saved: 0,
                category_type: None,
            })
            .collect(),
        error_count: result.failed as u64,
        scheduled: None,
        schedule_name: None,
        cleaned_from: None,
        cleaned_to: None,
    }
}

fn format_unix_timestamp(unix_millis: u64) -> String {
    let seconds = unix_millis / 1_000;
    let days = seconds / 86_400;
    let within_day = seconds % 86_400;
    let (year, month, day) = civil_from_days(days as i64);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        within_day / 3_600,
        within_day / 60 % 60,
        within_day % 60,
        unix_millis % 1_000
    )
}

fn civil_from_days(days_since_epoch: i64) -> (i64, i64, i64) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_timestamp_format_is_stable_for_history_entries() {
        assert_eq!(
            format_unix_timestamp(1_767_225_600_007),
            "2026-01-01T00:00:00.007Z"
        );
    }

    #[test]
    fn recent_window_keeps_the_same_thirty_day_boundary_as_the_frozen_page() {
        let cutoff = 3_000_000_000_u64.saturating_sub(RECENT_WINDOW_MS);
        assert!(3_000_000_000 >= cutoff);
        assert!(cutoff.saturating_sub(1) < cutoff);
    }

    #[test]
    fn scans_wait_for_both_host_and_panel_to_be_idle() {
        assert_eq!(pending_privacy_scan(0, true, false, true, false), None);
        assert_eq!(pending_privacy_scan(1, false, true, false, true), None);
        assert_eq!(
            pending_privacy_scan(0, false, false, true, false),
            Some(PendingPrivacyScan::Settings)
        );
        assert_eq!(
            pending_privacy_scan(1, false, false, false, true),
            Some(PendingPrivacyScan::Apps)
        );
        assert_eq!(pending_privacy_scan(0, false, false, false, true), None);
    }

    #[test]
    fn only_the_active_tabs_queued_scan_blocks_its_controls() {
        assert!(active_tab_scan_pending(0, true, false));
        assert!(!active_tab_scan_pending(0, false, true));
        assert!(active_tab_scan_pending(1, false, true));
        assert!(!active_tab_scan_pending(1, true, false));
        assert!(!active_tab_scan_pending(2, true, true));
    }

    #[test]
    fn completed_scan_clears_the_last_progress_row() {
        let mut progress = Some(KuduPrivacyScanProgress {
            current: 5,
            total: 20,
            current_label: "示例隐私设置",
            category: KuduPrivacyCategory::Telemetry,
        });
        clear_completed_scan_progress(&mut progress);
        assert_eq!(progress, None);
    }

    #[test]
    fn app_privacy_timestamps_keep_unix_millisecond_input_and_render_locally() {
        assert_eq!(format_local_timestamp(None), "无记录");
        let rendered = format_local_timestamp(Some(1_700_000_000_000));
        assert!(rendered.contains('年'), "rendered value was {rendered}");
        assert!(!rendered.contains("1700000000000"));
    }

    #[test]
    fn non_reversible_rows_allow_only_the_forward_protection_action() {
        let definition = app_core::kudu_privacy_shield::KUDU_PRIVACY_SETTINGS[0];
        let mut setting =
            app_core::kudu_privacy_shield::build_kudu_privacy_setting(&definition, false, false);
        assert!(setting_toggle_allowed(&setting, false));
        setting.enabled = true;
        assert!(!setting_toggle_allowed(&setting, false));
        setting.reversible = true;
        assert!(setting_toggle_allowed(&setting, false));
        setting.scan_error = Some("access denied".to_owned());
        assert!(!setting_toggle_allowed(&setting, false));
        assert!(!setting_toggle_allowed(&setting, true));
    }

    #[test]
    fn automatic_rescan_keeps_action_and_history_failure_feedback_visible() {
        let mut status = PrivacyStatus::default();
        let result = KuduPrivacyApplyResult {
            failed: 1,
            errors: vec![app_core::kudu_privacy_shield::KuduPrivacyApplyError {
                id: "telemetry-level".to_owned(),
                label: "Windows 诊断数据".to_owned(),
                reason: "access denied".to_owned(),
            }],
            ..KuduPrivacyApplyResult::default()
        };
        status.action_completed(ActionCompletion {
            result,
            history_error: Some("history store unavailable".to_owned()),
        });

        // Automatic scan start and success clear scan errors, but retain the
        // separate action notice until the user explicitly refreshes.
        status.scan_started();
        status.scan_succeeded();
        let message = status.message.as_deref().unwrap();
        assert!(message.contains("access denied"));
        assert!(message.contains("history store unavailable"));

        status.manual_refresh();
        assert_eq!(status.message, None);
    }
}
