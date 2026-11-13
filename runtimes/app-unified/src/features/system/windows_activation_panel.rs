use crate::windows_activation_result::ActivationAttemptResult;
use app_core::cancellation::CancellationToken;
use app_core::windows_activation::{WindowsActivationConfirmation, WindowsActivationStatus};
use eframe::egui;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

pub(super) trait WindowsActivationPanelService: Send + Sync {
    fn read_status(&self) -> Result<WindowsActivationStatus, String>;
    fn open_activation_settings(&self) -> Result<(), String>;
    fn attempt_installed_license_activation(
        &self,
        confirmation: WindowsActivationConfirmation,
        cancellation: &CancellationToken,
    ) -> Result<ActivationAttemptResult, String>;
}

type StatusReceiver = mpsc::Receiver<Result<WindowsActivationStatus, String>>;
type AttemptReceiver = mpsc::Receiver<Result<ActivationAttemptResult, String>>;

pub(super) struct WindowsActivationPanel {
    service: Arc<dyn WindowsActivationPanelService>,
    status: Option<WindowsActivationStatus>,
    status_error: Option<String>,
    status_receiver: Option<StatusReceiver>,
    status_loaded: bool,
    status_loading: bool,
    attempt_receiver: Option<AttemptReceiver>,
    attempt_running: bool,
    attempt_cancellation: CancellationToken,
    attempt_summary: Option<ActivationAttemptResult>,
    attempt_error: Option<String>,
    confirmation_open: bool,
    organization_managed_confirmed: bool,
    history_events: Vec<(String, String, String)>,
}

