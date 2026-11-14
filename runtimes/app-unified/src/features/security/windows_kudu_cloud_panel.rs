use app_core::kudu_cloud::{validate_cloud_api_key, KuduCloudConnectionState};
use app_core::kudu_config::{resolve_settings, KuduSettingsProvider};
use app_material::ThemeMode;
use app_platform_windows::WindowsKuduCloudAgent;
use eframe::egui::{self};
use serde_json::json;
use std::sync::{mpsc, Arc};
use std::thread;

#[derive(Clone, Copy, Debug)]
enum CloudActionKind {
    Link,
    Reconnect,
    Unlink,
}

enum CloudAction {
    Link(String),
    Reconnect,
    Unlink,
}

#[derive(Clone, Copy)]
enum ThreatMonitorPreference {
    CloudSharing,
    LocalNotifications,
}

impl ThreatMonitorPreference {
    fn setting_path(self) -> &'static str {
        match self {
            Self::CloudSharing => "cloud.shareThreatMonitor",
            Self::LocalNotifications => "showThreatNotifications",
        }
    }
}

impl CloudActionKind {
    fn label(self) -> &'static str {
        match self {
            Self::Link => "Link Kudu Cloud device",
            Self::Reconnect => "Reconnect Kudu Cloud",
            Self::Unlink => "Unlink Kudu Cloud device",
        }
    }
}

pub(super) struct WindowsKuduCloudPanel {
    agent: Arc<WindowsKuduCloudAgent>,
    settings: Arc<dyn KuduSettingsProvider>,
    api_key: String,
    busy: bool,
    active_action: Option<CloudActionKind>,
    operation_receiver: Option<mpsc::Receiver<Result<(), String>>>,
    message: Option<(bool, String)>,
    confirm_unlink: bool,
    history_events: Vec<(String, String, String)>,
    share_threat_monitor: Option<bool>,
    show_threat_notifications: Option<bool>,
    preference_receiver: Option<mpsc::Receiver<Result<(bool, bool), String>>>,
    preference_save_previous: Option<(ThreatMonitorPreference, bool)>,
    preference_error: Option<String>,
    preference_message: Option<(bool, String)>,
}

impl WindowsKuduCloudPanel {
    pub(super) fn new(
        agent: Arc<WindowsKuduCloudAgent>,
        settings: Arc<dyn KuduSettingsProvider>,
    ) -> Self {
        let _ = agent.start_if_linked();
        let mut panel = Self {
            agent,
            settings,
            api_key: String::new(),
            busy: false,
            active_action: None,
            operation_receiver: None,
            message: None,
            confirm_unlink: false,
            history_events: Vec::new(),
            share_threat_monitor: None,
            show_threat_notifications: None,
            preference_receiver: None,
            preference_save_previous: None,
            preference_error: None,
            preference_message: None,
        };
        panel.load_threat_monitor_preferences();
        panel
    }

    pub(super) fn is_busy(&self) -> bool {
        self.busy || self.preference_save_previous.is_some()
    }

    pub(super) fn poll_background(
        &mut self,
        context: &egui::Context,
        language: crate::language::Language,
    ) {
        self.poll_operation(language);
        self.poll_preference(language);
        if self.busy || self.preference_receiver.is_some() {
            context.request_repaint_after(std::time::Duration::from_millis(120));
        }
    }

