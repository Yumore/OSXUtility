use crate::windows_activation_result::ActivationAttemptResult;
use app_core::cancellation::CancellationToken;
use app_core::windows_activation::{
    WindowsActivationConfirmation, WindowsActivationStatus, WindowsLicenseChannel,
    WindowsLicenseState,
};
use eframe::egui;
use std::sync::{Arc, mpsc};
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

    pub(super) fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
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
                    self.status_error = Some(
                        activation_text(language, "activation_error_status_reader").to_owned(),
                    );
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
                                activation_text(language, "activation_history_attempt").to_owned(),
                                activation_text(language, "activation_title").to_owned(),
                                activation_history_detail(language, &result).to_owned(),
                            ));
                            self.attempt_summary = Some(result);
                        }
                        Err(error) => {
                            self.attempt_error = Some(error);
                            self.history_events.push((
                                activation_text(language, "activation_history_failed").to_owned(),
                                activation_text(language, "activation_title").to_owned(),
                                activation_text(language, "activation_history_failed_detail")
                                    .to_owned(),
                            ));
                        }
                    }
                    self.attempt_receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.attempt_running = false;
                    self.attempt_error =
                        Some(activation_text(language, "activation_error_worker").to_owned());
                    self.history_events.push((
                        activation_text(language, "activation_history_failed").to_owned(),
                        activation_text(language, "activation_title").to_owned(),
                        activation_text(language, "activation_error_worker").to_owned(),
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
        language: crate::language::Language,
    ) {
        if !self.status_loaded && !self.status_loading && !self.attempt_running {
            self.start_status_read();
        }

        egui::ScrollArea::vertical()
            .id_salt("unified_windows_activation_page")
            .show(ui, |ui| {
                crate::material_card(ui, theme, |ui| {
                    ui.heading(activation_text(language, "activation_title"));
                    ui.label(activation_text(language, "activation_description"));
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                !self.is_busy(),
                                egui::Button::new(activation_text(
                                    language,
                                    "activation_refresh_status",
                                )),
                            )
                            .clicked()
                        {
                            self.status_loaded = false;
                            self.start_status_read();
                        }
                        if ui
                            .button(activation_text(language, "activation_open_settings"))
                            .clicked()
                        {
                            if let Err(error) = self.service.open_activation_settings() {
                                self.attempt_error = Some(error);
                            }
                        }
                        let can_attempt = self.status.as_ref().is_some_and(can_attempt_activation);
                        if ui
                            .add_enabled(
                                can_attempt && !self.is_busy() && !other_operations_busy,
                                egui::Button::new(activation_text(
                                    language,
                                    "activation_try_installed_license",
                                )),
                            )
                            .clicked()
                        {
                            self.organization_managed_confirmed = false;
                            self.confirmation_open = true;
                        }
                        if self.attempt_running
                            && ui
                                .button(activation_text(language, "activation_cancel_attempt"))
                                .clicked()
                        {
                            self.attempt_cancellation.cancel();
                        }
                    });

                    if self.status_loading {
                        crate::loading(ui, activation_text(language, "activation_loading_status"));
                    }
                    if let Some(status) = &self.status {
                        render_status(ui, status, language);
                    } else if let Some(error) = &self.status_error {
                        ui.colored_label(app_material::error(), error);
                    }

                    if self.attempt_running {
                        ui.label(activation_text(language, "activation_running_background"));
                    }
                    if let Some(error) = &self.attempt_error {
                        ui.colored_label(app_material::error(), error);
                    }
                    if let Some(summary) = &self.attempt_summary {
                        render_attempt_summary(ui, summary, language);
                    }
                });
            });

        self.show_confirmation(ui, theme, other_operations_busy, language);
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
        language: crate::language::Language,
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
        egui::Window::new(activation_text(language, "activation_confirm_title"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                crate::material_card(ui, theme, |ui| {
                    ui.label(
                        activation_text(language, "activation_confirm_status")
                            .replace(
                                "{channel}",
                                activation_channel_label(language, &status.channel),
                            )
                            .replace(
                                "{state}",
                                activation_state_label(language, status.license_state),
                            ),
                    );
                    ui.label(activation_text(language, "activation_confirm_description"));
                    if organization_managed {
                        ui.checkbox(
                            &mut self.organization_managed_confirmed,
                            activation_text(language, "activation_organization_confirmation"),
                        );
                    }
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                (!organization_managed || self.organization_managed_confirmed)
                                    && !other_operations_busy,
                                egui::Button::new(activation_text(
                                    language,
                                    "activation_confirm_and_try",
                                )),
                            )
                            .clicked()
                        {
                            confirmed = true;
                        }
                        if ui
                            .button(activation_text(language, "activation_back"))
                            .clicked()
                        {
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

fn render_status(
    ui: &mut egui::Ui,
    status: &WindowsActivationStatus,
    language: crate::language::Language,
) {
    egui::Grid::new("unified_windows_activation_status_grid")
        .num_columns(2)
        .spacing([18.0, 10.0])
        .show(ui, |ui| {
            ui.label(activation_text(language, "activation_edition"));
            ui.label(&status.edition);
            ui.end_row();
            ui.label(activation_text(language, "activation_channel"));
            ui.label(activation_channel_label(language, &status.channel));
            ui.end_row();
            ui.label(activation_text(language, "activation_license_state"));
            ui.label(activation_state_label(language, status.license_state));
            ui.end_row();
            if let Some(reason) = status.license_status_reason_hex() {
                ui.label(activation_text(language, "activation_status_reason"));
                ui.monospace(reason);
                ui.end_row();
            }
            if let Some(detail) = status.channel.detail() {
                ui.label(activation_text(language, "activation_channel_detail"));
                ui.label(detail);
                ui.end_row();
            }
            if let Some(minutes) = status.grace_period_minutes.filter(|minutes| *minutes > 0) {
                ui.label(activation_text(language, "activation_grace_period"));
                ui.label(format_grace_period(language, minutes));
                ui.end_row();
            }
        });
    if let Some(message) = &status.diagnostic_message {
        ui.label(message);
    }
    if status.organization_managed_hint {
        ui.colored_label(
            app_material::warning(),
            activation_text(language, "activation_organization_hint_warning"),
        );
    }
}

fn render_attempt_summary(
    ui: &mut egui::Ui,
    result: &ActivationAttemptResult,
    language: crate::language::Language,
) {
    let (color, label) = if result.cancelled {
        (
            app_material::warning(),
            activation_text(language, "activation_result_cancelled"),
        )
    } else if result.succeeded {
        (
            app_material::success(),
            activation_text(language, "activation_result_completed"),
        )
    } else if result.timed_out {
        (
            app_material::error(),
            activation_text(language, "activation_result_timed_out"),
        )
    } else {
        (
            app_material::error(),
            activation_text(language, "activation_result_failed"),
        )
    };
    ui.colored_label(color, label);
    let exit_code = result.exit_code.map_or_else(
        || activation_text(language, "activation_unavailable").to_owned(),
        |value| value.to_string(),
    );
    ui.label(
        activation_text(language, "activation_exit_elapsed")
            .replace("{code}", &exit_code)
            .replace("{milliseconds}", &result.elapsed_milliseconds.to_string()),
    );
    if !result.output.trim().is_empty() {
        egui::CollapsingHeader::new(activation_text(language, "activation_windows_response"))
            .default_open(false)
            .show(ui, |ui| {
                ui.label(&result.output);
            });
    }
}

fn can_attempt_activation(status: &WindowsActivationStatus) -> bool {
    status.has_installed_license && status.license_state.is_known() && status.channel.is_known()
}

fn format_grace_period(language: crate::language::Language, minutes: u32) -> String {
    if minutes >= 24 * 60 {
        activation_text(language, "activation_grace_days")
            .replace("{count}", &(minutes / (24 * 60)).to_string())
    } else if minutes >= 60 {
        activation_text(language, "activation_grace_hours")
            .replace("{count}", &(minutes / 60).to_string())
    } else {
        activation_text(language, "activation_grace_minutes")
            .replace("{count}", &minutes.to_string())
    }
}

fn activation_history_detail(
    language: crate::language::Language,
    result: &ActivationAttemptResult,
) -> &'static str {
    if result.cancelled {
        activation_text(language, "activation_history_cancelled_detail")
    } else if result.succeeded {
        activation_text(language, "activation_history_completed_detail")
    } else if result.timed_out {
        activation_text(language, "activation_history_timed_out_detail")
    } else {
        activation_text(language, "activation_history_command_failed_detail")
    }
}

fn activation_text(language: crate::language::Language, key: &str) -> &'static str {
    crate::language::text(language, key)
}

fn activation_channel_label(
    language: crate::language::Language,
    channel: &WindowsLicenseChannel,
) -> &'static str {
    match channel {
        WindowsLicenseChannel::Retail => activation_text(language, "activation_channel_retail"),
        WindowsLicenseChannel::Oem => activation_text(language, "activation_channel_oem"),
        WindowsLicenseChannel::VolumeMak => activation_text(language, "activation_channel_mak"),
        WindowsLicenseChannel::OrganizationManaged => {
            activation_text(language, "activation_channel_organization")
        }
        WindowsLicenseChannel::Other(_) => activation_text(language, "activation_channel_other"),
        WindowsLicenseChannel::Unknown => activation_text(language, "activation_unknown"),
    }
}

fn activation_state_label(
    language: crate::language::Language,
    state: WindowsLicenseState,
) -> &'static str {
    match state {
        WindowsLicenseState::Licensed => activation_text(language, "activation_state_licensed"),
        WindowsLicenseState::Unlicensed => activation_text(language, "activation_state_unlicensed"),
        WindowsLicenseState::OutOfBoxGrace => {
            activation_text(language, "activation_state_out_of_box_grace")
        }
        WindowsLicenseState::OutOfToleranceGrace => {
            activation_text(language, "activation_state_out_of_tolerance_grace")
        }
        WindowsLicenseState::NonGenuineGrace => {
            activation_text(language, "activation_state_non_genuine_grace")
        }
        WindowsLicenseState::Notification => {
            activation_text(language, "activation_state_notification")
        }
        WindowsLicenseState::ExtendedGrace => {
            activation_text(language, "activation_state_extended_grace")
        }
        WindowsLicenseState::Unknown(_) => activation_text(language, "activation_unknown"),
    }
}
