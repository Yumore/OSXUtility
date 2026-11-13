use app_core::kudu_cloud::{validate_cloud_api_key, KuduCloudConnectionState};
use app_material::ThemeMode;
use app_platform_windows::WindowsKuduCloudAgent;
use eframe::egui::{self};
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
    api_key: String,
    busy: bool,
    active_action: Option<CloudActionKind>,
    operation_receiver: Option<mpsc::Receiver<Result<(), String>>>,
    message: Option<(bool, String)>,
    confirm_unlink: bool,
    history_events: Vec<(String, String, String)>,
}

impl WindowsKuduCloudPanel {
    pub(super) fn new(agent: Arc<WindowsKuduCloudAgent>) -> Self {
        let _ = agent.start_if_linked();
        Self {
            agent,
            api_key: String::new(),
            busy: false,
            active_action: None,
            operation_receiver: None,
            message: None,
            confirm_unlink: false,
            history_events: Vec::new(),
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.busy
    }

    pub(super) fn poll_background(&mut self, context: &egui::Context) {
        self.poll_operation();
        if self.busy {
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

    pub(super) fn show(&mut self, ui: &mut egui::Ui, context: &egui::Context, theme: ThemeMode) {
        self.poll_background(context);
        let status = self.agent.status();
        ui.heading("Kudu Cloud connection");
        ui.label("Link this device to Kudu Cloud to use its private channel. Cloud commands are not executed on this device.");
        ui.add_space(10.0);
        crate::material_card(ui, theme, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong("Device connection");
                ui.colored_label(connection_color(status.state), status.state.label());
            });
            if let Some(device_id) = status.device_id.as_deref() {
                ui.horizontal(|ui| {
                    ui.label("Device ID");
                    ui.monospace(device_id);
                });
            }
            if let Some(linked_at) = status.linked_at.as_deref() {
                ui.label(format!("Connection time: {linked_at}"));
            }
            if let Some(error) = status.error.as_deref() {
                ui.colored_label(app_material::error(), error);
            }
            if status.has_saved_key {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!self.busy, egui::Button::new("Reconnect"))
                        .clicked()
                    {
                        self.launch(CloudAction::Reconnect, CloudActionKind::Reconnect);
                    }
                    if ui
                        .add_enabled(!self.busy, egui::Button::new("Unlink device"))
                        .clicked()
                    {
                        self.confirm_unlink = true;
                    }
                });
            } else {
                ui.label("Enter a Kudu Cloud API key. The device will be registered before connecting the private channel.");
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.api_key)
                            .password(true)
                            .hint_text("API key")
                            .desired_width(360.0),
                    );
                    let key_valid = validate_cloud_api_key(self.api_key.trim()).is_ok();
                    if ui
                        .add_enabled(!self.busy && key_valid, egui::Button::new("Link device"))
                        .clicked()
                    {
                        let api_key = self.api_key.trim().to_owned();
                        self.api_key.clear();
                        self.launch(CloudAction::Link(api_key), CloudActionKind::Link);
                    }
                    if ui.link("Open Kudu Cloud").clicked() {
                        context.open_url(egui::OpenUrl::new_tab("https://cloud.usekudu.com"));
                    }
                });
            }
            if self.busy {
                crate::loading(ui, "Updating Kudu Cloud connection...");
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
        });

        if status.has_saved_key {
            context.request_repaint_after(std::time::Duration::from_secs(5));
        }
        ui.add_space(8.0);
        ui.small("Threat-monitor upload follows the saved shareThreatMonitor preference and runs only while connected. Breach monitoring reads existing results while linked; email changes and event acknowledgements require user actions.");

        if self.confirm_unlink {
            let mut open = true;
            egui::Window::new("Unlink Kudu Cloud device")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .open(&mut open)
                .show(context, |ui| {
                    ui.label("This disconnects the local agent and clears its saved API key. It does not unregister the device in Kudu Cloud.");
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            self.confirm_unlink = false;
                        }
                        if ui
                            .add_enabled(!self.busy, egui::Button::new("Confirm unlink"))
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

    fn poll_operation(&mut self) {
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
                        "Operation submitted. Connection status updates after private-channel subscription.".to_owned(),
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
                    "The Kudu Cloud operation stopped unexpectedly.".into(),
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