    pub(super) fn take_history_event(&mut self) -> Option<(String, String, String)> {
        if self.history_events.is_empty() {
            None
        } else {
            Some(self.history_events.remove(0))
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        context: &egui::Context,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
        let text = |key| crate::language::text(language, key);
        self.poll_background(context, language);
        let status = self.agent.status();
        ui.heading(text("cloud_panel_title"));
        ui.label(text("cloud_panel_description"));
        ui.add_space(10.0);
        crate::material_card(ui, theme, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(text("cloud_device_connection"));
                ui.colored_label(
                    connection_color(status.state),
                    cloud_connection_label(language, status.state),
                );
            });
            if let Some(device_id) = status.device_id.as_deref() {
                ui.horizontal(|ui| {
                    ui.label(text("cloud_device_id"));
                    ui.monospace(device_id);
                });
            }
            if let Some(linked_at) = status.linked_at.as_deref() {
                ui.label(text("cloud_connection_time").replace("{time}", linked_at));
            }
            if let Some(error) = status.error.as_deref() {
                ui.colored_label(app_material::error(), error);
            }
            if status.has_saved_key {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!self.busy, egui::Button::new(text("cloud_reconnect")))
                        .clicked()
                    {
                        self.launch(CloudAction::Reconnect, CloudActionKind::Reconnect);
                    }
                    if ui
                        .add_enabled(!self.busy, egui::Button::new(text("cloud_unlink_device")))
                        .clicked()
                    {
                        self.confirm_unlink = true;
                    }
                });
            } else {
                ui.label(text("cloud_enter_api_key"));
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.api_key)
                            .password(true)
                            .hint_text(text("cloud_api_key_hint"))
                            .desired_width(360.0),
                    );
                    let key_valid = validate_cloud_api_key(self.api_key.trim()).is_ok();
                    if ui
                        .add_enabled(
                            !self.busy && key_valid,
                            egui::Button::new(text("cloud_link_device")),
                        )
                        .clicked()
                    {
                        let api_key = self.api_key.trim().to_owned();
                        self.api_key.clear();
                        self.launch(CloudAction::Link(api_key), CloudActionKind::Link);
                    }
                    if ui.link(text("cloud_open_kudu")).clicked() {
                        context.open_url(egui::OpenUrl::new_tab("https://cloud.usekudu.com"));
                    }
                });
            }
            if self.busy {
                crate::loading(ui, text("cloud_updating_connection"));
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
            ui.separator();
            ui.strong(text("cloud_threat_privacy_title"));
            match (self.share_threat_monitor, self.show_threat_notifications) {
                (Some(mut share_enabled), Some(mut notifications_enabled)) => {
                    let can_change = self.preference_receiver.is_none() && !self.busy;
                    if ui
                        .add_enabled(
                            can_change,
                            egui::Checkbox::new(
                                &mut share_enabled,
                                text("cloud_share_threat_monitor"),
                            ),
                        )
                        .changed()
                    {
                        self.save_threat_preference(
                            ThreatMonitorPreference::CloudSharing,
                            share_enabled,
                        );
                    }
                    ui.small(text("cloud_share_threat_monitor_description"));
                    if ui
                        .add_enabled(
                            can_change,
                            egui::Checkbox::new(
                                &mut notifications_enabled,
                                text("cloud_local_threat_notifications"),
                            ),
                        )
                        .changed()
                    {
                        self.save_threat_preference(
                            ThreatMonitorPreference::LocalNotifications,
                            notifications_enabled,
                        );
                    }
                    ui.small(text("cloud_local_threat_notifications_description"));
                }
                _ if self.preference_receiver.is_some() => {
                    crate::loading(ui, text("cloud_loading_threat_preferences"))
                }
                _ => {
                    ui.label(text("cloud_threat_preferences_unavailable"));
                }
            }
            if self.preference_receiver.is_some() && self.preference_save_previous.is_some() {
                crate::loading(ui, text("cloud_saving_threat_preferences"));
            }
            if let Some(error) = &self.preference_error {
                ui.colored_label(
                    app_material::error(),
                    localize_preference_error(error, language),
                );
                if ui
                    .add_enabled(
                        self.preference_receiver.is_none() && !self.busy,
                        egui::Button::new(text("cloud_reload_preferences")),
                    )
                    .clicked()
                {
                    self.load_threat_monitor_preferences();
                }
            }
            if let Some((success, message)) = &self.preference_message {
                ui.colored_label(
                    if *success {
                        app_material::success()
                    } else {
                        app_material::error()
                    },
                    message,
                );
            }
        });

        if status.has_saved_key {
            context.request_repaint_after(std::time::Duration::from_secs(5));
        }
        ui.add_space(8.0);
        ui.small(text("cloud_breach_monitor_note"));

        if self.confirm_unlink {
            let mut open = true;
            egui::Window::new(text("cloud_unlink_dialog_title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .open(&mut open)
                .show(context, |ui| {
                    ui.label(text("cloud_unlink_dialog_description"));
                    ui.horizontal(|ui| {
                        if ui.button(text("cloud_cancel")).clicked() {
                            self.confirm_unlink = false;
                        }
                        if ui
                            .add_enabled(
                                !self.busy,
                                egui::Button::new(text("cloud_confirm_unlink")),
                            )
                            .clicked()
                        {
                            self.confirm_unlink = false;
                            self.launch(CloudAction::Unlink, CloudActionKind::Unlink);
                        }
                    });
                });
            if !open {
                self.confirm_unlink = false;
            }
        }
    }

    fn launch(&mut self, action: CloudAction, kind: CloudActionKind) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.active_action = Some(kind);
        self.message = None;
        let agent = Arc::clone(&self.agent);
        let (sender, receiver) = mpsc::channel();
        self.operation_receiver = Some(receiver);
        thread::spawn(move || {
            let result = match action {
                CloudAction::Link(api_key) => agent.link(&api_key),
                CloudAction::Reconnect => agent.reconnect(),
                CloudAction::Unlink => agent.unlink(),
            };
            let _ = sender.send(result);
        });
    }

    fn load_threat_monitor_preferences(&mut self) {
        if self.preference_receiver.is_some() || self.preference_save_previous.is_some() {
            return;
        }
        self.preference_error = None;
        self.preference_message = None;
        let settings = Arc::clone(&self.settings);
        let (sender, receiver) = mpsc::channel();
        self.preference_receiver = Some(receiver);
        thread::spawn(move || {
            let _ = sender.send(read_threat_monitor_preferences(settings.as_ref()));
        });
    }

    fn save_threat_preference(&mut self, preference: ThreatMonitorPreference, enabled: bool) {
        let previous = match preference {
            ThreatMonitorPreference::CloudSharing => self.share_threat_monitor,
            ThreatMonitorPreference::LocalNotifications => self.show_threat_notifications,
        };
        let Some(previous) = previous else {
            return;
        };
        if self.preference_receiver.is_some() || self.busy {
            return;
        }
        self.set_threat_preference(preference, enabled);
        self.preference_save_previous = Some((preference, previous));
        self.preference_error = None;
        self.preference_message = None;
        let settings = Arc::clone(&self.settings);
        let (sender, receiver) = mpsc::channel();
        self.preference_receiver = Some(receiver);
        thread::spawn(move || {
            let result = settings
                .update_setting(preference.setting_path(), json!(enabled))
                .and_then(|config| read_threat_monitor_preferences_from_config(Some(config)));
            let _ = sender.send(result);
        });
    }

    fn poll_preference(&mut self, language: crate::language::Language) {
        let Some(receiver) = self.preference_receiver.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok((share_enabled, notifications_enabled))) => {
                let pending_save = self.preference_save_previous.take();
                self.share_threat_monitor = Some(share_enabled);
                self.show_threat_notifications = Some(notifications_enabled);
                self.preference_error = None;
                self.preference_message = pending_save.map(|(preference, enabled)| {
                    let message = match preference {
                        ThreatMonitorPreference::CloudSharing if enabled => {
                            crate::language::text(language, "cloud_share_enabled")
                        }
                        ThreatMonitorPreference::CloudSharing => {
                            crate::language::text(language, "cloud_share_disabled")
                        }
                        ThreatMonitorPreference::LocalNotifications if enabled => {
                            crate::language::text(language, "cloud_local_alerts_enabled")
                        }
                        ThreatMonitorPreference::LocalNotifications => {
                            crate::language::text(language, "cloud_local_alerts_disabled")
                        }
                    };
                    (true, message.to_owned())
                });
                self.preference_receiver = None;
            }
            Ok(Err(error)) => {
                if let Some((preference, previous)) = self.preference_save_previous.take() {
                    self.set_threat_preference(preference, previous);
                }
                self.preference_error = Some(error);
                self.preference_message = None;
                self.preference_receiver = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                if let Some((preference, previous)) = self.preference_save_previous.take() {
                    self.set_threat_preference(preference, previous);
                }
                self.preference_error = Some(
                    crate::language::text(language, "cloud_preference_stopped_unexpectedly")
                        .to_owned(),
                );
                self.preference_message = None;
                self.preference_receiver = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn set_threat_preference(&mut self, preference: ThreatMonitorPreference, value: bool) {
        match preference {
            ThreatMonitorPreference::CloudSharing => self.share_threat_monitor = Some(value),
            ThreatMonitorPreference::LocalNotifications => {
                self.show_threat_notifications = Some(value)
            }
        }
    }

    fn poll_operation(&mut self, language: crate::language::Language) {
        let Some(receiver) = self.operation_receiver.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(result) => {
                self.busy = false;
                let action = self.active_action.take();
                self.message = Some(match &result {
                    Ok(()) => (
                        true,
                        crate::language::text(language, "cloud_operation_submitted").to_owned(),
                    ),
                    Err(error) => (false, error.clone()),
                });
                if let Some(action) = action {
                    self.history_events.push((
                        action.label().to_owned(),
                        "Kudu Cloud".to_owned(),
                        if result.is_ok() {
                            "Operation accepted; no API key was recorded.".to_owned()
                        } else {
                            "Operation failed; details are shown in the Cloud panel. No API key was recorded.".to_owned()
                        },
                    ));
                }
                self.operation_receiver = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.busy = false;
                self.active_action = None;
                self.message = Some((
                    false,
                    crate::language::text(language, "cloud_operation_stopped_unexpectedly").into(),
                ));
                self.history_events.push((
                    "Kudu Cloud operation".to_owned(),
                    "Kudu Cloud".to_owned(),
                    "Operation stopped unexpectedly.".to_owned(),
                ));
                self.operation_receiver = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
}

fn read_threat_monitor_preferences(
    settings: &dyn KuduSettingsProvider,
) -> Result<(bool, bool), String> {
    read_threat_monitor_preferences_from_config(settings.read_config()?)
}

fn read_threat_monitor_preferences_from_config(
    config: Option<serde_json::Value>,
) -> Result<(bool, bool), String> {
    let settings = resolve_settings(config)?;
    let cloud_sharing = settings
        .get("cloud")
        .and_then(|cloud| cloud.get("shareThreatMonitor"))
        .and_then(serde_json::Value::as_bool)
        .ok_or_else(|| "Kudu Cloud threat-sharing preference is unavailable.".to_owned())?;
    let local_notifications = settings
        .get("showThreatNotifications")
        .and_then(serde_json::Value::as_bool)
        .ok_or_else(|| "Local ThreatMonitor notification preference is unavailable.".to_owned())?;
    Ok((cloud_sharing, local_notifications))
}

impl Drop for WindowsKuduCloudPanel {
    fn drop(&mut self) {
        self.agent.shutdown();
    }
}

fn connection_color(state: KuduCloudConnectionState) -> egui::Color32 {
    match state {
        KuduCloudConnectionState::Connected => app_material::success(),
        KuduCloudConnectionState::Connecting | KuduCloudConnectionState::Disconnected => {
            app_material::warning()
        }
        KuduCloudConnectionState::Error => app_material::error(),
        KuduCloudConnectionState::Dormant => app_material::text_secondary(),
    }
}

fn cloud_connection_label(
    language: crate::language::Language,
    state: KuduCloudConnectionState,
) -> &'static str {
    let key = match state {
        KuduCloudConnectionState::Dormant => "cloud_state_dormant",
        KuduCloudConnectionState::Connecting => "cloud_state_connecting",
        KuduCloudConnectionState::Connected => "cloud_state_connected",
        KuduCloudConnectionState::Disconnected => "cloud_state_disconnected",
        KuduCloudConnectionState::Error => "cloud_state_error",
    };
    crate::language::text(language, key)
}

fn localize_preference_error<'a>(error: &'a str, language: crate::language::Language) -> &'a str {
    let key = match error {
        "Kudu Cloud threat-sharing preference is unavailable." => {
            "cloud_error_share_preference_unavailable"
        }
        "Local ThreatMonitor notification preference is unavailable." => {
            "cloud_error_local_notification_preference_unavailable"
        }
        _ => return error,
    };
    crate::language::text(language, key)
}
