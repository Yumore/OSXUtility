use app_core::kudu_breach_monitor::{
    validate_breach_email_batch, KuduBreachAcknowledgeResult, KuduBreachEntry,
    KuduBreachMonitorProvider, KuduBreachMonitorSnapshot,
};
use app_core::kudu_cloud::{KuduCloudConnectionState, KuduCloudStatus};
use app_material::ThemeMode;
use eframe::egui::{self};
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

/// Keeps breach-monitor data in memory for this app session only.
pub(super) struct WindowsKuduBreachMonitorPanel {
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
}

impl WindowsKuduBreachMonitorPanel {
    pub(super) fn new(provider: Arc<dyn KuduBreachMonitorProvider>) -> Self {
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
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.loading
    }

    pub(super) fn unacknowledged_count(&self) -> usize {
        self.snapshot
            .emails
            .iter()
            .flat_map(|email| &email.breaches)
            .filter(|breach| breach.acknowledged_at.is_none())
            .count()
    }

    pub(super) fn sync_cloud_status(&mut self, status: &KuduCloudStatus) {
        let was_linked = self.cloud_status.has_saved_key;
        self.cloud_status = status.clone();
        if was_linked && !status.has_saved_key {
            self.reset_cloud_data();
        }
    }

    pub(super) fn poll(&mut self, context: &egui::Context) {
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
                        let success =
                            format!("Acknowledged {} breach events.", result.acknowledged);
                        self.start_fetch();
                        self.message = Some((true, success));
                    }
                    Ok(WorkerValue::Changed) => {
                        if let WorkerAction::RemoveEmail(email) = &message.action {
                            if self.email_filter.as_deref() == Some(email.as_str()) {
                                self.email_filter = None;
                            }
                        }
                        self.start_fetch();
                        self.message = Some((true, "Kudu Cloud update completed.".to_owned()));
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
                self.error = Some("Kudu Cloud request stopped unexpectedly.".to_owned());
                context.request_repaint();
            }
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, context: &egui::Context, theme: ThemeMode) {
        self.poll(context);
        ui.heading(format!(
            "Kudu Cloud breach monitor · {} unacknowledged",
            self.unacknowledged_count()
        ));
        ui.small(
            "Monitored addresses and breach responses remain in memory for this app session only.",
        );
        ui.add_space(8.0);

        ui.horizontal_wrapped(|ui| {
            ui.label("Cloud connection");
            ui.colored_label(
                connection_color(self.cloud_status.state),
                self.cloud_status.state.label(),
            );
            if let Some(device_id) = self.cloud_status.device_id.as_deref() {
                ui.label(format!("Device {device_id}"));
            }
            if ui
                .add_enabled(
                    !self.loading && self.can_fetch_cloud(),
                    egui::Button::new("Refresh"),
                )
                .clicked()
            {
                self.start_fetch();
            }
        });

        let authorization_failed = self
            .error
            .as_deref()
            .is_some_and(|error| error.contains("HTTP 401"))
            || self
                .cloud_status
                .error
                .as_deref()
                .is_some_and(|error| error.contains("HTTP 401"));
        if let Some(error) = self.cloud_status.error.as_deref() {
            ui.colored_label(app_material::error(), format!("Cloud status: {error}"));
        }
        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }
        if authorization_failed {
            ui.small("The saved Kudu Cloud key was rejected. Use the connection controls above to relink this device.");
        }
        if self.error.as_deref().is_some_and(is_subscription_error)
            || self
                .cloud_status
                .error
                .as_deref()
                .is_some_and(is_subscription_error)
        {
            ui.horizontal(|ui| {
                ui.label("This feature requires an active Kudu Cloud subscription or device authorization.");
                if ui.button("Subscription options").clicked() {
                    context.open_url(egui::OpenUrl::new_tab(CLOUD_BILLING_URL));
                }
            });
        }
        if !self.cloud_status.has_saved_key {
            ui.add_space(8.0);
            ui.label("Link this device in the Kudu Cloud connection card above. No monitoring request is sent while unlinked.");
            return;
        }
        if self.cloud_status.state != KuduCloudConnectionState::Connected {
            ui.colored_label(
                app_material::warning(),
                "The Cloud connection is not ready. Remote actions require the saved key to be valid and the agent to be connected.",
            );
        }
        if self.loading {
            crate::loading(ui, "Loading Kudu Cloud breach-monitor data...");
        }
        if let Some((success, message)) = &self.message {
            ui.colored_label(
                if *success {
                    app_material::success()
                } else {
                    app_material::error()
                },
                message,
            );
        }
        self.render_summary(ui, theme);
        self.render_email_controls(ui, theme);
        self.render_breach_list(ui, theme);
    }

    fn render_summary(&self, ui: &mut egui::Ui, theme: ThemeMode) {
        let breach_count = self.flatten_breaches().len();
        crate::material_card(ui, theme, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Breach events: {breach_count}"));
                ui.label(format!("Unacknowledged: {}", self.unacknowledged_count()));
                ui.label(format!(
                    "Monitored emails: {} / {}",
                    self.snapshot.usage, self.snapshot.limit
                ));
            });
        });
    }

    fn render_email_controls(&mut self, ui: &mut egui::Ui, theme: ThemeMode) {
        ui.add_space(8.0);
        ui.strong("Add monitored email addresses");
        ui.small("Enter 1 to 5 addresses separated by commas, semicolons, or newlines. They are sent only when you submit this action.");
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
                    egui::Button::new("Add emails"),
                )
                .clicked()
            {
                self.add_emails_from_input();
            }
        });
        if self.snapshot.limit > 0 && self.snapshot.usage >= self.snapshot.limit {
            ui.colored_label(
                app_material::warning(),
                "The current monitored-email quota is full.",
            );
        }

        if !self.snapshot.emails.is_empty() {
            ui.add_space(6.0);
            ui.strong("Monitored email addresses");
            let mut remove_email = None;
            ui.horizontal_wrapped(|ui| {
                for email in &self.snapshot.emails {
                    crate::material_card(ui, theme, |ui| {
                        ui.horizontal(|ui| {
                            ui.monospace(&email.email);
                            if ui
                                .add_enabled(
                                    !self.loading && self.can_mutate_cloud(),
                                    egui::Button::new("Remove"),
                                )
                                .clicked()
                            {
                                remove_email = Some(email.email.clone());
                            }
                        });
                    });
                }
            });
            if let Some(email) = remove_email {
                self.start_action(WorkerAction::RemoveEmail(email));
            }
        }
    }

    fn render_breach_list(&mut self, ui: &mut egui::Ui, theme: ThemeMode) {
        let emails = self.snapshot.emails.clone();
        if emails.is_empty() {
            if self.has_fetched && self.error.is_none() {
                ui.add_space(12.0);
                ui.label("There are no monitored emails. Add one to view related breach events.");
            } else if !self.has_fetched && !self.loading {
                ui.add_space(12.0);
                ui.label("Refresh to load your existing breach-monitor data.");
            }
            return;
        }

        ui.horizontal_wrapped(|ui| {
            ui.label("Filter email");
            let selected_text = self.email_filter.as_deref().unwrap_or("All emails");
            egui::ComboBox::from_id_salt("unified_kudu_breach_email_filter")
                .selected_text(selected_text)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.email_filter, None, "All emails");
                    for email in &emails {
                        ui.selectable_value(
                            &mut self.email_filter,
                            Some(email.email.clone()),
                            &email.email,
                        );
                    }
                });
        });

        ui.horizontal_wrapped(|ui| {
            ui.label("Sort");
            self.render_sort_button(ui, BreachSortField::Date, "Date");
            self.render_sort_button(ui, BreachSortField::Accounts, "Accounts");
            self.render_sort_button(ui, BreachSortField::Status, "Status");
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
                        egui::Button::new(format!("Acknowledge all ({})", pending_ids.len())),
                    )
                    .clicked()
            {
                self.start_acknowledge(pending_ids);
            }
        });

        let breaches = self.filtered_breaches();
        if breaches.is_empty() {
            ui.add_space(10.0);
            ui.label(if self.flatten_breaches().is_empty() {
                "No breach events for monitored emails."
            } else {
                "No breach events match the selected email."
            });
            return;
        }

        egui::ScrollArea::vertical()
            .max_height(500.0)
            .show(ui, |ui| {
                for item in breaches {
                    crate::material_card(ui, theme, |ui| self.render_breach_row(ui, &item));
                    ui.add_space(6.0);
                }
            });
    }

    fn render_breach_row(&mut self, ui: &mut egui::Ui, item: &FlatBreach) {
        ui.horizontal_wrapped(|ui| {
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(display_title(&item.breach)).strong());
                if let Some(domain) = display_domain(&item.breach) {
                    ui.small(domain);
                }
                if item.breach.is_verified {
                    ui.colored_label(app_material::success(), "Verified");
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
                ui.colored_label(app_material::text_secondary(), "Acknowledged");
            } else {
                ui.colored_label(app_material::warning(), "Needs acknowledgement");
                if ui
                    .add_enabled(
                        !self.loading && self.can_mutate_cloud(),
                        egui::Button::new("Acknowledge"),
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
            self.error = Some("Adding these addresses would exceed the current quota.".to_owned());
            return;
        }
        self.email_input.clear();
        self.start_action(WorkerAction::AddEmails(emails));
    }

    fn start_acknowledge(&mut self, ids: Vec<String>) {
        self.start_action(WorkerAction::Acknowledge(ids));
    }

    fn start_fetch(&mut self) {
        self.start_action(WorkerAction::Fetch);
    }

    fn start_action(&mut self, action: WorkerAction) {
        if self.loading {
            return;
        }
        if matches!(&action, WorkerAction::Fetch) && !self.can_fetch_cloud() {
            return;
        }
        if !matches!(&action, WorkerAction::Fetch) && !self.can_mutate_cloud() {
            self.error =
                Some("Kudu Cloud is not connected; this action cannot run yet.".to_owned());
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
                                    format!("Acknowledged {acknowledged} events before a later batch failed: {error}")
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

fn display_title(breach: &KuduBreachEntry) -> &str {
    if breach.is_sensitive {
        "Sensitive breach event"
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

fn connection_color(state: KuduCloudConnectionState) -> egui::Color32 {
    match state {
        KuduCloudConnectionState::Connected => app_material::success(),
        KuduCloudConnectionState::Connecting => app_material::warning(),
        KuduCloudConnectionState::Dormant
        | KuduCloudConnectionState::Disconnected
        | KuduCloudConnectionState::Error => app_material::error(),
    }
}

fn is_subscription_error(error: &str) -> bool {
    error.contains("HTTP 403") || error.contains("HTTP 402")
}
