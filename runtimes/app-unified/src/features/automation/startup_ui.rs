use crate::{loading, material_card, startup, UnifiedApp};
use app_core::kudu_startup::{StartupImpact, StartupItem, StartupSource};
use eframe::egui;
use std::sync::mpsc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum StartupAction {
    SetEnabled(bool),
    Delete,
}

impl StartupAction {
    fn title(self) -> &'static str {
        match self {
            Self::SetEnabled(true) => "Enable startup item",
            Self::SetEnabled(false) => "Disable startup item",
            Self::Delete => "Remove startup item",
        }
    }

    fn button(self) -> &'static str {
        match self {
            Self::SetEnabled(true) => "Enable",
            Self::SetEnabled(false) => "Disable",
            Self::Delete => "Remove permanently",
        }
    }
}

impl UnifiedApp {
    pub(super) fn show_startup(&mut self, ui: &mut egui::Ui) {
        ui.heading("Startup items");
        ui.label("Review Windows login commands, scheduled tasks, and startup folders. Changes require confirmation.");
        ui.add_space(8.0);
        if !startup::supported() {
            ui.colored_label(
                app_material::warning(),
                "This platform's startup item adapter is still being migrated.",
            );
            return;
        }
        if !self.startup_scan_attempted {
            self.refresh_startup();
        }
        if !self.startup_boot_trace_attempted {
            self.refresh_startup_boot_trace();
        }
        self.show_startup_boot_trace(ui);
        ui.separator();
        ui.horizontal(|ui| {
            ui.heading("Login startup entries");
            if ui
                .add_enabled(
                    self.pending_startup_scan.is_none() && self.pending_startup_action.is_none(),
                    egui::Button::new("Rescan"),
                )
                .clicked()
            {
                self.refresh_startup();
            }
        });
        if self.pending_startup_scan.is_some() {
            loading(ui, "Scanning startup entries...");
        }
        if let Some(message) = &self.startup_message {
            ui.colored_label(app_material::success(), message);
        }
        if let Some(error) = &self.startup_error {
            ui.colored_label(app_material::error(), error);
        }
        let Some(report) = self.startup_report.clone() else {
            return;
        };
        ui.label(format!(
            "{} entries · {} enabled · {} disabled · {} unknown · {} stale targets",
            report.items.len(),
            report
                .items
                .iter()
                .filter(|item| item.enabled == Some(true))
                .count(),
            report
                .items
                .iter()
                .filter(|item| item.enabled == Some(false))
                .count(),
            report
                .items
                .iter()
                .filter(|item| item.enabled.is_none())
                .count(),
            report.items.iter().filter(|item| item.stale).count(),
        ));
        if report.truncated {
            ui.colored_label(
                app_material::warning(),
                "Some startup sources could not be read completely. The total may be incomplete.",
            );
        }
        for warning in &report.warnings {
            ui.colored_label(app_material::warning(), warning);
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.startup_search)
                    .hint_text("Filter by name, command, or publisher"),
            );
            egui::ComboBox::from_id_salt("startup_source_filter")
                .selected_text(
                    self.startup_source
                        .map(source_label)
                        .unwrap_or("All sources"),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.startup_source, None, "All sources");
                    for source in startup_sources() {
                        ui.selectable_value(
                            &mut self.startup_source,
                            Some(source),
                            source_label(source),
                        );
                    }
                });
        });
        let query = self.startup_search.trim().to_lowercase();
        let visible = report
            .items
            .iter()
            .filter(|item| {
                self.startup_source
                    .is_none_or(|source| item.source == source)
                    && (query.is_empty()
                        || item.name.to_lowercase().contains(&query)
                        || item.display_name.to_lowercase().contains(&query)
                        || item.command.to_lowercase().contains(&query)
                        || item.publisher.to_lowercase().contains(&query))
            })
            .collect::<Vec<_>>();
        ui.label(format!("{} matching entries", visible.len()));
        let mut requested_action = None;
        egui::ScrollArea::vertical()
            .max_height(560.0)
            .show(ui, |ui| {
                for item in visible.iter().take(self.startup_shown) {
                    material_card(ui, self.theme, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(&item.display_name);
                            ui.monospace(&item.name);
                            ui.label(source_label(item.source));
                            match item.enabled {
                                Some(true) => {
                                    ui.colored_label(app_material::success(), "Enabled");
                                }
                                Some(false) => {
                                    ui.colored_label(app_material::warning(), "Disabled");
                                }
                                None => {
                                    ui.label("State unknown");
                                }
                            }
                            if item.stale {
                                ui.colored_label(app_material::error(), "Target may be missing");
                            }
                            ui.small(impact_label(item.impact));
                        });
                        ui.monospace(&item.command);
                        ui.small(format!(
                            "Publisher: {} · Location: {}",
                            item.publisher, item.location
                        ));
                        ui.horizontal(|ui| {
                            let can_toggle = matches!(
                                item.source,
                                StartupSource::RegistryCurrentUser
                                    | StartupSource::RegistryLocalMachine64
                                    | StartupSource::RegistryLocalMachine32
                                    | StartupSource::ScheduledTask
                            );
                            if can_toggle {
                                if let Some(enabled) = item.enabled {
                                    if ui
                                        .add_enabled(
                                            self.pending_startup_action.is_none(),
                                            egui::Button::new(if enabled {
                                                "Disable"
                                            } else {
                                                "Enable"
                                            }),
                                        )
                                        .clicked()
                                    {
                                        requested_action = Some((
                                            (*item).clone(),
                                            StartupAction::SetEnabled(!enabled),
                                        ));
                                    }
                                }
                            }
                            if item.source != StartupSource::StartupFolderAllUsers
                                && ui
                                    .add_enabled(
                                        self.pending_startup_action.is_none(),
                                        egui::Button::new("Remove"),
                                    )
                                    .clicked()
                            {
                                requested_action = Some(((*item).clone(), StartupAction::Delete));
                            }
                            if item.source == StartupSource::StartupFolderAllUsers {
                                ui.small("Shared startup folder is read-only here.");
                            }
                        });
                    });
                    ui.add_space(8.0);
                }
            });
        if visible.len() > self.startup_shown && ui.button("Load more").clicked() {
            self.startup_shown = self.startup_shown.saturating_add(100);
        }
        if self.pending_startup_action.is_some() {
            ui.label("Applying the confirmed change. Rescan before making another change.");
        }
        if let Some(action) = requested_action {
            self.startup_confirmation = Some(action);
            self.startup_message = None;
            self.startup_error = None;
        }
    }

    fn show_startup_boot_trace(&mut self, ui: &mut egui::Ui) {
        material_card(ui, self.theme, |ui| {
            ui.horizontal(|ui| {
                ui.strong("Recent boot performance");
                if ui
                    .add_enabled(
                        self.pending_startup_boot_trace.is_none(),
                        egui::Button::new("Refresh boot data"),
                    )
                    .clicked()
                {
                    self.refresh_startup_boot_trace();
                }
            });
            if self.pending_startup_boot_trace.is_some() {
                loading(ui, "Reading Windows boot event log...");
            }
            if let Some(error) = &self.startup_boot_trace_error {
                ui.colored_label(app_material::warning(), error);
            }
            if let Some(trace) = &self.startup_boot_trace {
                if trace.needs_admin {
                    ui.colored_label(
                        app_material::warning(),
                        "The current account cannot read Windows boot performance events.",
                    );
                } else if !trace.available {
                    ui.label("No boot duration record is available in the event log.");
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!(
                            "Total: {:.1}s",
                            trace.total_boot_ms as f64 / 1000.0
                        ));
                        ui.label(format!(
                            "Main path: {:.1}s",
                            trace.main_path_ms as f64 / 1000.0
                        ));
                        ui.label(format!(
                            "Startup apps: {:.1}s",
                            trace.startup_apps_ms as f64 / 1000.0
                        ));
                        ui.label(format!(
                            "Last boot: {}",
                            trace.last_boot_date.as_deref().unwrap_or("Unknown")
                        ));
                    });
                    for entry in trace.entries.iter().take(30) {
                        ui.label(format!(
                            "{} · {:.1}s · {}",
                            entry.display_name,
                            entry.delay_ms as f64 / 1000.0,
                            impact_label(entry.impact),
                        ));
                    }
                }
            }
        });
    }

    pub(super) fn show_startup_confirmation(&mut self, context: &egui::Context) {
        let Some((item, action)) = self.startup_confirmation.clone() else {
            return;
        };
        let mut open = true;
        egui::Window::new(action.title())
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                ui.strong(&item.display_name);
                ui.monospace(&item.command);
                ui.label(format!("Source: {} · Location: {}", source_label(item.source), item.location));
                ui.label(match action {
                    StartupAction::SetEnabled(true) => "This restores the command to Windows sign-in startup.",
                    StartupAction::SetEnabled(false) => "Windows will skip this item at sign-in. The app keeps a recovery record.",
                    StartupAction::Delete => "This permanently removes the startup value, task, or shortcut. It cannot be restored from this page.",
                });
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        self.startup_confirmation = None;
                    }
                    if ui
                        .add_enabled(
                            self.pending_startup_action.is_none(),
                            egui::Button::new(action.button()),
                        )
                        .clicked()
                    {
                        self.start_startup_action(item.clone(), action);
                        self.startup_confirmation = None;
                    }
                });
            });
        if !open {
            self.startup_confirmation = None;
        }
    }

    pub(super) fn refresh_startup(&mut self) {
        if self.pending_startup_scan.is_some() || self.pending_startup_action.is_some() {
            return;
        }
        self.startup_scan_attempted = true;
        self.startup_error = None;
        self.startup_report = None;
        self.startup_shown = 100;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(startup::scan());
        });
        self.pending_startup_scan = Some(receiver);
    }

    fn refresh_startup_boot_trace(&mut self) {
        if self.pending_startup_boot_trace.is_some() {
            return;
        }
        self.startup_boot_trace_attempted = true;
        self.startup_boot_trace_error = None;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(startup::boot_trace());
        });
        self.pending_startup_boot_trace = Some(receiver);
    }

    fn start_startup_action(&mut self, item: StartupItem, action: StartupAction) {
        if self.pending_startup_action.is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = match action {
                StartupAction::SetEnabled(enabled) => startup::set_enabled(&item, enabled),
                StartupAction::Delete => startup::delete(&item),
            };
            let _ = sender.send(result);
        });
        self.pending_startup_action = Some(receiver);
        self.startup_message = None;
    }

    pub(super) fn poll_startup_tasks(&mut self, context: &egui::Context) {
        if let Some(receiver) = &self.pending_startup_scan {
            match receiver.try_recv() {
                Ok(Ok(report)) => {
                    self.startup_report = Some(report);
                    self.pending_startup_scan = None;
                }
                Ok(Err(error)) => {
                    self.startup_error = Some(error);
                    self.pending_startup_scan = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.startup_error = Some("Startup scan stopped unexpectedly.".to_owned());
                    self.pending_startup_scan = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        if let Some(receiver) = &self.pending_startup_boot_trace {
            match receiver.try_recv() {
                Ok(Ok(trace)) => {
                    self.startup_boot_trace = Some(trace);
                    self.pending_startup_boot_trace = None;
                }
                Ok(Err(error)) => {
                    self.startup_boot_trace_error = Some(error);
                    self.pending_startup_boot_trace = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.startup_boot_trace_error =
                        Some("Boot event query stopped unexpectedly.".to_owned());
                    self.pending_startup_boot_trace = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        if let Some(receiver) = &self.pending_startup_action {
            match receiver.try_recv() {
                Ok(Ok(())) => {
                    self.pending_startup_action = None;
                    self.startup_message = Some("Startup item change completed.".to_owned());
                    self.refresh_startup();
                }
                Ok(Err(error)) => {
                    self.pending_startup_action = None;
                    self.startup_error = Some(error);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending_startup_action = None;
                    self.startup_error =
                        Some("Startup item change stopped unexpectedly.".to_owned());
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
    }
}

fn startup_sources() -> [StartupSource; 6] {
    [
        StartupSource::RegistryCurrentUser,
        StartupSource::RegistryLocalMachine64,
        StartupSource::RegistryLocalMachine32,
        StartupSource::StartupFolderUser,
        StartupSource::StartupFolderAllUsers,
        StartupSource::ScheduledTask,
    ]
}

fn source_label(source: StartupSource) -> &'static str {
    match source {
        StartupSource::RegistryCurrentUser => "Current user registry",
        StartupSource::RegistryLocalMachine64 => "System registry (64 bit)",
        StartupSource::RegistryLocalMachine32 => "System registry (32 bit)",
        StartupSource::StartupFolderUser => "User startup folder",
        StartupSource::StartupFolderAllUsers => "Shared startup folder",
        StartupSource::ScheduledTask => "Login scheduled task",
    }
}

fn impact_label(impact: StartupImpact) -> &'static str {
    match impact {
        StartupImpact::High => "High estimated impact",
        StartupImpact::Medium => "Medium estimated impact",
        StartupImpact::Low => "Low estimated impact",
        StartupImpact::None => "System security item",
    }
}
