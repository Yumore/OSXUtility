use app_core::kudu_breach_monitor::{
    validate_breach_email_batch, KuduBreachAcknowledgeResult, KuduBreachEntry,
    KuduBreachMonitorProvider, KuduBreachMonitorSnapshot,
};
use app_core::kudu_cloud::{KuduCloudConnectionState, KuduCloudStatus};
use crate::responsive_layout;
use eframe::egui::{self, Color32, RichText};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

const CLOUD_BILLING_URL: &str = "https://cloud.usekudu.com/organisation/billing";

#[derive(Clone)]
enum WorkerAction {
    Fetch,
    AddEmails(Vec<String>),
    RemoveEmail(String),
    Acknowledge(Vec<String>),
}

enum WorkerValue {
    Snapshot(KuduBreachMonitorSnapshot),
    Acknowledged(KuduBreachAcknowledgeResult),
    Changed,
}

struct WorkerMessage {
    action: WorkerAction,
    result: Result<WorkerValue, String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BreachSortField {
    Date,
    Accounts,
    Status,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SortDirection {
    Ascending,
    Descending,
}

#[derive(Clone)]
struct FlatBreach {
    email: String,
    breach: KuduBreachEntry,
}

/// In-memory-only Kudu Cloud breach monitor. It never writes monitored addresses or response
/// payloads to settings, logs, or local history.
pub struct KuduBreachMonitorPanel {
    provider: Arc<dyn KuduBreachMonitorProvider>,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    snapshot: KuduBreachMonitorSnapshot,
    cloud_status: KuduCloudStatus,
    has_fetched: bool,
    loading: bool,
    error: Option<String>,
    message: Option<(bool, String)>,
    email_input: String,
    email_filter: Option<String>,
    sort_field: BreachSortField,
    sort_direction: SortDirection,
    cloud_settings_navigation_requested: bool,
}

impl KuduBreachMonitorPanel {
    pub fn new(provider: Arc<dyn KuduBreachMonitorProvider>) -> Self {
        Self {
            provider,
            receiver: None,
            snapshot: KuduBreachMonitorSnapshot::default(),
            cloud_status: KuduCloudStatus::default(),
            has_fetched: false,
            loading: false,
            error: None,
            message: None,
            email_input: String::new(),
            email_filter: None,
            sort_field: BreachSortField::Date,
            sort_direction: SortDirection::Descending,
            cloud_settings_navigation_requested: false,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.loading
    }

    pub fn unacknowledged_count(&self) -> usize {
        self.snapshot
            .emails
            .iter()
            .flat_map(|email| &email.breaches)
            .filter(|breach| breach.acknowledged_at.is_none())
            .count()
    }

    pub fn take_cloud_settings_navigation_request(&mut self) -> bool {
        std::mem::take(&mut self.cloud_settings_navigation_requested)
    }

    /// Updates the displayed cloud connection state without issuing a remote data query.
    pub fn sync_cloud_status(&mut self, status: &KuduCloudStatus) {
        let was_linked = self.cloud_status.has_saved_key;
        let is_linked = status.has_saved_key;
        self.cloud_status = status.clone();
        if was_linked && !is_linked {
            self.reset_cloud_data();
        }
    }

    pub fn poll(&mut self, context: &egui::Context) {
        let Some(receiver) = &self.receiver else {
            return;
        };
        match receiver.try_recv() {
            Ok(message) => {
                self.loading = false;
                self.receiver = None;
                match message.result {
                    Ok(WorkerValue::Snapshot(snapshot)) => {
                        self.snapshot = snapshot;
                        self.has_fetched = true;
                        self.error = None;
                        self.message = None;
                    }
                    Ok(WorkerValue::Acknowledged(result)) => {
                        self.message =
                            Some((true, format!("已确认 {} 项泄露事件。", result.acknowledged)));
                        self.start_fetch();
                    }
                    Ok(WorkerValue::Changed) => {
                        if let WorkerAction::RemoveEmail(email) = &message.action {
                            if self.email_filter.as_deref() == Some(email.as_str()) {
                                self.email_filter = None;
                            }
                        }
                        self.message = Some((true, "云端操作已完成。".to_owned()));
                        self.start_fetch();
                    }
                    Err(error) => {
                        self.error = Some(error);
                        if matches!(message.action, WorkerAction::Fetch) {
                            self.has_fetched = true;
                        }
                    }
                }
                context.request_repaint();
            }
            Err(mpsc::TryRecvError::Empty) => {
                context.request_repaint_after(Duration::from_millis(150));
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.loading = false;
                self.receiver = None;
                self.error = Some("Kudu Cloud 请求任务意外结束。".to_owned());
                context.request_repaint();
            }
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        self.poll(ui.ctx());

        ui.label("管理 Kudu Cloud 监控的邮箱并查看已发现的泄露事件。数据仅保留在当前运行会话中。");
        ui.add_space(10.0);

        ui.horizontal_wrapped(|ui| {
            let authorization_failed = self
                .error
                .as_deref()
                .is_some_and(|error| error.contains("HTTP 401"))
                || self
                    .cloud_status
                    .error
                    .as_deref()
                    .is_some_and(|error| error.contains("HTTP 401"));
            ui.label("云连接");
            ui.colored_label(
                connection_color(self.cloud_status.state),
                RichText::new(self.cloud_status.state.label()).strong(),
            );
            if let Some(device_id) = self.cloud_status.device_id.as_deref() {
                ui.label(format!("设备 {device_id}"));
            }
            if ui
                .add_enabled(
                    !self.loading && self.can_fetch_cloud(),
                    egui::Button::new("刷新"),
                )
                .clicked()
            {
                self.start_fetch();
            }
            if (!self.cloud_status.has_saved_key
                || self.cloud_status.state != KuduCloudConnectionState::Connected
                || authorization_failed)
                && ui.button("打开 Kudu Cloud 设置").clicked()
            {
                self.cloud_settings_navigation_requested = true;
            }
        });
        if let Some(error) = self.cloud_status.error.as_deref() {
            ui.colored_label(Color32::LIGHT_RED, format!("云连接/授权状态：{error}"));
        }
        if let Some(error) = &self.error {
            ui.colored_label(Color32::LIGHT_RED, error);
        }
        if self.error.as_deref().is_some_and(is_subscription_error)
            || self
                .cloud_status
                .error
                .as_deref()
                .is_some_and(is_subscription_error)
        {
            ui.horizontal(|ui| {
                ui.label("此功能需要有效的 Kudu Cloud 订阅或设备授权。");
                if ui.button("查看订阅与升级选项").clicked() {
                    let _ = webbrowser::open(CLOUD_BILLING_URL);
                }
            });
        }
        if !self.cloud_status.has_saved_key {
            ui.add_space(8.0);
            ui.label("请先在 Kudu Cloud 设置中关联已有设备。未关联时不会发送监控请求。");
            return;
        }

        if self.cloud_status.state != KuduCloudConnectionState::Connected {
            ui.colored_label(
                Color32::from_rgb(190, 132, 30),
                "当前云连接尚未就绪；请检查上方连接状态。需要联网的操作仅使用已保存且通过验证的密钥。",
            );
        }

        self.render_summary(ui);
        self.render_email_controls(ui);
        self.render_breach_list(ui);
    }

    fn render_summary(&self, ui: &mut egui::Ui) {
        let flat = self.flatten_breaches();
        let unacknowledged = self.unacknowledged_count();
        ui.horizontal_wrapped(|ui| {
            summary_card(ui, "泄露事件", flat.len(), Color32::from_rgb(211, 67, 68));
            summary_card(
                ui,
                "待确认",
                unacknowledged,
                Color32::from_rgb(220, 155, 35),
            );
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.strong("监控邮箱");
                ui.label(format!("{} / {}", self.snapshot.usage, self.snapshot.limit));
            });
        });
    }

    fn render_email_controls(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        ui.strong("添加监控邮箱");
        ui.label(
            "可输入 1–5 个邮箱，以逗号、分号或换行分隔。邮箱只会在必要的云端 API 调用中发送。",
        );
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!self.loading && self.can_mutate_cloud(), |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut self.email_input)
                        .hint_text("name@example.com")
                        .desired_rows(2)
                        .desired_width(ui.available_width().max(260.0)),
                );
            });
            let quota_reached =
                self.snapshot.limit > 0 && self.snapshot.usage >= self.snapshot.limit;
            if ui
                .add_enabled(
                    !self.loading && self.can_mutate_cloud() && !quota_reached,
                    egui::Button::new("添加邮箱"),
                )
                .clicked()
            {
                self.add_emails_from_input();
            }
        });
        if self.snapshot.limit > 0 && self.snapshot.usage >= self.snapshot.limit {
            ui.colored_label(Color32::from_rgb(190, 132, 30), "已达到当前邮箱监控额度。");
        }
        if let Some((success, message)) = &self.message {
            ui.colored_label(
                if *success {
                    Color32::from_rgb(45, 145, 96)
                } else {
                    Color32::LIGHT_RED
                },
                message,
            );
        }
    }

    fn render_breach_list(&mut self, ui: &mut egui::Ui) {
        let emails = self.snapshot.emails.clone();
        if emails.is_empty() {
            if self.has_fetched && self.error.is_none() {
                ui.add_space(12.0);
                ui.label("当前没有监控邮箱。添加邮箱后即可查看关联的泄露事件。");
            }
            return;
        }

        ui.add_space(10.0);
        responsive_layout::field_row(ui, |ui| {
            responsive_layout::field_group(ui, "筛选邮箱", 140.0, |ui, width| {
                let selected_text = self.email_filter.as_deref().unwrap_or("全部邮箱");
                egui::ComboBox::from_id_source("kudu_breach_email_filter")
                    .width(width.min(260.0))
                    .selected_text(selected_text)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.email_filter, None, "全部邮箱");
                        for email in &emails {
                            ui.selectable_value(
                                &mut self.email_filter,
                                Some(email.email.clone()),
                                &email.email,
                            );
                        }
                    });
            });
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("排序");
            self.render_sort_button(ui, BreachSortField::Date, "日期");
            self.render_sort_button(ui, BreachSortField::Accounts, "数量");
            self.render_sort_button(ui, BreachSortField::Status, "状态");

            let pending_ids = self
                .filtered_breaches()
                .into_iter()
                .filter(|item| item.breach.acknowledged_at.is_none())
                .map(|item| item.breach.name)
                .collect::<Vec<_>>();
            if !pending_ids.is_empty()
                && ui
                    .add_enabled(
                        !self.loading && self.can_mutate_cloud(),
                        egui::Button::new(format!("批量确认 ({})", pending_ids.len())),
                    )
                    .clicked()
            {
                self.start_acknowledge(pending_ids);
            }
        });

        ui.horizontal_wrapped(|ui| {
            ui.label("已监控邮箱");
            for email in &emails {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.monospace(&email.email);
                        if ui
                            .add_enabled(
                                !self.loading && self.can_mutate_cloud(),
                                egui::Button::new("移除"),
                            )
                            .clicked()
                        {
                            self.start_remove_email(email.email.clone());
                        }
                    });
                });
            }
        });

        let breaches = self.filtered_breaches();
        if breaches.is_empty() {
            ui.add_space(10.0);
            ui.label(if self.flatten_breaches().is_empty() {
                "已监控邮箱暂无泄露事件。"
            } else {
                "所选邮箱没有泄露事件。"
            });
            return;
        }

        ui.add_space(6.0);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.strong("泄露事件");
                ui.separator();
                ui.strong("邮箱");
                ui.separator();
                ui.strong("日期");
                ui.separator();
                ui.strong("账户数");
                ui.separator();
                ui.strong("数据类别");
                ui.separator();
                ui.strong("状态");
            });
            ui.separator();
            for item in breaches {
                self.render_breach_row(ui, &item);
                ui.separator();
            }
        });
    }

    fn render_breach_row(&mut self, ui: &mut egui::Ui, item: &FlatBreach) {
        ui.horizontal_wrapped(|ui| {
            ui.set_min_width(ui.available_width());
            ui.vertical(|ui| {
                ui.label(RichText::new(display_title(&item.breach)).strong());
                if let Some(domain) = display_domain(&item.breach) {
                    ui.label(RichText::new(domain).small().weak());
                }
                if item.breach.is_verified {
                    ui.colored_label(Color32::from_rgb(82, 151, 220), "已验证");
                }
            });
            ui.separator();
            ui.monospace(&item.email);
            ui.separator();
            ui.label(if item.breach.breach_date.is_empty() {
                "—"
            } else {
                &item.breach.breach_date
            });
            ui.separator();
            ui.label(if item.breach.pwn_count == 0 {
                "—".to_owned()
            } else {
                item.breach.pwn_count.to_string()
            });
            ui.separator();
            let data_classes = display_data_classes(&item.breach);
            if data_classes.is_empty() {
                ui.label("—");
            } else {
                let mut displayed = data_classes.iter().take(3).cloned().collect::<Vec<_>>();
                if data_classes.len() > 3 {
                    displayed.push(format!("+{}", data_classes.len() - 3));
                }
                ui.label(displayed.join(" · "));
            }
            ui.separator();
            if item.breach.acknowledged_at.is_some() {
                ui.colored_label(Color32::GRAY, "已确认");
            } else {
                ui.colored_label(Color32::from_rgb(220, 155, 35), "待确认");
                if ui
                    .add_enabled(
                        !self.loading && self.can_mutate_cloud(),
                        egui::Button::new("确认"),
                    )
                    .clicked()
                {
                    self.start_acknowledge(vec![item.breach.name.clone()]);
                }
            }
        });
    }

    fn render_sort_button(&mut self, ui: &mut egui::Ui, field: BreachSortField, label: &str) {
        let active = self.sort_field == field;
        let suffix = if active {
            match self.sort_direction {
                SortDirection::Ascending => " ↑",
                SortDirection::Descending => " ↓",
            }
        } else {
            ""
        };
        if ui.button(format!("{label}{suffix}")).clicked() {
            if active {
                self.sort_direction = match self.sort_direction {
                    SortDirection::Ascending => SortDirection::Descending,
                    SortDirection::Descending => SortDirection::Ascending,
                };
            } else {
                self.sort_field = field;
                self.sort_direction = SortDirection::Descending;
            }
        }
    }

    fn add_emails_from_input(&mut self) {
        let emails = self
            .email_input
            .split([',', ';', '\n', '\r'])
            .map(str::trim)
            .filter(|email| !email.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let emails = match validate_breach_email_batch(&emails) {
            Ok(emails) => emails,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        if self.snapshot.limit > 0
            && self.snapshot.usage.saturating_add(emails.len()) > self.snapshot.limit
        {
            self.error = Some("添加后会超过当前邮箱监控额度。".to_owned());
            return;
        }
        self.email_input.clear();
        self.start_action(WorkerAction::AddEmails(emails));
    }

    fn start_fetch(&mut self) {
        self.start_action(WorkerAction::Fetch);
    }

    fn start_remove_email(&mut self, email: String) {
        self.start_action(WorkerAction::RemoveEmail(email));
    }

    fn start_acknowledge(&mut self, ids: Vec<String>) {
        self.start_action(WorkerAction::Acknowledge(ids));
    }

    fn start_action(&mut self, action: WorkerAction) {
        if self.loading {
            return;
        }
        if matches!(&action, WorkerAction::Fetch) && !self.can_fetch_cloud() {
            return;
        }
        if !matches!(&action, WorkerAction::Fetch) && !self.can_mutate_cloud() {
            self.error = Some("Kudu Cloud 尚未连接，暂不能执行邮箱或确认操作。".to_owned());
            return;
        }
        self.loading = true;
        self.error = None;
        self.message = None;
        let provider = Arc::clone(&self.provider);
        let task_action = action.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        thread::spawn(move || {
            let result = match &task_action {
                WorkerAction::Fetch => provider.fetch().map(WorkerValue::Snapshot),
                WorkerAction::AddEmails(emails) => {
                    provider.add_emails(emails).map(|()| WorkerValue::Changed)
                }
                WorkerAction::RemoveEmail(email) => {
                    provider.remove_email(email).map(|()| WorkerValue::Changed)
                }
                WorkerAction::Acknowledge(ids) => {
                    let mut acknowledged = 0usize;
                    let mut failure = None;
                    for chunk in ids.chunks(100) {
                        match provider.acknowledge(chunk) {
                            Ok(result) => {
                                acknowledged = acknowledged.saturating_add(result.acknowledged);
                            }
                            Err(error) => {
                                failure = Some(if acknowledged > 0 {
                                    format!("已确认 {acknowledged} 项，后续批次失败：{error}")
                                } else {
                                    error
                                });
                                break;
                            }
                        }
                    }
                    failure.map_or_else(
                        || {
                            Ok(WorkerValue::Acknowledged(KuduBreachAcknowledgeResult {
                                status: "ok".to_owned(),
                                acknowledged,
                            }))
                        },
                        Err,
                    )
                }
            };
            let _ = sender.send(WorkerMessage {
                action: task_action,
                result,
            });
        });
    }

    fn flatten_breaches(&self) -> Vec<FlatBreach> {
        self.snapshot
            .emails
            .iter()
            .flat_map(|email| {
                email.breaches.iter().cloned().map(|breach| FlatBreach {
                    email: email.email.clone(),
                    breach,
                })
            })
            .collect()
    }

    fn filtered_breaches(&self) -> Vec<FlatBreach> {
        let mut breaches = self
            .flatten_breaches()
            .into_iter()
            .filter(|item| {
                self.email_filter
                    .as_deref()
                    .map_or(true, |email| email == item.email)
            })
            .collect::<Vec<_>>();
        breaches.sort_by(|left, right| {
            let ordering = match self.sort_field {
                BreachSortField::Date => left.breach.breach_date.cmp(&right.breach.breach_date),
                BreachSortField::Accounts => left.breach.pwn_count.cmp(&right.breach.pwn_count),
                BreachSortField::Status => left
                    .breach
                    .acknowledged_at
                    .is_some()
                    .cmp(&right.breach.acknowledged_at.is_some()),
            };
            match self.sort_direction {
                SortDirection::Ascending => ordering,
                SortDirection::Descending => ordering.reverse(),
            }
        });
        breaches
    }

    fn can_mutate_cloud(&self) -> bool {
        self.can_fetch_cloud()
    }

    fn can_fetch_cloud(&self) -> bool {
        self.cloud_status.state == KuduCloudConnectionState::Connected
            && self.cloud_status.has_saved_key
    }

    fn reset_cloud_data(&mut self) {
        self.receiver = None;
        self.snapshot = KuduBreachMonitorSnapshot::default();
        self.has_fetched = false;
        self.loading = false;
        self.error = None;
        self.message = None;
        self.email_input.clear();
        self.email_filter = None;
    }
}

fn summary_card(ui: &mut egui::Ui, label: &str, count: usize, color: Color32) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.strong(RichText::new(label).color(crate::material::text_secondary()));
        ui.label(
            RichText::new(count.to_string())
                .size(18.0)
                .strong()
                .color(color),
        );
    });
}

