use crate::{loading, material_card, startup, startup_macos, UnifiedApp};
use app_core::kudu_startup::{StartupImpact, StartupItem, StartupSource};
use eframe::egui;
use std::sync::mpsc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum StartupAction {
    SetEnabled(bool),
    Delete,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum LinuxStartupAction {
    SetEnabled(bool),
    Delete,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum MacStartupAction {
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
        if cfg!(target_os = "linux") {
            self.show_linux_startup(ui);
            return;
        }
        if cfg!(target_os = "macos") {
            self.show_mac_startup(ui);
            return;
        }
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

    fn show_linux_startup(&mut self, ui: &mut egui::Ui) {
        ui.heading("Linux XDG autostart");
        ui.label("Review .desktop startup entries from your user configuration and XDG system directories.");
        if !self.linux_startup_scan_attempted {
            self.refresh_linux_startup();
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.pending_linux_startup_scan.is_none()
                        && self.pending_linux_startup_action.is_none(),
                    egui::Button::new("Rescan"),
                )
                .clicked()
            {
                self.refresh_linux_startup();
            }
        });
        if self.pending_linux_startup_scan.is_some() {
            loading(ui, "Scanning XDG autostart entries...");
        }
        if let Some(message) = &self.linux_startup_message {
            ui.colored_label(app_material::success(), message);
        }
        if let Some(error) = &self.linux_startup_error {
            ui.colored_label(app_material::error(), error);
        }
        let Some(report) = self.linux_startup_report.clone() else {
            return;
        };
        ui.label(format!(
            "{} entries · {} enabled · {} disabled · {} missing commands",
            report.items.len(),
            report.items.iter().filter(|item| item.enabled).count(),
            report.items.iter().filter(|item| !item.enabled).count(),
            report.items.iter().filter(|item| item.stale).count(),
        ));
        if report.truncated {
            ui.colored_label(
                app_material::warning(),
                "Some startup directories could not be read fully. The total may be incomplete.",
            );
        }
        for warning in &report.warnings {
            ui.colored_label(app_material::warning(), warning);
        }
        ui.add(
            egui::TextEdit::singleline(&mut self.linux_startup_search)
                .hint_text("Filter by name, command, or path"),
        );
        let query = self.linux_startup_search.trim().to_lowercase();
        let visible = report
            .items
            .iter()
            .filter(|item| {
                query.is_empty()
                    || item.name.to_lowercase().contains(&query)
                    || item.command.to_lowercase().contains(&query)
                    || item.location.to_lowercase().contains(&query)
            })
            .collect::<Vec<_>>();
        ui.label(format!("{} matching entries", visible.len()));
        let mut requested_action = None;
        egui::ScrollArea::vertical()
            .max_height(600.0)
            .show(ui, |ui| {
                for item in visible.iter().take(self.linux_startup_shown) {
                    material_card(ui, self.theme, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(&item.name);
                            ui.label(&item.source);
                            if item.enabled {
                                ui.colored_label(app_material::success(), "Enabled");
                            } else {
                                ui.colored_label(app_material::warning(), "Disabled");
                            }
                            if item.stale {
                                ui.colored_label(
                                    app_material::warning(),
                                    "TryExec target is missing",
                                );
                            }
                        });
                        ui.monospace(&item.command);
                        ui.small(&item.location);
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    self.pending_linux_startup_action.is_none(),
                                    egui::Button::new(if item.enabled {
                                        "Disable"
                                    } else {
                                        "Enable"
                                    }),
                                )
                                .clicked()
                            {
                                requested_action = Some((
                                    (*item).clone(),
                                    LinuxStartupAction::SetEnabled(!item.enabled),
                                ));
                            }
                            if item.user_owned {
                                if ui
                                    .add_enabled(
                                        self.pending_linux_startup_action.is_none(),
                                        egui::Button::new("Move to Trash"),
                                    )
                                    .clicked()
                                {
                                    requested_action =
                                        Some(((*item).clone(), LinuxStartupAction::Delete));
                                }
                            } else {
                                ui.small(
                                    "System files are read-only; changes use a user override.",
                                );
                            }
                        });
                    });
                    ui.add_space(8.0);
                }
            });
        if visible.len() > self.linux_startup_shown && ui.button("Load more").clicked() {
            self.linux_startup_shown = self.linux_startup_shown.saturating_add(100);
        }
        if self.pending_linux_startup_action.is_some() {
            ui.label("Applying the confirmed change...");
        }
        if let Some(action) = requested_action {
            self.linux_startup_confirmation = Some(action);
            self.linux_startup_error = None;
            self.linux_startup_message = None;
        }
    }

    fn show_mac_startup(&mut self, ui: &mut egui::Ui) {
        ui.label("Review LaunchAgents, LaunchDaemons, and the OSXUtility login item. System changes request administrator authorization.");
        ui.small("Other applications' Login Items registered in System Settings remain managed by macOS.");
        if !self.mac_startup_scan_attempted {
            self.refresh_mac_startup();
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.pending_mac_startup_scan.is_none()
                        && self.pending_mac_startup_action.is_none(),
                    egui::Button::new("Rescan"),
                )
                .clicked()
            {
                self.refresh_mac_startup();
            }
        });
        if self.pending_mac_startup_scan.is_some() {
            loading(ui, "Scanning macOS launch items...");
        }
        if let Some(message) = &self.mac_startup_message {
            ui.colored_label(app_material::success(), message);
        }
        if let Some(error) = &self.mac_startup_error {
            ui.colored_label(app_material::error(), error);
        }
        let Some(report) = self.mac_startup_report.as_ref() else {
            return;
        };
        ui.label(format!(
            "{} launch items · {} enabled · {} disabled · {} missing programs",
            report.items.len(),
            report.items.iter().filter(|item| item.enabled).count(),
            report.items.iter().filter(|item| !item.enabled).count(),
            report.items.iter().filter(|item| item.stale).count(),
        ));
        if report.truncated {
            ui.colored_label(
                app_material::warning(),
                "The scan reached a safety limit or some launch folders were unreadable.",
            );
        }
        for warning in &report.warnings {
            ui.colored_label(app_material::warning(), warning);
        }
        ui.add(
            egui::TextEdit::singleline(&mut self.mac_startup_search)
                .hint_text("Filter by label, command, or location"),
        );
        let query = self.mac_startup_search.trim().to_lowercase();
        let visible = report
            .items
            .iter()
            .filter(|item| {
                query.is_empty()
                    || item.label.to_lowercase().contains(&query)
                    || item.command.to_lowercase().contains(&query)
                    || item.location.to_lowercase().contains(&query)
                    || item.kind.label().to_lowercase().contains(&query)
            })
            .collect::<Vec<_>>();
        ui.label(format!("{} matching entries", visible.len()));
        let mut requested_action = None;
        egui::ScrollArea::vertical()
            .max_height(600.0)
            .show(ui, |ui| {
                for item in visible.iter().take(self.mac_startup_shown) {
                    material_card(ui, self.theme, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(&item.label);
                            ui.label(item.kind.label());
                            if item.enabled {
                                ui.colored_label(app_material::success(), "Enabled");
                            } else {
                                ui.colored_label(app_material::warning(), "Disabled");
                            }
                            if item.stale {
                                ui.colored_label(
                                    app_material::warning(),
                                    "Program is missing or the login plist needs repair",
                                );
                            }
                            if item.conflict {
                                ui.colored_label(
                                    app_material::error(),
                                    "Conflicting launch files; rescan before changing",
                                );
                            }
                        });
                        if !item.command.is_empty() {
                            ui.monospace(&item.command);
                        }
                        ui.small(&item.location);
                        ui.horizontal(|ui| {
                            let can_change = !item.conflict
                                && self.pending_mac_startup_action.is_none()
                                && (item.enabled || item.can_enable);
                            if ui
                                .add_enabled(
                                    can_change,
                                    egui::Button::new(if item.enabled {
                                        "Disable"
                                    } else {
                                        "Enable"
                                    }),
                                )
                                .clicked()
                            {
                                requested_action = Some((
                                    (*item).clone(),
                                    MacStartupAction::SetEnabled(!item.enabled),
                                ));
                            }
                            if item.kind != startup_macos::MacStartupKind::AppLogin {
                                if ui
                                    .add_enabled(
                                        !item.conflict && self.pending_mac_startup_action.is_none(),
                                        egui::Button::new("Move to Trash"),
                                    )
                                    .clicked()
                                {
                                    requested_action =
                                        Some(((*item).clone(), MacStartupAction::Delete));
                                }
                            }
                        });
                    });
                    ui.add_space(8.0);
                }
            });
        if visible.len() > self.mac_startup_shown && ui.button("Load more").clicked() {
            self.mac_startup_shown = self.mac_startup_shown.saturating_add(100);
        }
        if self.pending_mac_startup_action.is_some() {
            ui.label("Applying the confirmed launch item change...");
        }
        if let Some(action) = requested_action {
            self.mac_startup_confirmation = Some(action);
            self.mac_startup_error = None;
            self.mac_startup_message = None;
        }
    }

    pub(super) fn show_mac_startup_confirmation(&mut self, context: &egui::Context) {
        let Some((item, action)) = self.mac_startup_confirmation.clone() else {
            return;
        };
        let title = match action {
            MacStartupAction::SetEnabled(true) => "Enable launch item",
            MacStartupAction::SetEnabled(false) => "Disable launch item",
            MacStartupAction::Delete => "Move launch item to Trash",
        };
        let mut open = true;
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                ui.strong(&item.label);
                ui.label(item.kind.label());
                if !item.command.is_empty() {
                    ui.monospace(&item.command);
                }
                ui.label(&item.location);
                ui.label(match action {
                    MacStartupAction::SetEnabled(true)
                        if item.kind == startup_macos::MacStartupKind::AppLogin && item.stale =>
                    {
                        "This refreshes the managed plist to point at this app bundle and starts it at login."
                    }
                    MacStartupAction::SetEnabled(true)
                        if item.kind == startup_macos::MacStartupKind::AppLogin =>
                    {
                        "This installs the OSXUtility LaunchAgent in your account and starts the app at login."
                    }
                    MacStartupAction::SetEnabled(false)
                        if item.kind == startup_macos::MacStartupKind::AppLogin =>
                    {
                        "This unloads the OSXUtility LaunchAgent and keeps its plist disabled in your account."
                    }
                    MacStartupAction::SetEnabled(true) => {
                        "This restores the launch plist and asks launchd to load it. System items require administrator authorization."
                    }
                    MacStartupAction::SetEnabled(false) => {
                        "This asks launchd to unload the item and renames its plist to .disabled. System items require administrator authorization."
                    }
                    MacStartupAction::Delete
                        if item.kind == startup_macos::MacStartupKind::UserAgent =>
                    {
                        "This unloads the user LaunchAgent and moves its plist to the system Trash."
                    }
                    MacStartupAction::Delete => {
                        "This unloads the system launch item and moves its plist to your Trash with administrator authorization."
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        self.mac_startup_confirmation = None;
                    }
                    if ui
                        .add_enabled(
                            self.pending_mac_startup_action.is_none(),
                            egui::Button::new(match action {
                                MacStartupAction::SetEnabled(true) => "Enable",
                                MacStartupAction::SetEnabled(false) => "Disable",
                                MacStartupAction::Delete => "Move to Trash",
                            }),
                        )
                        .clicked()
                    {
                        self.start_mac_startup_action(item.clone(), action);
                        self.mac_startup_confirmation = None;
                    }
                });
            });
        if !open {
            self.mac_startup_confirmation = None;
        }
    }

    fn refresh_mac_startup(&mut self) {
        if self.pending_mac_startup_scan.is_some() || self.pending_mac_startup_action.is_some() {
            return;
        }
        self.mac_startup_scan_attempted = true;
        self.mac_startup_error = None;
        self.mac_startup_report = None;
        self.mac_startup_shown = 100;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(startup_macos::scan());
        });
        self.pending_mac_startup_scan = Some(receiver);
    }

    fn start_mac_startup_action(
        &mut self,
        item: startup_macos::MacStartupItem,
        action: MacStartupAction,
    ) {
        if self.pending_mac_startup_action.is_some() {
            return;
        }
        self.mac_startup_action_context = Some((
            match action {
                MacStartupAction::SetEnabled(true) => "Enable startup item",
                MacStartupAction::SetEnabled(false) => "Disable startup item",
                MacStartupAction::Delete => "Remove startup item",
            }
            .to_owned(),
            item.label.clone(),
        ));
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = match action {
                MacStartupAction::SetEnabled(enabled) => startup_macos::set_enabled(&item, enabled),
                MacStartupAction::Delete => match item.kind {
                    startup_macos::MacStartupKind::UserAgent => {
                        startup_macos::delete_user_item(&item)
                    }
                    startup_macos::MacStartupKind::SystemAgent
                    | startup_macos::MacStartupKind::SystemDaemon => {
                        startup_macos::delete_system_item(&item)
                    }
                    startup_macos::MacStartupKind::AppLogin => {
                        Err("The OSXUtility login item is disabled instead of removed.".to_owned())
                    }
                },
            };
            let _ = sender.send(result);
        });
        self.pending_mac_startup_action = Some(receiver);
    }

    pub(super) fn poll_mac_startup_tasks(&mut self, context: &egui::Context) {
        if let Some(receiver) = &self.pending_mac_startup_scan {
            match receiver.try_recv() {
                Ok(Ok(report)) => {
                    self.mac_startup_report = Some(report);
                    self.pending_mac_startup_scan = None;
                }
                Ok(Err(error)) => {
                    self.mac_startup_error = Some(error);
                    self.pending_mac_startup_scan = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.mac_startup_error =
                        Some("Launch item scan stopped unexpectedly.".to_owned());
                    self.pending_mac_startup_scan = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        if let Some(receiver) = &self.pending_mac_startup_action {
            match receiver.try_recv() {
                Ok(Ok(())) => {
                    self.pending_mac_startup_action = None;
                    self.mac_startup_message =
                        Some("macOS launch item change completed.".to_owned());
                    let (action, target) =
                        self.mac_startup_action_context.take().unwrap_or_else(|| {
                            ("Change startup item".to_owned(), "Unknown".to_owned())
                        });
                    self.record_automation_action(&action, &target, "Completed successfully.");
                    self.refresh_mac_startup();
                }
                Ok(Err(error)) => {
                    self.pending_mac_startup_action = None;
                    let (action, target) =
                        self.mac_startup_action_context.take().unwrap_or_else(|| {
                            ("Change startup item".to_owned(), "Unknown".to_owned())
                        });
                    self.record_automation_action(&action, &target, &error);
                    self.mac_startup_error = Some(error);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending_mac_startup_action = None;
                    let error = "Launch item change stopped unexpectedly.".to_owned();
                    let (action, target) =
                        self.mac_startup_action_context.take().unwrap_or_else(|| {
                            ("Change startup item".to_owned(), "Unknown".to_owned())
                        });
                    self.record_automation_action(&action, &target, &error);
                    self.mac_startup_error = Some(error);
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
    }

    pub(super) fn show_linux_startup_confirmation(&mut self, context: &egui::Context) {
        let Some((item, action)) = self.linux_startup_confirmation.clone() else {
            return;
        };
        let mut open = true;
        egui::Window::new(match action {
            LinuxStartupAction::SetEnabled(true) => "Enable Linux startup item",
            LinuxStartupAction::SetEnabled(false) => "Disable Linux startup item",
            LinuxStartupAction::Delete => "Move user startup item to Trash",
        })
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .show(context, |ui| {
            ui.strong(&item.name);
            ui.monospace(&item.command);
            ui.label(&item.location);
            ui.label(match action {
                LinuxStartupAction::SetEnabled(false) if item.user_owned => {
                    "This changes the user .desktop entry to Hidden=true."
                }
                LinuxStartupAction::SetEnabled(false) => {
                    "This writes a Hidden=true override in your XDG autostart folder; the system file stays unchanged."
                }
                LinuxStartupAction::SetEnabled(true) if item.user_owned => {
                    "This marks the user .desktop entry enabled."
                }
                LinuxStartupAction::SetEnabled(true) => {
                    "This removes a temporary override when the system item is enabled by default; otherwise it writes an explicit enabled user override."
                }
                LinuxStartupAction::Delete => {
                    "This moves the user-owned .desktop entry to the system Trash."
                }
            });
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    self.linux_startup_confirmation = None;
                }
                if ui
                    .add_enabled(
                        self.pending_linux_startup_action.is_none(),
                        egui::Button::new(match action {
                            LinuxStartupAction::SetEnabled(true) => "Enable",
                            LinuxStartupAction::SetEnabled(false) => "Disable",
                            LinuxStartupAction::Delete => "Move to Trash",
                        }),
                    )
                    .clicked()
                {
                    self.start_linux_startup_action(item.clone(), action);
                    self.linux_startup_confirmation = None;
                }
            });
        });
        if !open {
            self.linux_startup_confirmation = None;
        }
    }

    fn refresh_linux_startup(&mut self) {
        if self.pending_linux_startup_scan.is_some() || self.pending_linux_startup_action.is_some()
        {
            return;
        }
        self.linux_startup_scan_attempted = true;
        self.linux_startup_error = None;
        self.linux_startup_report = None;
        self.linux_startup_shown = 100;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(startup::scan_linux());
        });
        self.pending_linux_startup_scan = Some(receiver);
    }

    fn start_linux_startup_action(
        &mut self,
        item: startup::LinuxStartupItem,
        action: LinuxStartupAction,
    ) {
        if self.pending_linux_startup_action.is_some() {
            return;
        }
        self.linux_startup_action_context = Some((
            match action {
                LinuxStartupAction::SetEnabled(true) => "Enable startup item",
                LinuxStartupAction::SetEnabled(false) => "Disable startup item",
                LinuxStartupAction::Delete => "Move startup item to Trash",
            }
            .to_owned(),
            item.name.clone(),
        ));
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = match action {
                LinuxStartupAction::SetEnabled(enabled) => {
                    startup::set_linux_enabled(&item, enabled)
                }
                LinuxStartupAction::Delete => startup::delete_linux_user_entry(&item),
            };
            let _ = sender.send(result);
        });
        self.pending_linux_startup_action = Some(receiver);
    }

    pub(super) fn poll_linux_startup_tasks(&mut self, context: &egui::Context) {
        if let Some(receiver) = &self.pending_linux_startup_scan {
            match receiver.try_recv() {
                Ok(Ok(report)) => {
                    self.linux_startup_report = Some(report);
                    self.pending_linux_startup_scan = None;
                }
                Ok(Err(error)) => {
                    self.linux_startup_error = Some(error);
                    self.pending_linux_startup_scan = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.linux_startup_error =
                        Some("XDG autostart scan stopped unexpectedly.".to_owned());
                    self.pending_linux_startup_scan = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        if let Some(receiver) = &self.pending_linux_startup_action {
            match receiver.try_recv() {
                Ok(Ok(())) => {
                    self.pending_linux_startup_action = None;
                    self.linux_startup_message =
                        Some("Linux startup item change completed.".to_owned());
                    let (action, target) =
                        self.linux_startup_action_context.take().unwrap_or_else(|| {
                            ("Change startup item".to_owned(), "Unknown".to_owned())
                        });
                    self.record_automation_action(&action, &target, "Completed successfully.");
                    self.refresh_linux_startup();
                }
                Ok(Err(error)) => {
                    self.pending_linux_startup_action = None;
                    let (action, target) =
                        self.linux_startup_action_context.take().unwrap_or_else(|| {
                            ("Change startup item".to_owned(), "Unknown".to_owned())
                        });
                    self.record_automation_action(&action, &target, &error);
                    self.linux_startup_error = Some(error);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending_linux_startup_action = None;
                    let error = "Linux startup item change stopped unexpectedly.".to_owned();
                    let (action, target) =
                        self.linux_startup_action_context.take().unwrap_or_else(|| {
                            ("Change startup item".to_owned(), "Unknown".to_owned())
                        });
                    self.record_automation_action(&action, &target, &error);
                    self.linux_startup_error = Some(error);
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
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
        self.startup_action_context = Some((action.title().to_owned(), item.display_name.clone()));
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
                    let (action, target) =
                        self.startup_action_context.take().unwrap_or_else(|| {
                            ("Change startup item".to_owned(), "Unknown".to_owned())
                        });
                    self.record_automation_action(&action, &target, "Completed successfully.");
                    self.refresh_startup();
                }
                Ok(Err(error)) => {
                    self.pending_startup_action = None;
                    let (action, target) =
                        self.startup_action_context.take().unwrap_or_else(|| {
                            ("Change startup item".to_owned(), "Unknown".to_owned())
                        });
                    self.record_automation_action(&action, &target, &error);
                    self.startup_error = Some(error);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending_startup_action = None;
                    let error = "Startup item change stopped unexpectedly.".to_owned();
                    let (action, target) =
                        self.startup_action_context.take().unwrap_or_else(|| {
                            ("Change startup item".to_owned(), "Unknown".to_owned())
                        });
                    self.record_automation_action(&action, &target, &error);
                    self.startup_error = Some(error);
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