impl WindowsActivationPanel {
    pub(super) fn new(service: Arc<dyn WindowsActivationPanelService>) -> Self {
        Self {
            service,
            status: None,
            status_error: None,
            status_receiver: None,
            status_loaded: false,
            status_loading: false,
            attempt_receiver: None,
            attempt_running: false,
            attempt_cancellation: CancellationToken::default(),
            attempt_summary: None,
            attempt_error: None,
            confirmation_open: false,
            organization_managed_confirmed: false,
            history_events: Vec::new(),
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.status_loading || self.attempt_running
    }

    pub(super) fn take_history_event(&mut self) -> Option<(String, String, String)> {
        if self.history_events.is_empty() {
            None
        } else {
            Some(self.history_events.remove(0))
        }
    }

    pub(super) fn poll(&mut self, context: &egui::Context) {
        if let Some(receiver) = self.status_receiver.as_ref() {
            match receiver.try_recv() {
                Ok(result) => {
                    self.status_loading = false;
                    self.status_loaded = true;
                    match result {
                        Ok(status) => {
                            self.status = Some(status);
                            self.status_error = None;
                        }
                        Err(error) => {
                            self.status = None;
                            self.status_error = Some(error);
                        }
                    }
                    self.status_receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.status_loading = false;
                    self.status_loaded = true;
                    self.status_error =
                        Some("Windows activation status reader stopped unexpectedly.".to_owned());
                    self.status_receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        if let Some(receiver) = self.attempt_receiver.as_ref() {
            match receiver.try_recv() {
                Ok(result) => {
                    self.attempt_running = false;
                    self.status_loaded = false;
                    match result {
                        Ok(result) => {
                            self.attempt_error = None;
                            self.history_events.push((
                                "Windows activation attempt".to_owned(),
                                "Windows Activation".to_owned(),
                                activation_history_detail(&result).to_owned(),
                            ));
                            self.attempt_summary = Some(result);
                        }
                        Err(error) => {
                            self.attempt_error = Some(error);
                            self.history_events.push((
                                "Windows activation attempt failed".to_owned(),
                                "Windows Activation".to_owned(),
                                "Activation request failed; sensitive process output was omitted."
                                    .to_owned(),
                            ));
                        }
                    }
                    self.attempt_receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.attempt_running = false;
                    self.attempt_error =
                        Some("Windows activation worker stopped unexpectedly.".to_owned());
                    self.history_events.push((
                        "Windows activation attempt failed".to_owned(),
                        "Windows Activation".to_owned(),
                        "The activation worker stopped unexpectedly.".to_owned(),
                    ));
                    self.attempt_receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(200));
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        other_operations_busy: bool,
    ) {
        if !self.status_loaded && !self.status_loading && !self.attempt_running {
            self.start_status_read();
        }

        egui::ScrollArea::vertical()
            .id_salt("unified_windows_activation_page")
            .show(ui, |ui| {
                crate::material_card(ui, theme, |ui| {
                    ui.heading("Windows activation");
                    ui.label("Reads Windows Software Licensing status only. It never reads or changes a product key and does not attempt activation automatically.");
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                !self.is_busy(),
                                egui::Button::new("Refresh status"),
                            )
                            .clicked()
                        {
                            self.status_loaded = false;
                            self.start_status_read();
                        }
                        if ui.button("Open Windows activation settings").clicked() {
                            if let Err(error) = self.service.open_activation_settings() {
                                self.attempt_error = Some(error);
                            }
                        }
                        let can_attempt = self.status.as_ref().is_some_and(can_attempt_activation);
                        if ui
                            .add_enabled(
                                can_attempt && !self.is_busy() && !other_operations_busy,
                                egui::Button::new("Try the installed license"),
                            )
                            .clicked()
                        {
                            self.organization_managed_confirmed = false;
                            self.confirmation_open = true;
                        }
                        if self.attempt_running && ui.button("Cancel attempt").clicked() {
                            self.attempt_cancellation.cancel();
                        }
                    });

                    if self.status_loading {
                        crate::loading(ui, "Reading Windows licensing status...");
                    }
                    if let Some(status) = &self.status {
                        render_status(ui, status);
                    } else if let Some(error) = &self.status_error {
                        ui.colored_label(app_material::error(), error);
                    }

                    if self.attempt_running {
                        ui.label("The activation attempt is running in the background. You can change pages; its status will be retained.");
                    }
                    if let Some(error) = &self.attempt_error {
                        ui.colored_label(app_material::error(), error);
                    }
                    if let Some(summary) = &self.attempt_summary {
                        render_attempt_summary(ui, summary);
                    }
                });
            });

        self.show_confirmation(ui, theme, other_operations_busy);
    }

    fn start_status_read(&mut self) {
        if self.status_loading || self.attempt_running {
            return;
        }
        self.status_error = None;
        let service = Arc::clone(&self.service);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(service.read_status());
        });
        self.status_loading = true;
        self.status_receiver = Some(receiver);
    }

    fn start_activation(&mut self) {
        if self.is_busy() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let service = Arc::clone(&self.service);
        let cancellation = CancellationToken::default();
        self.attempt_cancellation = cancellation.clone();
        let confirmation = WindowsActivationConfirmation {
            confirmed: true,
            organization_managed_confirmed: self.organization_managed_confirmed,
        };
        thread::spawn(move || {
            let _ = sender
                .send(service.attempt_installed_license_activation(confirmation, &cancellation));
        });
        self.attempt_error = None;
        self.attempt_summary = None;
        self.attempt_running = true;
        self.attempt_receiver = Some(receiver);
    }

    fn show_confirmation(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        other_operations_busy: bool,
    ) {
        if !self.confirmation_open {
            return;
        }
        let Some(status) = self.status.as_ref() else {
            self.confirmation_open = false;
            return;
        };
        let organization_managed = status.channel.requires_organization_confirmation();
        let mut open = self.confirmation_open;
        let mut confirmed = false;
        let mut close_requested = false;
        egui::Window::new("Confirm Windows activation attempt")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                crate::material_card(ui, theme, |ui| {
                    ui.label(format!(
                        "License channel: {}; current state: {}.",
                        status.channel.label(),
                        status.license_state.label()
                    ));
                    ui.label("Windows will run its built-in slmgr.vbs /ato command for the currently installed license. This may contact Microsoft or a configured organization activation service. It does not install or change a product key, and the running command can be cancelled.");
                    if organization_managed {
                        ui.checkbox(
                            &mut self.organization_managed_confirmed,
                            "I confirm this device is lawfully managed by the organization and authorize its configured activation service.",
                        );
                    }
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                (!organization_managed || self.organization_managed_confirmed)
                                    && !other_operations_busy,
                                egui::Button::new("Confirm and try activation"),
                            )
                            .clicked()
                        {
                            confirmed = true;
                        }
                        if ui.button("Back").clicked() {
                            close_requested = true;
                        }
                    });
                });
            });
        if close_requested {
            open = false;
        }
        self.confirmation_open = open && !confirmed;
        if confirmed {
            self.start_activation();
        }
    }
}

