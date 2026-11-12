#[cfg(target_os = "macos")]
use crate::homebrew::{BrewAction, Operation as BrewOperation, PackageKind};
use crate::{loading, material_card, sparkle_installer, UnifiedApp};
use eframe::egui;

impl UnifiedApp {
    pub(super) fn show_applications(&mut self, ui: &mut egui::Ui) {
        #[cfg(target_os = "macos")]
        if self.show_mac_app_uninstall {
            if ui.button("← Installed applications").clicked() {
                self.show_mac_app_uninstall = false;
            }
            let other_busy = self.cleanup_busy()
                || self.security_operation_running()
                || self.windows_software_operations_busy();
            self.mac_app_uninstall_panel
                .show(ui, self.theme, other_busy);
            return;
        }
        #[cfg(target_os = "macos")]
        if self.show_uninstall_history {
            if ui.button("← Installed applications").clicked() {
                self.show_uninstall_history = false;
            }
            let other_busy = self.cleanup_busy()
                || self.security_operation_running()
                || self.windows_software_operations_busy();
            self.uninstall_history_panel
                .show(ui, self.theme, other_busy);
            return;
        }
        ui.horizontal(|ui| {
            ui.heading("Installed applications");
            let mut refresh_enabled = self.pending_scan.is_none();
            #[cfg(target_os = "macos")]
            {
                refresh_enabled &= !self.sparkle_update_busy();
            }
            if ui
                .add_enabled(refresh_enabled, egui::Button::new("Refresh"))
                .clicked()
            {
                self.refresh_applications();
            }
            #[cfg(target_os = "macos")]
            if ui.button("Recently Uninstalled").clicked() {
                self.show_uninstall_history = true;
                self.uninstall_history_panel.refresh();
            }
            #[cfg(target_os = "macos")]
            if ui.button("Review App Removal").clicked() {
                self.show_mac_app_uninstall = true;
            }
            #[cfg(target_os = "macos")]
            if ui
                .add_enabled(
                    !self.sparkle_update_busy()
                        && self
                            .applications
                            .iter()
                            .any(|app| app.sparkle_feed_url.is_some()),
                    egui::Button::new(if self.pending_sparkle_check.is_some() {
                        "Checking Sparkle updates…"
                    } else {
                        "Check Sparkle updates"
                    }),
                )
                .clicked()
            {
                self.check_sparkle_updates();
            }
            #[cfg(target_os = "macos")]
            if ui
                .add_enabled(
                    !self.sparkle_update_busy()
                        && crate::platform::homebrew_executable().is_some()
                        && !self.applications.is_empty(),
                    egui::Button::new(if self.pending_homebrew_cask_update.is_some() {
                        "Checking Homebrew Cask updates…"
                    } else {
                        "Check Homebrew Cask updates"
                    }),
                )
                .clicked()
            {
                self.check_homebrew_cask_updates();
            }
        });
        self.application_collections_panel.show(ui, self.theme);
        ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Filter applications"));
        if self.pending_scan.is_some() && self.applications.is_empty() {
            loading(ui, "Scanning applications...");
            return;
        }
        if self.pending_scan.is_some() {
            loading(ui, "Refreshing applications...");
        }
        if self.application_scan_skipped > 0 {
            ui.colored_label(
                app_material::warning(),
                format!(
                    "{} application entries could not be fully inspected.",
                    self.application_scan_skipped
                ),
            );
        }
        #[cfg(target_os = "macos")]
        if self.pending_sparkle_recovery.is_some() {
            loading(ui, "Recovering interrupted application updates...");
        }
        #[cfg(target_os = "macos")]
        if self.pending_sparkle_check.is_some() {
            loading(ui, "Checking signed Sparkle appcast feeds...");
        }
        #[cfg(target_os = "macos")]
        if self.pending_homebrew_cask_update.is_some() {
            loading(ui, "Checking installed Homebrew Cask applications...");
        }
        #[cfg(target_os = "macos")]
        if self.pending_sparkle_install.is_some() {
            loading(
                ui,
                self.sparkle_install_message
                    .as_deref()
                    .unwrap_or("Installing signed application update..."),
            );
        }
        #[cfg(target_os = "macos")]
        if let Some(error) = &self.sparkle_install_error {
            ui.colored_label(app_material::warning(), error);
        }
        #[cfg(target_os = "macos")]
        if self.pending_sparkle_install.is_some() {
            for message in self.sparkle_install_logs.iter().rev().take(4).rev() {
                ui.small(message);
            }
        }
        #[cfg(target_os = "macos")]
        if self.pending_sparkle_install.is_none() {
            if let Some(message) = &self.sparkle_install_message {
                ui.small(message);
            }
        }
        #[cfg(target_os = "macos")]
        if !self.sparkle_recovery_messages.is_empty() {
            for message in &self.sparkle_recovery_messages {
                ui.small(message);
            }
        }
        #[cfg(target_os = "macos")]
        if let Some(report) = self.sparkle_check_report.clone() {
            ui.label(format!(
                "Sparkle feeds: {} checked · {} current · {} updates · {} failed · {} skipped",
                report.checked,
                report.current,
                report.updates.len(),
                report.failed,
                report.skipped
            ));
            for error in &report.errors {
                ui.colored_label(app_material::warning(), error);
            }
            for update in &report.updates {
                material_card(ui, self.theme, |ui| {
                    ui.strong(&update.name);
                    ui.label(format!(
                        "{} → {}",
                        update.installed_version, update.latest_version
                    ));
                    if self.pending_sparkle_install.is_some()
                        && self.sparkle_install_path.as_deref()
                            == Some(update.app.location.as_str())
                    {
                        if let Some(progress) = self.sparkle_install_progress {
                            ui.add(
                                egui::ProgressBar::new(progress as f32 / 100.0).show_percentage(),
                            );
                        } else {
                            ui.add(egui::ProgressBar::new(0.0).animate(true));
                        }
                        if let Some(message) = &self.sparkle_install_message {
                            ui.small(message);
                        }
                    } else if sparkle_installer::can_install(&update.app, update) {
                        if ui
                            .add_enabled(
                                !self.sparkle_update_busy(),
                                egui::Button::new("Install signed update"),
                            )
                            .clicked()
                        {
                            self.install_sparkle_update(update.clone());
                        }
                        if let Some(url) = &update.update_url {
                            ui.hyperlink_to("Open vendor update page", url);
                        }
                    } else if let Some(url) = &update.update_url {
                        ui.hyperlink_to("Open HTTPS update page", url);
                    }
                });
            }
        }
        #[cfg(target_os = "macos")]
        if let Some(report) = self.homebrew_cask_update_report.clone() {
            ui.label(format!(
                "Homebrew Casks: {} matched · {} current · {} updates · {} failed",
                report.checked,
                report.current,
                report.updates.len(),
                report.failed
            ));
            for error in &report.errors {
                ui.colored_label(app_material::warning(), error);
            }
            for update in &report.updates {
                material_card(ui, self.theme, |ui| {
                    ui.strong(&update.app.name);
                    ui.label(format!(
                        "{} → {} · Cask {}",
                        if update.installed_version.is_empty() {
                            "Unknown version"
                        } else {
                            &update.installed_version
                        },
                        update.latest_version,
                        update.token
                    ));
                    if let Ok(operation) =
                        BrewOperation::new(BrewAction::Upgrade, PackageKind::Cask, &update.token)
                    {
                        if ui
                            .add_enabled(
                                !self.sparkle_update_busy(),
                                egui::Button::new("Upgrade Cask"),
                            )
                            .clicked()
                        {
                            self.confirm_brew_operation = Some(operation.with_greedy(true));
                        }
                    }
                    if let Some(url) = &update.homepage {
                        ui.hyperlink_to("Cask homepage", url);
                    }
                });
                ui.add_space(8.0);
            }
            if let Some(result) = &self.brew_notice {
                match result {
                    Ok(message) => {
                        ui.colored_label(app_material::success(), message);
                    }
                    Err(message) => {
                        ui.colored_label(app_material::error(), message);
                    }
                }
            }
        }
        let query = self.search.to_lowercase();
        let visible_applications = self
            .applications
            .iter()
            .filter(|app| {
                app.name.to_lowercase().contains(&query)
                    && self.application_collections_panel.app_is_visible(app)
            })
            .cloned()
            .collect::<Vec<_>>();
        ui.add_space(8.0);
        if visible_applications.is_empty() && self.pending_scan.is_none() {
            ui.label("No applications match this collection and filter.");
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for app in &visible_applications {
                material_card(ui, self.theme, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.strong(&app.name);
                            if !app.version.is_empty() {
                                ui.label(format!("Version {}", app.version));
                            }
                            if let Some(build_version) = &app.build_version {
                                if !build_version.is_empty() && build_version != &app.version {
                                    ui.small(format!("Build {build_version}"));
                                }
                            }
                            ui.small(format!("{} · {}", app.source, app.location));
                            if let Some(port_name) = &app.port_name {
                                ui.small(format!("MacPorts package {port_name}"));
                            }
                            if app.has_app_store_receipt {
                                ui.small("App Store receipt detected");
                            }
                            if app.sparkle_feed_url.is_some() {
                                ui.small("Sparkle update feed configured");
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            self.application_collections_panel
                                .show_application_menu(ui, app);
                        });
                    });
                });
                ui.add_space(8.0);
            }
        });
    }
}