fn display_title(breach: &KuduBreachEntry) -> &str {
    if breach.is_sensitive {
        "敏感泄露事件"
    } else {
        &breach.title
    }
}

fn display_domain(breach: &KuduBreachEntry) -> Option<&str> {
    (!breach.is_sensitive && !breach.domain.is_empty()).then_some(breach.domain.as_str())
}

fn display_data_classes(breach: &KuduBreachEntry) -> &[String] {
    if breach.is_sensitive {
        &[]
    } else {
        &breach.data_classes
    }
}

fn connection_color(state: KuduCloudConnectionState) -> Color32 {
    match state {
        KuduCloudConnectionState::Connected => Color32::from_rgb(44, 145, 94),
        KuduCloudConnectionState::Connecting => Color32::from_rgb(205, 145, 35),
        KuduCloudConnectionState::Dormant
        | KuduCloudConnectionState::Disconnected
        | KuduCloudConnectionState::Error => Color32::from_rgb(190, 60, 60),
    }
}

fn is_subscription_error(error: &str) -> bool {
    error.contains("HTTP 403") || error.contains("HTTP 402")
}

#[cfg(test)]
mod tests {
    use super::{
        display_data_classes, display_domain, display_title, is_subscription_error,
        KuduBreachMonitorPanel,
    };
    use app_core::kudu_breach_monitor::{
        KuduBreachAcknowledgeResult, KuduBreachEntry, KuduBreachMonitorProvider,
        KuduBreachMonitorSnapshot, KuduMonitoredEmail,
    };
    use std::sync::{Arc, Mutex};