impl Drop for WindowsActivationPanel {
    fn drop(&mut self) {
        self.attempt_cancellation.cancel();
    }
}

fn render_status(ui: &mut egui::Ui, status: &WindowsActivationStatus) {
    egui::Grid::new("unified_windows_activation_status_grid")
        .num_columns(2)
        .spacing([18.0, 10.0])
        .show(ui, |ui| {
            ui.label("Windows edition");
            ui.label(&status.edition);
            ui.end_row();
            ui.label("License channel");
            ui.label(status.channel.label());
            ui.end_row();
            ui.label("License state");
            ui.label(status.license_state.label());
            ui.end_row();
            if let Some(reason) = status.license_status_reason_hex() {
                ui.label("Status reason");
                ui.monospace(reason);
                ui.end_row();
            }
            if let Some(detail) = status.channel.detail() {
                ui.label("Channel detail");
                ui.label(detail);
                ui.end_row();
            }
            if let Some(minutes) = status.grace_period_minutes.filter(|minutes| *minutes > 0) {
                ui.label("Grace period");
                ui.label(format_grace_period(minutes));
                ui.end_row();
            }
        });
    if let Some(message) = &status.diagnostic_message {
        ui.label(message);
    }
    if status.organization_managed_hint {
        ui.colored_label(
            app_material::warning(),
            "An organization-managed channel is only a hint; it does not establish device ownership. Confirm lawful management before proceeding.",
        );
    }
}

fn render_attempt_summary(ui: &mut egui::Ui, result: &ActivationAttemptResult) {
    let (color, label) = if result.cancelled {
        (app_material::warning(), "Activation attempt cancelled")
    } else if result.succeeded {
        (
            app_material::success(),
            "Windows reported that the activation command completed",
        )
    } else if result.timed_out {
        (app_material::error(), "Activation attempt timed out")
    } else {
        (app_material::error(), "Activation command did not succeed")
    };
    ui.colored_label(color, label);
    ui.label(format!(
        "Exit code: {}; elapsed: {} ms",
        result
            .exit_code
            .map_or_else(|| "unavailable".to_owned(), |value| value.to_string()),
        result.elapsed_milliseconds
    ));
    if !result.output.trim().is_empty() {
        egui::CollapsingHeader::new("Windows response (sensitive key fields are hidden)")
            .default_open(false)
            .show(ui, |ui| {
                ui.label(&result.output);
            });
    }
}

fn can_attempt_activation(status: &WindowsActivationStatus) -> bool {
    status.has_installed_license && status.license_state.is_known() && status.channel.is_known()
}

fn format_grace_period(minutes: u32) -> String {
    if minutes >= 24 * 60 {
        format!("About {} days", minutes / (24 * 60))
    } else if minutes >= 60 {
        format!("About {} hours", minutes / 60)
    } else {
        format!("About {minutes} minutes")
    }
}

fn activation_history_detail(result: &ActivationAttemptResult) -> &'static str {
    if result.cancelled {
        "The activation command was cancelled; process output was omitted."
    } else if result.succeeded {
        "Windows reported that the activation command completed; process output was omitted."
    } else if result.timed_out {
        "The activation command timed out; process output was omitted."
    } else {
        "The activation command did not succeed; process output was omitted."
    }
}
