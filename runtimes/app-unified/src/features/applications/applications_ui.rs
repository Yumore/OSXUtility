#[cfg(target_os = "macos")]
use crate::homebrew::{BrewAction, Operation as BrewOperation, PackageKind};
#[cfg(target_os = "macos")]
use crate::sparkle_installer;
use crate::{loading, material_card, UnifiedApp};
use eframe::egui;

fn localized_application_source(language: crate::language::Language, source: &str) -> String {
    let key = match source {
        "MacPorts application" => "apps_source_macports_application",
        "Application bundle" => "apps_source_application_bundle",
        "Desktop entry" => "apps_source_desktop_entry",
        "Windows registry" => "apps_source_windows_registry",
        _ => return source.to_owned(),
    };
    crate::language::text(language, key).to_owned()
}

impl UnifiedApp {
    pub(super) fn show_applications(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        if let Some(error) = self.osxutility_update_panel.show(
            ui,
            self.theme,
            &mut self.preferences,
        ) {
            self.preferences_error = Some(error);
        }
        ui.add_space(12.0);
        #[cfg(target_os = "macos")]
        if self.show_mac_app_uninstall {
            if ui
                .button(format!(
                    "← {}",
                    crate::language::text(language, "apps_installed_title")
                ))
                .clicked()
            {
                self.show_mac_app_uninstall = false;
            }
            let other_busy = self.cleanup_busy()
                || self.security_operation_running()
                || self.windows_software_operations_busy();
            self.mac_app_uninstall_panel
                .show(ui, self.theme, other_busy, language);
            return;
        }
        #[cfg(target_os = "macos")]
        if self.show_uninstall_history {
            if ui
                .button(format!(
                    "← {}",
                    crate::language::text(language, "apps_installed_title")
                ))
                .clicked()
            {
                self.show_uninstall_history = false;
            }
            let other_busy = self.cleanup_busy()
                || self.security_operation_running()
                || self.windows_software_operations_busy();
            self.uninstall_history_panel
                .show(ui, self.theme, other_busy, language);
            return;
        }
        #[cfg(target_os = "macos")]
        let homebrew_available = crate::platform::homebrew_executable().is_some();
        ui.horizontal(|ui| {
            ui.heading(crate::language::text(language, "apps_installed_title"));
            let mut refresh_enabled = self.pending_scan.is_none();
            #[cfg(target_os = "macos")]
            {
                refresh_enabled &= !self.sparkle_update_busy();
            }
            if ui
                .add_enabled(
                    refresh_enabled,
                    egui::Button::new(crate::language::text(language, "apps_refresh")),
                )
                .clicked()
            {
                self.refresh_applications();
            }
            #[cfg(target_os = "macos")]
            if ui
                .button(crate::language::text(language, "apps_recently_uninstalled"))
                .clicked()
            {
                self.show_uninstall_history = true;
                self.uninstall_history_panel.refresh();
            }
            #[cfg(target_os = "macos")]
            if ui
                .button(crate::language::text(language, "apps_review_removal"))
                .clicked()
            {
                self.show_mac_app_uninstall = true;
            }
            #[cfg(target_os = "macos")]
            ui.menu_button("⋯", |ui| {
                if ui
                    .button(crate::language::text(
                        language,
                        "apps_finder_extension_management",
                    ))
                    .clicked()
                {
                    crate::finder_uninstall::open_extension_management_interface();
                    ui.close();
                }
            });
            #[cfg(target_os = "macos")]
            {
                let can_check_all = self
                    .applications
                    .iter()
                    .any(|app| app.sparkle_feed_url.is_some() || app.has_app_store_receipt)
                    || (homebrew_available && !self.applications.is_empty());
                let checking_any = self.pending_sparkle_check.is_some()
                    || self.pending_homebrew_cask_update.is_some()
                    || self.pending_app_store_update.is_some();
                if ui
                    .add_enabled(
                        can_check_all && !self.sparkle_update_busy(),
                        egui::Button::new(crate::language::text(
                            language,
                            if checking_any {
                                "apps_checking_all_updates"
                            } else {
                                "apps_check_all_updates"
                            },
                        )),
                    )
                    .clicked()
                {
                    self.check_all_application_updates();
                }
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
                        crate::language::text(language, "apps_checking_sparkle_updates")
                    } else {
                        crate::language::text(language, "apps_check_sparkle_updates")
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
                        && homebrew_available
                        && !self.applications.is_empty(),
                    egui::Button::new(if self.pending_homebrew_cask_update.is_some() {
                        crate::language::text(language, "apps_checking_homebrew_cask_updates")
                    } else {
                        crate::language::text(language, "apps_check_homebrew_cask_updates")
                    }),
                )
                .clicked()
            {
                self.check_homebrew_cask_updates();
            }
            #[cfg(target_os = "macos")]
            if ui
                .add_enabled(
                    !self.sparkle_update_busy()
                        && self
                            .applications
                            .iter()
                            .any(|app| app.has_app_store_receipt),
                    egui::Button::new(if self.pending_app_store_update.is_some() {
                        crate::language::text(language, "apps_checking_app_store_updates")
                    } else {
                        crate::language::text(language, "apps_check_app_store_updates")
                    }),
                )
                .clicked()
            {
                self.check_app_store_updates();
            }
        });
        self.application_collections_panel
            .show(ui, self.theme, language);
        ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .hint_text(crate::language::text(language, "apps_filter_hint")),
        );
        if self.pending_scan.is_some() && self.applications.is_empty() {
            loading(ui, crate::language::text(language, "apps_scanning"));
            return;
        }
        if self.pending_scan.is_some() {
            loading(ui, crate::language::text(language, "apps_refreshing"));
        }
        if self.application_scan_skipped > 0 {
            ui.colored_label(
                app_material::warning(),
                format!(
                    "{}: {}",
                    crate::language::text(language, "apps_uninspected_entries"),
                    self.application_scan_skipped
                ),
            );
        }
        #[cfg(target_os = "macos")]
        if self.pending_sparkle_recovery.is_some() {
            loading(
                ui,
                crate::language::text(language, "apps_recovering_sparkle_updates"),
            );
        }
        #[cfg(target_os = "macos")]
        if self.pending_sparkle_check.is_some() {
            loading(
                ui,
                crate::language::text(language, "apps_checking_signed_feeds"),
            );
        }
        #[cfg(target_os = "macos")]
        if self.pending_homebrew_cask_update.is_some() {
            loading(
                ui,
                crate::language::text(language, "apps_checking_installed_casks"),
            );
        }
        #[cfg(target_os = "macos")]
        if self.pending_app_store_update.is_some() {
            loading(
                ui,
                crate::language::text(language, "apps_checking_app_store_updates"),
            );
        }
        #[cfg(target_os = "macos")]
        if self.pending_sparkle_install.is_some() {
            loading(
                ui,
                self.sparkle_install_message
                    .as_deref()
                    .unwrap_or(crate::language::text(
                        language,
                        "apps_installing_signed_update",
                    )),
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
                "{} · {}: {} · {}: {} · {}: {} · {}: {} · {}: {}",
                crate::language::text(language, "apps_sparkle_feeds"),
                crate::language::text(language, "apps_checked"),
                report.checked,
                crate::language::text(language, "apps_current"),
                report.current,
                crate::language::text(language, "apps_updates"),
                report.updates.len(),
                crate::language::text(language, "apps_failed"),
                report.failed,
                crate::language::text(language, "apps_skipped"),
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
                                egui::Button::new(crate::language::text(
                                    language,
                                    "apps_install_signed_update",
                                )),
                            )
                            .clicked()
                        {
                            self.install_sparkle_update(update.clone());
                        }
                        if let Some(url) = &update.update_url {
                            ui.hyperlink_to(
                                crate::language::text(language, "apps_open_vendor_update_page"),
                                url,
                            );
                        }
                    } else if let Some(url) = &update.update_url {
                        ui.hyperlink_to(
                            crate::language::text(language, "apps_open_https_update_page"),
                            url,
                        );
                    }
                });
            }
        }
        #[cfg(target_os = "macos")]
        if let Some(report) = self.homebrew_cask_update_report.clone() {
            ui.label(format!(
                "{} · {}: {} · {}: {} · {}: {} · {}: {}",
                crate::language::text(language, "apps_homebrew_casks"),
                crate::language::text(language, "apps_matched"),
                report.checked,
                crate::language::text(language, "apps_current"),
                report.current,
                crate::language::text(language, "apps_updates"),
                report.updates.len(),
                crate::language::text(language, "apps_failed"),
                report.failed
            ));
            for error in &report.errors {
                ui.colored_label(app_material::warning(), error);
            }
            for update in &report.updates {
                material_card(ui, self.theme, |ui| {
                    ui.strong(&update.app.name);
                    ui.label(format!(
                        "{} → {} · {} {}",
                        if update.installed_version.is_empty() {
                            crate::language::text(language, "apps_unknown_version")
                        } else {
                            &update.installed_version
                        },
                        update.latest_version,
                        crate::language::text(language, "apps_cask"),
                        update.token
                    ));
                    if let Ok(operation) =
                        BrewOperation::new(BrewAction::Upgrade, PackageKind::Cask, &update.token)
                    {
                        if ui
                            .add_enabled(
                                !self.sparkle_update_busy(),
                                egui::Button::new(crate::language::text(
                                    language,
                                    "apps_upgrade_cask",
                                )),
                            )
                            .clicked()
                        {
                            self.confirm_brew_operation = Some(operation.with_greedy(true));
                        }
                    }
                    if let Some(url) = &update.homepage {
                        ui.hyperlink_to(crate::language::text(language, "apps_cask_homepage"), url);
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
        #[cfg(target_os = "macos")]
        if let Some(report) = self.app_store_update_report.clone() {
            ui.label(format!(
                "{} · {}: {} · {}: {} · {}: {} · {}: {} · {}: {}",
                crate::language::text(language, "apps_app_store_updates"),
                crate::language::text(language, "apps_checked"),
                report.checked,
                crate::language::text(language, "apps_current"),
                report.current,
                crate::language::text(language, "apps_updates"),
                report.updates.len(),
                crate::language::text(language, "apps_failed"),
                report.failed,
                crate::language::text(language, "apps_skipped"),
                report.skipped
            ));
            for error in &report.errors {
                ui.colored_label(app_material::warning(), error);
            }
            for update in &report.updates {
                material_card(ui, self.theme, |ui| {
                    ui.strong(&update.app.name);
                    ui.label(format!(
                        "{} → {} · App Store",
                        update.app.version, update.latest_version
                    ));
                    if let Some(track_id) = update.track_id {
                        if let Ok(operation) = crate::app_store::MasOperation::new(
                            track_id,
                            &update.app.name,
                            crate::app_store::MasAction::Update,
                        ) {
                            if ui
                                .add_enabled(
                                    !self.sparkle_update_busy()
                                        && crate::platform::mas_executable().is_some(),
                                    egui::Button::new(crate::language::text(
                                        language,
                                        "apps_update_via_app_store",
                                    )),
                                )
                                .clicked()
                            {
                                self.confirm_mas_operation = Some(operation);
                            }
                        }
                    }
                    if let Some(url) = &update.store_url {
                        ui.hyperlink_to(
                            crate::language::text(language, "apps_open_app_store_page"),
                            url,
                        );
                    }
                });
                ui.add_space(8.0);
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
            ui.label(crate::language::text(language, "apps_no_match"));
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for app in &visible_applications {
                material_card(ui, self.theme, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.strong(&app.name);
                            if !app.version.is_empty() {
                                ui.label(format!(
                                    "{} {}",
                                    crate::language::text(language, "apps_version"),
                                    app.version
                                ));
                            }
                            if let Some(build_version) = &app.build_version {
                                if !build_version.is_empty() && build_version != &app.version {
                                    ui.small(format!(
                                        "{} {build_version}",
                                        crate::language::text(language, "apps_build")
                                    ));
                                }
                            }
                            ui.small(format!(
                                "{} · {}",
                                localized_application_source(language, app.source),
                                app.location
                            ));
                            if let Some(port_name) = &app.port_name {
                                ui.small(format!(
                                    "{} {port_name}",
                                    crate::language::text(language, "apps_macports_package")
                                ));
                            }
                            if app.has_app_store_receipt {
                                ui.small(crate::language::text(language, "apps_app_store_receipt"));
                            }
                            if app.sparkle_feed_url.is_some() {
                                ui.small(crate::language::text(
                                    language,
                                    "apps_sparkle_feed_configured",
                                ));
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            self.application_collections_panel
                                .show_application_menu(ui, app, language);
                        });
                    });
                });
                ui.add_space(8.0);
            }
        });
    }
}
