use crate::{loading, material_card, UnifiedApp};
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
                refresh_enabled &= self.pending_sparkle_check.is_none();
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
                    self.pending_scan.is_none()
                        && self.pending_sparkle_check.is_none()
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
        if self.pending_sparkle_check.is_some() {
            loading(ui, "Checking signed Sparkle appcast feeds...");
        }
        #[cfg(target_os = "macos")]
        if let Some(report) = &self.sparkle_check_report {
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
                    if let Some(url) = &update.update_url {
                        ui.hyperlink_to("Open HTTPS update link", url);
                    }
                });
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
