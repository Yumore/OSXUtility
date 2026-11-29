use crate::language::{self, Language};
use crate::machunt_audit::{read_application_firewall, ApplicationFirewallState};
use eframe::egui;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

type FirewallStatus = Option<ApplicationFirewallState>;

#[derive(Default)]
pub(crate) enum MacosFirewallPanel {
    #[default]
    Unchecked,
    Checking(Receiver<FirewallStatus>),
    Checked(FirewallStatus),
}

impl MacosFirewallPanel {
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, language: Language) {
        let text = |key| language::text(language, key);
        if let Self::Checking(receiver) = self {
            match receiver.try_recv() {
                Ok(result) => *self = Self::Checked(result),
                Err(TryRecvError::Disconnected) => *self = Self::Checked(None),
                Err(TryRecvError::Empty) => {}
            }
        }

        ui.heading(text("macos_firewall_title"));
        let refresh = ui
            .add_enabled(
                !matches!(self, Self::Checking(_)),
                egui::Button::new(text("refresh")),
            )
            .clicked();
        if refresh || matches!(self, Self::Unchecked) {
            self.refresh(ui.ctx());
        }

        match self {
            Self::Unchecked => {}
            Self::Checking(_) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(text("macos_firewall_checking"));
                });
            }
            Self::Checked(Some(ApplicationFirewallState::Enabled)) => {
                ui.colored_label(app_material::success(), text("enabled"));
            }
            Self::Checked(Some(ApplicationFirewallState::BlockAll)) => {
                ui.colored_label(app_material::success(), text("macos_firewall_block_all"));
            }
            Self::Checked(Some(ApplicationFirewallState::Disabled)) => {
                ui.colored_label(app_material::warning(), text("disabled"));
            }
            Self::Checked(None) => {
                ui.colored_label(app_material::warning(), text("macos_firewall_unavailable"));
            }
        }
    }

    fn refresh(&mut self, context: &egui::Context) {
        let (sender, receiver) = mpsc::channel();
        let context = context.clone();
        let worker = thread::Builder::new()
            .name("macos-firewall-status".to_owned())
            .spawn(move || {
                let _ = sender.send(read_application_firewall().ok());
                context.request_repaint();
            });
        *self = match worker {
            Ok(_) => Self::Checking(receiver),
            Err(_) => Self::Checked(None),
        };
    }
}