    struct FixedMockProvider {
        calls: Mutex<Vec<String>>,
    }

    impl KuduBreachMonitorProvider for FixedMockProvider {
        fn fetch(&self) -> Result<KuduBreachMonitorSnapshot, String> {
            self.calls.lock().unwrap().push("fetch".to_owned());
            Ok(KuduBreachMonitorSnapshot {
                emails: vec![KuduMonitoredEmail {
                    email: "mock@example.test".to_owned(),
                    last_checked_at: None,
                    fresh: true,
                    monitoring_paused: false,
                    breaches: vec![KuduBreachEntry {
                        name: "mock-id".to_owned(),
                        title: "sensitive title".to_owned(),
                        domain: "sensitive.test".to_owned(),
                        breach_date: "2026-10-01".to_owned(),
                        data_classes: vec!["private field".to_owned()],
                        pwn_count: 1,
                        is_verified: true,
                        is_sensitive: true,
                        acknowledged_at: None,
                    }],
                }],
                limit: 5,
                usage: 1,
            })
        }

        fn add_emails(&self, _emails: &[String]) -> Result<(), String> {
            self.calls.lock().unwrap().push("add".to_owned());
            Ok(())
        }

        fn remove_email(&self, _email: &str) -> Result<(), String> {
            self.calls.lock().unwrap().push("remove".to_owned());
            Ok(())
        }

