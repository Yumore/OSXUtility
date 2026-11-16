use crate::language::Language;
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
    fn title(self, language: Language) -> &'static str {
        match self {
            Self::SetEnabled(true) => startup_text(language, "startup_action_enable"),
            Self::SetEnabled(false) => startup_text(language, "startup_action_disable"),
            Self::Delete => startup_text(language, "startup_action_remove"),
        }
    }

    fn button(self, language: Language) -> &'static str {
        match self {
            Self::SetEnabled(true) => startup_text(language, "startup_enable"),
            Self::SetEnabled(false) => startup_text(language, "startup_disable"),
            Self::Delete => startup_text(language, "startup_action_remove_permanently"),
        }
    }
}

impl UnifiedApp {
    pub(super) fn show_startup(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        ui.heading(startup_text(language, "startup_title"));
        if cfg!(target_os = "linux") {
            self.show_linux_startup(ui);
            return;
        }
        if cfg!(target_os = "macos") {
            self.show_mac_startup(ui);
            return;
        }
        ui.label(startup_text(language, "startup_windows_description"));
        ui.add_space(8.0);
        if !startup::supported() {
            ui.colored_label(
                app_material::warning(),
                startup_text(language, "startup_unsupported"),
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
            ui.heading(startup_text(language, "startup_login_entries"));
            if ui
                .add_enabled(
                    self.pending_startup_scan.is_none() && self.pending_startup_action.is_none(),
                    egui::Button::new(startup_text(language, "startup_rescan")),
                )
                .clicked()
            {
                self.refresh_startup();
            }
        });
        if self.pending_startup_scan.is_some() {
            loading(ui, startup_text(language, "startup_scanning_windows"));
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
        material_card(ui, self.theme, |ui| {
            ui.heading(startup_text(language, "startup_ccleaner_autostart_title"));
            ui.label(startup_text(
                language,
                "startup_ccleaner_autostart_description",
            ));
            let registered = report.items.iter().any(|item| {
                item.source == StartupSource::ScheduledTask
                    && item
                        .location
                        .eq_ignore_ascii_case("\\C盘强力清理工具 开机自启")
            });
            if registered {
                ui.label(startup_text(
                    language,
                    "startup_ccleaner_autostart_existing",
                ));
            } else if report.truncated || !report.warnings.is_empty() {
                ui.colored_label(
                    app_material::warning(),
                    startup_text(language, "startup_ccleaner_autostart_scan_incomplete"),
                );
            } else if ui
                .add_enabled(
                    self.pending_startup_scan.is_none() && self.pending_startup_action.is_none(),
                    egui::Button::new(startup_text(
                        language,
                        "startup_ccleaner_autostart_register",
                    )),
                )
                .clicked()
            {
                self.ccleaner_autostart_confirmation_open = true;
            }
        });
        ui.label(startup_format(
            language,
            "startup_windows_count",
            &[
                ("total", report.items.len().to_string()),
                (
                    "enabled",
                    report
                        .items
                        .iter()
                        .filter(|item| item.enabled == Some(true))
                        .count()
                        .to_string(),
                ),
                (
                    "disabled",
                    report
                        .items
                        .iter()
                        .filter(|item| item.enabled == Some(false))
                        .count()
                        .to_string(),
                ),
                (
                    "unknown",
                    report
                        .items
                        .iter()
                        .filter(|item| item.enabled.is_none())
                        .count()
                        .to_string(),
                ),
                (
                    "stale",
                    report
                        .items
                        .iter()
                        .filter(|item| item.stale)
                        .count()
                        .to_string(),
                ),
            ],
        ));
        if report.truncated {
            ui.colored_label(
                app_material::warning(),
                startup_text(language, "startup_windows_truncated"),
            );
        }
        for warning in &report.warnings {
            ui.colored_label(app_material::warning(), warning);
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.startup_search)
                    .hint_text(startup_text(language, "startup_windows_filter")),
            );
            egui::ComboBox::from_id_salt("startup_source_filter")
                .selected_text(
                    self.startup_source
                        .map(|source| source_label(language, source))
                        .unwrap_or_else(|| startup_text(language, "startup_all_sources")),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.startup_source,
                        None,
                        startup_text(language, "startup_all_sources"),
                    );
                    for source in startup_sources() {
                        ui.selectable_value(
                            &mut self.startup_source,
                            Some(source),
                            source_label(language, source),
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
        ui.label(startup_format(
            language,
            "startup_matching_count",
            &[("count", visible.len().to_string())],
        ));
        let mut requested_action = None;
        egui::ScrollArea::vertical()
            .max_height(560.0)
            .show(ui, |ui| {
                for item in visible.iter().take(self.startup_shown) {
                    material_card(ui, self.theme, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(&item.display_name);
                            ui.monospace(&item.name);
                            ui.label(source_label(language, item.source));
                            match item.enabled {
                                Some(true) => {
                                    ui.colored_label(
                                        app_material::success(),
                                        startup_text(language, "startup_enabled"),
                                    );
                                }
                                Some(false) => {
                                    ui.colored_label(
                                        app_material::warning(),
                                        startup_text(language, "startup_disabled"),
                                    );
                                }
                                None => {
                                    ui.label(startup_text(language, "startup_state_unknown"));
                                }
                            }
                            if item.stale {
                                ui.colored_label(
                                    app_material::error(),
                                    startup_text(language, "startup_target_missing"),
                                );
                            }
                            ui.small(impact_label(language, item.impact));
                        });
                        ui.monospace(&item.command);
                        ui.small(startup_format(
                            language,
                            "startup_publisher_location",
                            &[
                                ("publisher", item.publisher.clone()),
                                ("location", item.location.clone()),
                            ],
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
                                                startup_text(language, "startup_disable")
                                            } else {
                                                startup_text(language, "startup_enable")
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
                                        egui::Button::new(startup_text(language, "startup_remove")),
                                    )
                                    .clicked()
                            {
                                requested_action = Some(((*item).clone(), StartupAction::Delete));
                            }
                            if item.source == StartupSource::StartupFolderAllUsers {
                                ui.small(startup_text(language, "startup_shared_read_only"));
                            }
                        });
                    });
                    ui.add_space(8.0);
                }
            });
        if visible.len() > self.startup_shown
            && ui
                .button(startup_text(language, "startup_load_more"))
                .clicked()
        {
            self.startup_shown = self.startup_shown.saturating_add(100);
        }
        if self.pending_startup_action.is_some() {
            ui.label(startup_text(language, "startup_applying_windows"));
        }
        if let Some(action) = requested_action {
            self.startup_confirmation = Some(action);
            self.startup_message = None;
            self.startup_error = None;
        }
    }

    fn show_linux_startup(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        ui.heading(startup_text(language, "startup_linux_title"));
        ui.label(startup_text(language, "startup_linux_description"));
        if !self.linux_startup_scan_attempted {
            self.refresh_linux_startup();
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.pending_linux_startup_scan.is_none()
                        && self.pending_linux_startup_action.is_none(),
                    egui::Button::new(startup_text(language, "startup_rescan")),
                )
                .clicked()
            {
                self.refresh_linux_startup();
            }
        });
        if self.pending_linux_startup_scan.is_some() {
            loading(ui, startup_text(language, "startup_scanning_linux"));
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
        ui.label(startup_format(
            language,
            "startup_linux_count",
            &[
                ("total", report.items.len().to_string()),
                (
                    "enabled",
                    report
                        .items
                        .iter()
                        .filter(|item| item.enabled)
                        .count()
                        .to_string(),
                ),
                (
                    "disabled",
                    report
                        .items
                        .iter()
                        .filter(|item| !item.enabled)
                        .count()
                        .to_string(),
                ),
                (
                    "missing",
                    report
                        .items
                        .iter()
                        .filter(|item| item.stale)
                        .count()
                        .to_string(),
                ),
            ],
        ));
        if report.truncated {
            ui.colored_label(
                app_material::warning(),
                startup_text(language, "startup_linux_truncated"),
            );
        }
        for warning in &report.warnings {
            ui.colored_label(app_material::warning(), warning);
        }
        ui.add(
            egui::TextEdit::singleline(&mut self.linux_startup_search)
                .hint_text(startup_text(language, "startup_linux_filter")),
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
        ui.label(startup_format(
            language,
            "startup_matching_count",
            &[("count", visible.len().to_string())],
        ));
        let mut requested_action = None;
        egui::ScrollArea::vertical()
            .max_height(600.0)
            .show(ui, |ui| {
                for item in visible.iter().take(self.linux_startup_shown) {
                    material_card(ui, self.theme, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(&item.name);
                            ui.label(linux_source_label(language, &item.source));
                            if item.enabled {
                                ui.colored_label(
                                    app_material::success(),
                                    startup_text(language, "startup_enabled"),
                                );
                            } else {
                                ui.colored_label(
                                    app_material::warning(),
                                    startup_text(language, "startup_disabled"),
                                );
                            }
                            if item.stale {
                                ui.colored_label(
                                    app_material::warning(),
                                    startup_text(language, "startup_tryexec_missing"),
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
                                        startup_text(language, "startup_disable")
                                    } else {
                                        startup_text(language, "startup_enable")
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
                                        egui::Button::new(startup_text(
                                            language,
                                            "startup_move_trash",
                                        )),
                                    )
                                    .clicked()
                                {
                                    requested_action =
                                        Some(((*item).clone(), LinuxStartupAction::Delete));
                                }
                            } else {
                                ui.small(startup_text(language, "startup_linux_system_read_only"));
                            }
                        });
                    });
                    ui.add_space(8.0);
                }
            });
        if visible.len() > self.linux_startup_shown
            && ui
                .button(startup_text(language, "startup_load_more"))
                .clicked()
        {
            self.linux_startup_shown = self.linux_startup_shown.saturating_add(100);
        }
        if self.pending_linux_startup_action.is_some() {
            ui.label(startup_text(language, "startup_applying_linux"));
        }
        if let Some(action) = requested_action {
            self.linux_startup_confirmation = Some(action);
            self.linux_startup_error = None;
            self.linux_startup_message = None;
        }
    }

    fn show_mac_startup(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        ui.label(startup_text(language, "startup_mac_description"));
        ui.small(startup_text(language, "startup_mac_other_items"));
        if !self.mac_startup_scan_attempted {
            self.refresh_mac_startup();
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.pending_mac_startup_scan.is_none()
                        && self.pending_mac_startup_action.is_none(),
                    egui::Button::new(startup_text(language, "startup_rescan")),
                )
                .clicked()
            {
                self.refresh_mac_startup();
            }
        });
        if self.pending_mac_startup_scan.is_some() {
            loading(ui, startup_text(language, "startup_scanning_mac"));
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
        ui.label(startup_format(
            language,
            "startup_mac_count",
            &[
                ("total", report.items.len().to_string()),
                (
                    "enabled",
                    report
                        .items
                        .iter()
                        .filter(|item| item.enabled)
                        .count()
                        .to_string(),
                ),
                (
                    "disabled",
                    report
                        .items
                        .iter()
                        .filter(|item| !item.enabled)
                        .count()
                        .to_string(),
                ),
                (
                    "missing",
                    report
                        .items
                        .iter()
                        .filter(|item| item.stale)
                        .count()
                        .to_string(),
                ),
            ],
        ));
        if report.truncated {
            ui.colored_label(
                app_material::warning(),
                startup_text(language, "startup_mac_truncated"),
            );
        }
        for warning in &report.warnings {
            ui.colored_label(app_material::warning(), warning);
        }
        ui.add(
            egui::TextEdit::singleline(&mut self.mac_startup_search)
                .hint_text(startup_text(language, "startup_mac_filter")),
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
                    || mac_startup_kind_label(language, item.kind)
                        .to_lowercase()
                        .contains(&query)
            })
            .collect::<Vec<_>>();
        ui.label(startup_format(
            language,
            "startup_matching_count",
            &[("count", visible.len().to_string())],
        ));
        let mut requested_action = None;
        egui::ScrollArea::vertical()
            .max_height(600.0)
            .show(ui, |ui| {
                for item in visible.iter().take(self.mac_startup_shown) {
                    material_card(ui, self.theme, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(&item.label);
                            ui.label(mac_startup_kind_label(language, item.kind));
                            if item.enabled {
                                ui.colored_label(
                                    app_material::success(),
                                    startup_text(language, "startup_enabled"),
                                );
                            } else {
                                ui.colored_label(
                                    app_material::warning(),
                                    startup_text(language, "startup_disabled"),
                                );
                            }
                            if item.stale {
                                ui.colored_label(
                                    app_material::warning(),
                                    startup_text(language, "startup_mac_missing_repair"),
                                );
                            }
                            if item.conflict {
                                ui.colored_label(
                                    app_material::error(),
                                    startup_text(language, "startup_mac_conflict"),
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
                                        startup_text(language, "startup_disable")
                                    } else {
                                        startup_text(language, "startup_enable")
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
                                        egui::Button::new(startup_text(
                                            language,
                                            "startup_move_trash",
                                        )),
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
        if visible.len() > self.mac_startup_shown
            && ui
                .button(startup_text(language, "startup_load_more"))
                .clicked()
        {
            self.mac_startup_shown = self.mac_startup_shown.saturating_add(100);
        }
        if self.pending_mac_startup_action.is_some() {
            ui.label(startup_text(language, "startup_applying_mac"));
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
        let language = self.preferences.language;
        let title = match action {
            MacStartupAction::SetEnabled(true) => {
                startup_text(language, "startup_action_enable_launch")
            }
            MacStartupAction::SetEnabled(false) => {
                startup_text(language, "startup_action_disable_launch")
            }
            MacStartupAction::Delete => startup_text(language, "startup_action_move_launch_trash"),
        };
        let mut open = true;
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                ui.strong(&item.label);
                ui.label(mac_startup_kind_label(language, item.kind));
                if !item.command.is_empty() {
                    ui.monospace(&item.command);
                }
                ui.label(&item.location);
                ui.label(match action {
                    MacStartupAction::SetEnabled(true)
                        if item.kind == startup_macos::MacStartupKind::AppLogin && item.stale =>
                    {
                        startup_text(language, "startup_mac_refresh_login")
                    }
                    MacStartupAction::SetEnabled(true)
                        if item.kind == startup_macos::MacStartupKind::AppLogin =>
                    {
                        startup_text(language, "startup_mac_install_login")
                    }
                    MacStartupAction::SetEnabled(false)
                        if item.kind == startup_macos::MacStartupKind::AppLogin =>
                    {
                        startup_text(language, "startup_mac_disable_login")
                    }
                    MacStartupAction::SetEnabled(true) => {
                        startup_text(language, "startup_mac_restore")
                    }
                    MacStartupAction::SetEnabled(false) => {
                        startup_text(language, "startup_mac_unload")
                    }
                    MacStartupAction::Delete
                        if item.kind == startup_macos::MacStartupKind::UserAgent =>
                    {
                        startup_text(language, "startup_mac_delete_user")
                    }
                    MacStartupAction::Delete => startup_text(language, "startup_mac_delete_system"),
                });
                ui.horizontal(|ui| {
                    if ui
                        .button(startup_text(language, "startup_cancel"))
                        .clicked()
                    {
                        self.mac_startup_confirmation = None;
                    }
                    if ui
                        .add_enabled(
                            self.pending_mac_startup_action.is_none(),
                            egui::Button::new(match action {
                                MacStartupAction::SetEnabled(true) => {
                                    startup_text(language, "startup_enable")
                                }
                                MacStartupAction::SetEnabled(false) => {
                                    startup_text(language, "startup_disable")
                                }
                                MacStartupAction::Delete => {
                                    startup_text(language, "startup_move_trash")
                                }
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
                MacStartupAction::SetEnabled(true) => {
                    startup_text(self.preferences.language, "startup_action_enable")
                }
                MacStartupAction::SetEnabled(false) => {
                    startup_text(self.preferences.language, "startup_action_disable")
                }
                MacStartupAction::Delete => {
                    startup_text(self.preferences.language, "startup_action_remove")
                }
            }
            .to_owned(),
            item.label.clone(),
        ));
        let login_not_removable =
            startup_text(self.preferences.language, "startup_mac_login_not_removable").to_owned();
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
                    startup_macos::MacStartupKind::AppLogin => Err(login_not_removable),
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
                    self.mac_startup_error = Some(
                        startup_text(self.preferences.language, "startup_mac_scan_stopped")
                            .to_owned(),
                    );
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
                    self.mac_startup_message = Some(
                        startup_text(self.preferences.language, "startup_mac_completed").to_owned(),
                    );
                    let (action, target) =
                        self.mac_startup_action_context.take().unwrap_or_else(|| {
                            (
                                startup_text(self.preferences.language, "startup_action_change")
                                    .to_owned(),
                                "Unknown".to_owned(),
                            )
                        });
                    self.record_automation_action(
                        &action,
                        &target,
                        startup_text(self.preferences.language, "startup_completed_successfully"),
                    );
                    self.refresh_mac_startup();
                }
                Ok(Err(error)) => {
                    self.pending_mac_startup_action = None;
                    let (action, target) =
                        self.mac_startup_action_context.take().unwrap_or_else(|| {
                            (
                                startup_text(self.preferences.language, "startup_action_change")
                                    .to_owned(),
                                "Unknown".to_owned(),
                            )
                        });
                    self.record_automation_action(&action, &target, &error);
                    self.mac_startup_error = Some(error);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending_mac_startup_action = None;
                    let error =
                        startup_text(self.preferences.language, "startup_mac_action_stopped")
                            .to_owned();
                    let (action, target) =
                        self.mac_startup_action_context.take().unwrap_or_else(|| {
                            (
                                startup_text(self.preferences.language, "startup_action_change")
                                    .to_owned(),
                                "Unknown".to_owned(),
                            )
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
        let language = self.preferences.language;
        let mut open = true;
        egui::Window::new(match action {
            LinuxStartupAction::SetEnabled(true) => startup_text(language, "startup_action_enable"),
            LinuxStartupAction::SetEnabled(false) => {
                startup_text(language, "startup_action_disable")
            }
            LinuxStartupAction::Delete => {
                startup_text(language, "startup_action_move_launch_trash")
            }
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
                    startup_text(language, "startup_linux_disable_user")
                }
                LinuxStartupAction::SetEnabled(false) => {
                    startup_text(language, "startup_linux_disable_system")
                }
                LinuxStartupAction::SetEnabled(true) if item.user_owned => {
                    startup_text(language, "startup_linux_enable_user")
                }
                LinuxStartupAction::SetEnabled(true) => {
                    startup_text(language, "startup_linux_enable_system")
                }
                LinuxStartupAction::Delete => startup_text(language, "startup_linux_delete"),
            });
            ui.horizontal(|ui| {
                if ui
                    .button(startup_text(language, "startup_cancel"))
                    .clicked()
                {
                    self.linux_startup_confirmation = None;
                }
                if ui
                    .add_enabled(
                        self.pending_linux_startup_action.is_none(),
                        egui::Button::new(match action {
                            LinuxStartupAction::SetEnabled(true) => {
                                startup_text(language, "startup_enable")
                            }
                            LinuxStartupAction::SetEnabled(false) => {
                                startup_text(language, "startup_disable")
                            }
                            LinuxStartupAction::Delete => {
                                startup_text(language, "startup_move_trash")
                            }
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
                LinuxStartupAction::SetEnabled(true) => {
                    startup_text(self.preferences.language, "startup_action_enable")
                }
                LinuxStartupAction::SetEnabled(false) => {
                    startup_text(self.preferences.language, "startup_action_disable")
                }
                LinuxStartupAction::Delete => startup_text(
                    self.preferences.language,
                    "startup_action_move_launch_trash",
                ),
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
                    self.linux_startup_error = Some(
                        startup_text(self.preferences.language, "startup_linux_scan_stopped")
                            .to_owned(),
                    );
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
                    self.linux_startup_message = Some(
                        startup_text(self.preferences.language, "startup_linux_completed")
                            .to_owned(),
                    );
                    let (action, target) =
                        self.linux_startup_action_context.take().unwrap_or_else(|| {
                            (
                                startup_text(self.preferences.language, "startup_action_change")
                                    .to_owned(),
                                "Unknown".to_owned(),
                            )
                        });
                    self.record_automation_action(
                        &action,
                        &target,
                        startup_text(self.preferences.language, "startup_completed_successfully"),
                    );
                    self.refresh_linux_startup();
                }
                Ok(Err(error)) => {
                    self.pending_linux_startup_action = None;
                    let (action, target) =
                        self.linux_startup_action_context.take().unwrap_or_else(|| {
                            (
                                startup_text(self.preferences.language, "startup_action_change")
                                    .to_owned(),
                                "Unknown".to_owned(),
                            )
                        });
                    self.record_automation_action(&action, &target, &error);
                    self.linux_startup_error = Some(error);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending_linux_startup_action = None;
                    let error =
                        startup_text(self.preferences.language, "startup_linux_action_stopped")
                            .to_owned();
                    let (action, target) =
                        self.linux_startup_action_context.take().unwrap_or_else(|| {
                            (
                                startup_text(self.preferences.language, "startup_action_change")
                                    .to_owned(),
                                "Unknown".to_owned(),
                            )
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
        let language = self.preferences.language;
        material_card(ui, self.theme, |ui| {
            ui.horizontal(|ui| {
                ui.strong(startup_text(language, "startup_recent_boot"));
                if ui
                    .add_enabled(
                        self.pending_startup_boot_trace.is_none(),
                        egui::Button::new(startup_text(language, "startup_refresh_boot")),
                    )
                    .clicked()
                {
                    self.refresh_startup_boot_trace();
                }
            });
            if self.pending_startup_boot_trace.is_some() {
                loading(ui, startup_text(language, "startup_reading_boot"));
            }
            if let Some(error) = &self.startup_boot_trace_error {
                ui.colored_label(app_material::warning(), error);
            }
            if let Some(trace) = &self.startup_boot_trace {
                if trace.needs_admin {
                    ui.colored_label(
                        app_material::warning(),
                        startup_text(language, "startup_boot_access_denied"),
                    );
                } else if !trace.available {
                    ui.label(startup_text(language, "startup_boot_unavailable"));
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(startup_format(
                            language,
                            "startup_boot_total",
                            &[(
                                "seconds",
                                format!("{:.1}", trace.total_boot_ms as f64 / 1000.0),
                            )],
                        ));
                        ui.label(startup_format(
                            language,
                            "startup_boot_main_path",
                            &[(
                                "seconds",
                                format!("{:.1}", trace.main_path_ms as f64 / 1000.0),
                            )],
                        ));
                        ui.label(startup_format(
                            language,
                            "startup_boot_apps",
                            &[(
                                "seconds",
                                format!("{:.1}", trace.startup_apps_ms as f64 / 1000.0),
                            )],
                        ));
                        ui.label(startup_format(
                            language,
                            "startup_boot_last",
                            &[(
                                "date",
                                trace
                                    .last_boot_date
                                    .as_deref()
                                    .unwrap_or(startup_text(language, "unavailable"))
                                    .to_owned(),
                            )],
                        ));
                    });
                    for entry in trace.entries.iter().take(30) {
                        ui.label(format!(
                            "{} · {:.1}s · {}",
                            entry.display_name,
                            entry.delay_ms as f64 / 1000.0,
                            impact_label(language, entry.impact),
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
        let language = self.preferences.language;
        let mut open = true;
        egui::Window::new(action.title(language))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                ui.strong(&item.display_name);
                ui.monospace(&item.command);
                ui.label(startup_format(
                    language,
                    "startup_windows_source_location",
                    &[
                        ("source", source_label(language, item.source).to_owned()),
                        ("location", item.location.clone()),
                    ],
                ));
                ui.label(match action {
                    StartupAction::SetEnabled(true) => {
                        startup_text(language, "startup_windows_enable_description")
                    }
                    StartupAction::SetEnabled(false) => {
                        startup_text(language, "startup_windows_disable_description")
                    }
                    StartupAction::Delete => {
                        startup_text(language, "startup_windows_remove_description")
                    }
                });
                ui.horizontal(|ui| {
                    if ui
                        .button(startup_text(language, "startup_cancel"))
                        .clicked()
                    {
                        self.startup_confirmation = None;
                    }
                    if ui
                        .add_enabled(
                            self.pending_startup_action.is_none(),
                            egui::Button::new(action.button(language)),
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
        self.startup_action_context = Some((
            action.title(self.preferences.language).to_owned(),
            item.display_name.clone(),
        ));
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

    fn start_ccleaner_autostart_registration(&mut self) {
        if self.pending_startup_scan.is_some() || self.pending_startup_action.is_some() {
            return;
        }
        self.startup_action_context = Some((
            startup_text(
                self.preferences.language,
                "startup_ccleaner_autostart_action",
            )
            .to_owned(),
            startup_text(
                self.preferences.language,
                "startup_ccleaner_autostart_target",
            )
            .to_owned(),
        ));
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(startup::register_ccleaner_application_autostart());
        });
        self.pending_startup_action = Some(receiver);
        self.startup_message = None;
        self.startup_error = None;
    }

    pub(super) fn show_ccleaner_autostart_confirmation(&mut self, context: &egui::Context) {
        if !self.ccleaner_autostart_confirmation_open {
            return;
        }
        let language = self.preferences.language;
        let mut open = true;
        egui::Window::new(startup_text(
            language,
            "startup_ccleaner_autostart_confirm_title",
        ))
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .show(context, |ui| {
            ui.label(startup_text(
                language,
                "startup_ccleaner_autostart_confirm_description",
            ));
            ui.horizontal(|ui| {
                if ui
                    .button(startup_text(language, "startup_cancel"))
                    .clicked()
                {
                    self.ccleaner_autostart_confirmation_open = false;
                }
                if ui
                    .add_enabled(
                        self.pending_startup_scan.is_none()
                            && self.pending_startup_action.is_none(),
                        egui::Button::new(startup_text(
                            language,
                            "startup_ccleaner_autostart_register",
                        )),
                    )
                    .clicked()
                {
                    self.ccleaner_autostart_confirmation_open = false;
                    self.start_ccleaner_autostart_registration();
                }
            });
        });
        if !open {
            self.ccleaner_autostart_confirmation_open = false;
        }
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
                    self.startup_error = Some(
                        startup_text(self.preferences.language, "startup_windows_scan_stopped")
                            .to_owned(),
                    );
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
                    self.startup_boot_trace_error = Some(
                        startup_text(self.preferences.language, "startup_boot_query_stopped")
                            .to_owned(),
                    );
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
                    self.startup_message = Some(
                        startup_text(self.preferences.language, "startup_windows_completed")
                            .to_owned(),
                    );
                    let (action, target) =
                        self.startup_action_context.take().unwrap_or_else(|| {
                            (
                                startup_text(self.preferences.language, "startup_action_change")
                                    .to_owned(),
                                "Unknown".to_owned(),
                            )
                        });
                    self.record_automation_action(
                        &action,
                        &target,
                        startup_text(self.preferences.language, "startup_completed_successfully"),
                    );
                    self.refresh_startup();
                }
                Ok(Err(error)) => {
                    self.pending_startup_action = None;
                    let (action, target) =
                        self.startup_action_context.take().unwrap_or_else(|| {
                            (
                                startup_text(self.preferences.language, "startup_action_change")
                                    .to_owned(),
                                "Unknown".to_owned(),
                            )
                        });
                    self.record_automation_action(&action, &target, &error);
                    self.startup_error = Some(error);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending_startup_action = None;
                    let error =
                        startup_text(self.preferences.language, "startup_windows_action_stopped")
                            .to_owned();
                    let (action, target) =
                        self.startup_action_context.take().unwrap_or_else(|| {
                            (
                                startup_text(self.preferences.language, "startup_action_change")
                                    .to_owned(),
                                "Unknown".to_owned(),
                            )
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

fn startup_text(language: Language, key: &str) -> &'static str {
    crate::language::text(language, key)
}

fn startup_format(language: Language, key: &str, values: &[(&str, String)]) -> String {
    let mut value = startup_text(language, key).to_owned();
    for (name, replacement) in values {
        value = value.replace(&format!("{{{name}}}"), replacement);
    }
    value
}

fn source_label(language: Language, source: StartupSource) -> &'static str {
    match source {
        StartupSource::RegistryCurrentUser => {
            startup_text(language, "startup_source_registry_user")
        }
        StartupSource::RegistryLocalMachine64 => {
            startup_text(language, "startup_source_registry_64")
        }
        StartupSource::RegistryLocalMachine32 => {
            startup_text(language, "startup_source_registry_32")
        }
        StartupSource::StartupFolderUser => startup_text(language, "startup_source_folder_user"),
        StartupSource::StartupFolderAllUsers => {
            startup_text(language, "startup_source_folder_shared")
        }
        StartupSource::ScheduledTask => startup_text(language, "startup_source_scheduled_task"),
    }
}

fn linux_source_label(language: Language, source: &str) -> &str {
    match source {
        "System entry with user override" => {
            startup_text(language, "startup_source_linux_override")
        }
        "System entry" => startup_text(language, "startup_source_linux_system"),
        "User autostart entry" => startup_text(language, "startup_source_linux_user"),
        _ => source,
    }
}

fn mac_startup_kind_label(language: Language, kind: startup_macos::MacStartupKind) -> &'static str {
    match kind {
        startup_macos::MacStartupKind::UserAgent => {
            startup_text(language, "startup_source_mac_user_agent")
        }
        startup_macos::MacStartupKind::SystemAgent => {
            startup_text(language, "startup_source_mac_system_agent")
        }
        startup_macos::MacStartupKind::SystemDaemon => {
            startup_text(language, "startup_source_mac_system_daemon")
        }
        startup_macos::MacStartupKind::AppLogin => {
            startup_text(language, "startup_source_mac_app_login")
        }
    }
}

fn impact_label(language: Language, impact: StartupImpact) -> &'static str {
    match impact {
        StartupImpact::High => startup_text(language, "startup_impact_high"),
        StartupImpact::Medium => startup_text(language, "startup_impact_medium"),
        StartupImpact::Low => startup_text(language, "startup_impact_low"),
        StartupImpact::None => startup_text(language, "startup_impact_system"),
    }
}