        fn acknowledge(&self, ids: &[String]) -> Result<KuduBreachAcknowledgeResult, String> {
            self.calls.lock().unwrap().push("ack".to_owned());
            Ok(KuduBreachAcknowledgeResult {
                status: "ok".to_owned(),
                acknowledged: ids.len(),
            })
        }
    }

    #[test]
    fn fixed_mock_is_offline_and_sensitive_fixture_contains_fields_for_masking_review() {
        let provider = Arc::new(FixedMockProvider {
            calls: Mutex::new(Vec::new()),
        });
        let mut panel = KuduBreachMonitorPanel::new(provider.clone());
        panel.snapshot = provider.fetch().unwrap();
        let breach = &panel.snapshot.emails[0].breaches[0];
        assert!(breach.is_sensitive);
        assert_eq!(breach.title, "sensitive title");
        assert_eq!(display_title(breach), "敏感泄露事件");
        assert_eq!(display_domain(breach), None);
        assert!(display_data_classes(breach).is_empty());
        assert!(is_subscription_error(
            "Kudu Cloud request failed (HTTP 403)"
        ));
        assert!(!is_subscription_error("HTTP 401"));
        assert_eq!(panel.snapshot.usage, 1);
        assert_eq!(panel.unacknowledged_count(), 1);
        assert_eq!(
            provider.calls.lock().unwrap().first().map(String::as_str),
            Some("fetch")
        );
    }
}
