#[cfg(not(target_os = "macos"))]
use crate::gui_e2e::Target;
use super::*;
#[cfg(not(target_os = "macos"))]
use eframe::egui::{Color32, RichText};

// Derive sidebar order and target availability from the same page declaration.
macro_rules! pages {
    ($($(#[$attr:meta])* $page:ident,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(super) enum Page {
            $($(#[$attr])* $page,)*
        }

        #[cfg(any(test, not(target_os = "macos")))]
        impl Page {
            pub(super) const ALL: &'static [Self] = &[
                $($(#[$attr])* Self::$page,)*
            ];
        }
    };
}

pages! {
    Overview,
    Activity,
    Agent,
    AndroidHelp,
    AndroidDevices,
    Applications,
    #[cfg(windows)]
    WindowsUninstaller,
    #[cfg(windows)]
    WindowsContextMenu,
    #[cfg(windows)]
    WindowsKuduSettings,
    #[cfg(unix)]
    PosixKuduSettings,
    #[cfg(windows)]
    WindowsAssociationRestore,
    #[cfg(windows)]
    KuduAbout,
    #[cfg(windows)]
    WindowsActivation,
    #[cfg(windows)]
    WindowsServiceManager,
    #[cfg(windows)]
    WindowsRecovery,
    #[cfg(windows)]
    WindowsDriverManager,
    #[cfg(windows)]
    WindowsDebloater,
    #[cfg(windows)]
    WindowsWin11Debloat,
    #[cfg(windows)]
    WindowsWin11UpgradeCompatibility,
    Packages,
    Security,
    Cleanup,
    Monitoring,
    #[cfg(any(windows, unix))]
    KuduPerformanceDiagnostics,
    #[cfg(windows)]
    ComputeSharing,
    #[cfg(windows)]
    UserDataMigration,
    #[cfg(windows)]
    SoftwareMove,
    #[cfg(windows)]
    ProcessManagement,
    Automation,
    Startup,
    Hosts,
    Archives,
    Downloads,
    Screenshots,
    Preferences,
    About,
}

impl UnifiedApp {
    pub(super) fn prepare_page_frame(&mut self, context: &egui::Context) {
        if self.page != Page::Agent {
            self.agent_catalog_panel.cancel_auto_send_when_hidden();
            self.agent_catalog_panel.clear_secret(context);
        }
        #[cfg(target_os = "macos")]
        self.update_archive_default_handler(context);
        if self.page != Page::AndroidDevices {
            self.android_device_panel.clear_if_inactive();
        }
        #[cfg(windows)]
        if self.page != Page::Cleanup {
            self.ccleaner_rule_estimate_tab_active = false;
            self.ccleaner_rule_store_tab_active = false;
            self.ccleaner_space_usage_tab_active = false;
            self.ccleaner_space_usage_panel.clear_entry_scan_pending();
            self.ccleaner_download_organizer_tab_active = false;
            self.ccleaner_download_organizer_panel
                .clear_entry_scan_pending();
            self.ccleaner_softlink_tab_active = false;
            self.ccleaner_softlink_panel.clear_entry_analysis_pending();
            self.kudu_leftovers_tab_active = false;
        }
    }

    pub(super) fn show_workspace(&mut self, context: &egui::Context) {
        self.show_navigation(context);
        self.clear_inactive_confirmations();
        self.show_current_page(context);
    }

    fn show_navigation(&mut self, context: &egui::Context) {
        #[cfg(not(target_os = "macos"))]
        let colors = palette(self.theme);
        #[cfg(target_os = "macos")]
        if let Some(page) = self.macos_navigation.show(
            context,
            self.page,
            self.theme,
            self.preferences.language,
            self.preferences_error
                .as_deref()
                .or(self.application_tray_error.as_deref()),
        ) {
            if page != self.page {
                self.page = page;
                if page == Page::PosixKuduSettings {
                    self.kudu_settings_panel
                        .refresh_on_entry(self.preferences.language);
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        egui::SidePanel::left("navigation")
            .exact_width(205.0)
            .frame(
                egui::Frame::new()
                    .fill(colors.surface_container)
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(context, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add_space(12.0);
                    let language = self.preferences.language;
                    ui.label(
                        RichText::new(language::text(language, "workspace"))
                            .small()
                            .strong()
                            .color(colors.text_secondary),
                    );
                    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
                    let tray_error = self.application_tray_error.as_deref();
                    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
                    let tray_error: Option<&str> = None;
                    if let Some(error) = self.preferences_error.as_deref().or(tray_error) {
                        ui.label(
                            RichText::new(language::text(language, "preferences_unavailable"))
                                .small()
                                .color(app_material::warning()),
                        )
                        .on_hover_text(error);
                    }
                    ui.add_space(10.0);
                    #[cfg(windows)]
                    let security_label = {
                        let flagged_count = self
                            .windows_kudu_threat_monitor_panel
                            .flagged_count()
                            .saturating_add(
                                self.windows_kudu_breach_monitor_panel
                                    .unacknowledged_count(),
                            );
                        if flagged_count > 0 {
                            format!("Security ({flagged_count})")
                        } else {
                            "Security".to_owned()
                        }
                    };
                    #[cfg(not(windows))]
                    let security_label = "Security".to_owned();
                    for &page in Page::ALL {
                        let label = match page {
                            Page::Overview => "Overview",
                            Page::Activity => "Activity",
                            Page::Agent => "AI agent",
                            Page::AndroidHelp => "Android help",
                            Page::AndroidDevices => "Android devices",
                            Page::Applications => "Applications",
                            #[cfg(windows)]
                            Page::WindowsUninstaller => "Software uninstaller",
                            #[cfg(windows)]
                            Page::WindowsContextMenu => "Context menu",
                            #[cfg(windows)]
                            Page::WindowsKuduSettings => {
                                language::text(language, "kudu_settings_nav")
                            }
                            #[cfg(unix)]
                            Page::PosixKuduSettings => {
                                language::text(language, "kudu_settings_nav")
                            }
                            #[cfg(windows)]
                            Page::WindowsAssociationRestore => {
                                language::text(language, "association_restore_nav")
                            }
                            #[cfg(windows)]
                            Page::KuduAbout => language::text(language, "kudu_about_nav"),
                            #[cfg(windows)]
                            Page::WindowsActivation => "Windows activation",
                            #[cfg(windows)]
                            Page::WindowsServiceManager => "Service manager",
                            #[cfg(windows)]
                            Page::WindowsRecovery => "Recovery center",
                            #[cfg(windows)]
                            Page::WindowsDriverManager => "Driver manager",
                            #[cfg(windows)]
                            Page::WindowsDebloater => "App debloater",
                            #[cfg(windows)]
                            Page::WindowsWin11Debloat => "Win11 Debloat",
                            #[cfg(windows)]
                            Page::WindowsWin11UpgradeCompatibility => "Win11 upgrade compatibility",
                            Page::Packages => "Packages",
                            Page::Security => &security_label,
                            Page::Cleanup => "Cleanup",
                            Page::Monitoring => "Monitoring",
                            #[cfg(any(windows, unix))]
                            Page::KuduPerformanceDiagnostics => {
                                language::text(language, "kudu_diag_nav")
                            }
                            #[cfg(windows)]
                            Page::ComputeSharing => "Compute sharing",
                            #[cfg(windows)]
                            Page::UserDataMigration => "User data migration",
                            #[cfg(windows)]
                            Page::SoftwareMove => "Software migration",
                            #[cfg(windows)]
                            Page::ProcessManagement => "Process management",
                            Page::Automation => "Automation",
                            Page::Startup => "Startup items",
                            Page::Hosts => "Hosts",
                            Page::Archives => "Archives",
                            Page::Downloads => "Downloads",
                            Page::Screenshots => "Screenshots",
                            Page::Preferences => "Preferences",
                            Page::About => "About",
                        };
                        if navigation_item(
                            ui,
                            &mut self.page,
                            language,
                            page,
                            label,
                            colors.primary,
                        ) {
                            self.on_sidebar_entry(page);
                        }
                    }
                });
            });
    }

    #[cfg(not(target_os = "macos"))]
    fn on_sidebar_entry(&mut self, page: Page) {
        match page {
            #[cfg(windows)]
            Page::WindowsUninstaller => {
                let external_busy = self.security_operation_running();
                self.windows_uninstaller_panel
                    .refresh_on_entry(external_busy, self.preferences.language);
            }
            #[cfg(windows)]
            Page::WindowsContextMenu => {
                self.kudu_context_menu_panel.refresh_on_entry();
            }
            #[cfg(windows)]
            Page::WindowsKuduSettings => {
                self.kudu_settings_panel
                    .refresh_on_entry(self.preferences.language);
            }
            #[cfg(unix)]
            Page::PosixKuduSettings => {
                self.kudu_settings_panel
                    .refresh_on_entry(self.preferences.language);
            }
            #[cfg(windows)]
            Page::WindowsServiceManager => {
                self.kudu_service_manager_panel.refresh_on_entry();
            }
            #[cfg(windows)]
            Page::WindowsRecovery => {
                self.kudu_recovery_panel.refresh_on_entry();
            }
            #[cfg(windows)]
            Page::WindowsDriverManager => {
                self.kudu_driver_manager_panel.refresh_on_entry();
            }
            #[cfg(windows)]
            Page::WindowsDebloater => {
                self.kudu_debloater_panel.refresh_on_entry();
            }
            #[cfg(windows)]
            Page::WindowsWin11Debloat => {
                self.win11_debloat_panel.refresh_on_entry();
            }
            Page::Security => {
                #[cfg(windows)]
                {
                    let mut external_busy = self.security_operation_running();
                    if let Some(panel) = self.windows_firewall_audit_panel.as_mut() {
                        panel.refresh_on_entry(external_busy);
                    }
                    external_busy = self.security_operation_running();
                    if let Some(panel) = self.windows_privacy_settings_panel.as_mut() {
                        panel.refresh_on_entry(external_busy);
                    }
                }
            }
            #[cfg(windows)]
            Page::ComputeSharing => {
                self.compute_sharing_panel.on_entry();
            }
            #[cfg(windows)]
            Page::UserDataMigration => {
                self.user_data_migration_panel.on_entry();
            }
            #[cfg(windows)]
            Page::SoftwareMove => {
                self.software_move_panel.on_entry();
            }
            _ => {}
        }
    }

    fn clear_inactive_confirmations(&mut self) {
        if self.page != Page::Monitoring {
            self.confirm_process_termination = None;
        }
        #[cfg(windows)]
        if self.page != Page::ProcessManagement {
            self.process_management_panel.cancel_pending_confirmation();
        }
    }

    fn show_current_page(&mut self, context: &egui::Context) {
        let colors = palette(self.theme);
        let agent_language = self.preferences.language;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(colors.surface)
                    .inner_margin(egui::Margin::same(24)),
            )
            .show(context, |ui| match self.page {
                Page::Overview => self.show_overview(ui),
                Page::Preferences => self.show_preferences(ui),
                Page::About => {
                    about_panel::show(ui, self.theme, self.preferences.language);
                    if let Some(error) = self.osxutility_update_panel.show(
                        ui,
                        self.theme,
                        &mut self.preferences,
                    ) {
                        self.preferences_error = Some(error);
                        if let Some(error) = self.preferences_error.as_deref() {
                            self.record_preferences_save_error(error);
                        }
                    }
                }
                Page::Activity => self.show_activity(ui),
                Page::Agent => {
                    self.agent_catalog_panel.show(
                        ui,
                        self.theme,
                        agent_language,
                        &mut self.preferences,
                    );
                    for (context, error) in self.agent_catalog_panel.take_session_errors() {
                        self.record_session_error(context, &error, 3);
                    }
                }
                Page::AndroidHelp => self.show_android_help(ui),
                Page::AndroidDevices => self.android_device_panel.show(
                    ui,
                    self.theme,
                    self.preferences.language,
                ),
                Page::Applications => self.show_applications(ui),
                Page::Packages => self.show_packages(ui),
                Page::Security => {
                    egui::ScrollArea::vertical()
                        .id_salt("security_page_content")
                        .show(ui, |ui| {
                            self.show_security(ui);
                            #[cfg(any(target_os = "linux", target_os = "macos"))]
                            {
                                let language = self.preferences.language;
                                let panel_busy = self.posix_kudu_malware_panel.is_busy();
                                let host_busy = self.security_operation_running() && !panel_busy;
                                material_card(ui, self.theme, |ui| {
                                    ui.heading(crate::language::text(
                                        language,
                                        "kudu_malware_panel_title",
                                    ));
                                    self.posix_kudu_malware_panel
                                        .show(ui, host_busy, language);
                                });
                            }
                            #[cfg(windows)]
                            {
                                let language = self.preferences.language;
                                let panel_busy = self
                                    .kudu_malware_quarantine_panel
                                    .as_ref()
                                    .is_some_and(
                                        kudu_malware_quarantine_panel::KuduMalwareQuarantinePanel::is_busy,
                                    );
                                let host_busy = self.security_operation_running() && !panel_busy;
                                if let Some(panel) =
                                    self.kudu_malware_quarantine_panel.as_mut()
                                {
                                    material_card(ui, self.theme, |ui| {
                                        ui.heading(crate::language::text(
                                            language,
                                            "kudu_malware_panel_title",
                                        ));
                                        panel.show(ui, host_busy, language);
                                    });
                                } else if let Some(error) =
                                    self.kudu_malware_quarantine_error.as_deref()
                                {
                                    material_card(ui, self.theme, |ui| {
                                        ui.heading(crate::language::text(
                                            language,
                                            "kudu_malware_panel_title",
                                        ));
                                        ui.colored_label(app_material::error(), error);
                                    });
                                }
                            }
                        });
                }
                Page::Cleanup => self.show_cleanup(ui),
                Page::Monitoring => self.show_monitoring(ui),
                #[cfg(any(windows, unix))]
                Page::KuduPerformanceDiagnostics => {
                    if let Some(panel) = self.kudu_performance_diagnostics_panel.as_mut() {
                        panel.show(ui, context, self.theme, self.preferences.language);
                    } else {
                        material_card(ui, self.theme, |ui| {
                            ui.heading(language::text(
                                self.preferences.language,
                                "kudu_diag_title",
                            ));
                            ui.colored_label(
                                app_material::error(),
                                self.kudu_performance_diagnostics_error
                                    .as_deref()
                                    .unwrap_or("Kudu diagnostics are unavailable."),
                            );
                        });
                    }
                }
                #[cfg(windows)]
                Page::ComputeSharing => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy();
                    self.compute_sharing_panel.render(
                        ui,
                        self.theme,
                        self.preferences.language,
                        other_operations_busy,
                    );
                }
                #[cfg(windows)]
                Page::UserDataMigration => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy();
                    self.user_data_migration_panel.render(
                        ui,
                        self.theme,
                        self.preferences.language,
                        other_operations_busy,
                    );
                }
                #[cfg(windows)]
                Page::SoftwareMove => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy();
                    self.software_move_panel.render(
                        ui,
                        self.theme,
                        self.preferences.language,
                        other_operations_busy,
                    );
                }
                #[cfg(windows)]
                Page::ProcessManagement => {
                    let theme = self.theme;
                    let language = self.preferences.language;
                    let elevated = app_platform_windows::windows_is_elevated();
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running_excluding_process_management();
                    let panel = &mut self.process_management_panel;
                    material_card(ui, theme, |ui| {
                        panel.show(ui, theme, language, other_operations_busy, elevated)
                    });
                }
                Page::Automation => {
                    self.show_automation(ui);
                    #[cfg(any(windows, unix))]
                    {
                        ui.add_space(18.0);
                        let other_busy = self.schedule_host_busy()
                            || self.kudu_schedule_execution_busy();
                        self.kudu_schedules_panel.show(
                            ui,
                            self.theme,
                            self.preferences.language,
                            other_busy,
                        );
                    }
                }
                Page::Startup => self.show_startup(ui),
                Page::Hosts => self.show_hosts(ui),
                Page::Archives => self.show_archives(ui),
                Page::Downloads => self.show_downloads(ui),
                Page::Screenshots => self.show_screenshots(ui),
                #[cfg(windows)]
                Page::WindowsUninstaller => self.show_windows_uninstaller_page(ui),
                #[cfg(windows)]
                Page::WindowsContextMenu => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy();
                    self.kudu_context_menu_panel
                        .show(
                            ui,
                            self.theme,
                            other_operations_busy,
                            self.preferences.language,
                        );
                }
                #[cfg(windows)]
                Page::WindowsKuduSettings => {
                    let language = self.preferences.language;
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy();
                    material_card(ui, self.theme, |ui| {
                        self.kudu_settings_panel
                            .show(ui, language, other_operations_busy)
                    });
                }
                #[cfg(unix)]
                Page::PosixKuduSettings => {
                    let language = self.preferences.language;
                    let other_operations_busy =
                        self.cleanup_busy() || self.security_operation_running();
                    material_card(ui, self.theme, |ui| {
                        self.kudu_settings_panel
                            .show(ui, language, other_operations_busy)
                    });
                }
                #[cfg(windows)]
                Page::WindowsAssociationRestore => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy();
                    self.windows_association_restore_panel.show(
                        ui,
                        self.theme,
                        self.preferences.language,
                        other_operations_busy,
                        app_platform_windows::CCLEANER_ASSOCIATIONS_CONFIRMATION,
                        |phrase| {
                            app_platform_windows::restore_default_explorer_associations(&phrase)
                                .map_err(|error| error.to_string())
                        },
                    );
                }
                #[cfg(windows)]
                Page::KuduAbout => {
                    kudu_about_panel::show(ui, self.theme, self.preferences.language);
                }
                #[cfg(windows)]
                Page::WindowsActivation => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy();
                    self.windows_activation_panel
                        .show(
                            ui,
                            self.theme,
                            other_operations_busy,
                            self.preferences.language,
                        );
                }
                #[cfg(windows)]
                Page::WindowsServiceManager => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy();
                    self.kudu_service_manager_panel
                        .show(
                            ui,
                            self.theme,
                            other_operations_busy,
                            self.preferences.language,
                        );
                }
                #[cfg(windows)]
                Page::WindowsRecovery => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy();
                    self.kudu_recovery_panel
                        .show(
                            ui,
                            self.theme,
                            other_operations_busy,
                            self.preferences.language,
                        );
                }
                #[cfg(windows)]
                Page::WindowsDriverManager => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy();
                    self.kudu_driver_manager_panel
                        .show(
                            ui,
                            self.theme,
                            other_operations_busy,
                            self.preferences.language,
                        );
                }
                #[cfg(windows)]
                Page::WindowsDebloater => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy();
                    self.kudu_debloater_panel
                        .show(ui, self.theme, other_operations_busy, self.preferences.language);
                }
                #[cfg(windows)]
                Page::WindowsWin11Debloat => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy_excluding_win11_debloat();
                    self.win11_debloat_panel
                        .show(ui, self.theme, other_operations_busy, self.preferences.language);
                }
                #[cfg(windows)]
                Page::WindowsWin11UpgradeCompatibility => {
                    let other_operations_busy = self.cleanup_busy()
                        || self.security_operation_running()
                        || self.windows_software_operations_busy_excluding_win11_debloat();
                    material_card(ui, self.theme, |ui| {
                        self.win11_upgrade_compatibility_panel.show(
                            ui,
                            other_operations_busy,
                            self.preferences.language,
                        )
                    });
                }
            });
    }
}

#[cfg(not(target_os = "macos"))]
fn navigation_item(
    ui: &mut egui::Ui,
    selected: &mut Page,
    language: language::Language,
    page: Page,
    label: &str,
    primary: Color32,
) -> bool {
    let active = *selected == page;
    let label = language::navigation_label(language, label);
    let text = if active {
        RichText::new(label).strong().color(primary)
    } else {
        RichText::new(label)
    };
    let clicked = ui
        .scope_builder(
            egui::UiBuilder::new().layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.add_sized(
                    [ui.available_width(), 40.0],
                    egui::Button::selectable(active, text),
                )
            },
        )
        .inner
        .e2e_navigation(page)
        .clicked();
    if clicked {
        let changed = *selected != page;
        *selected = page;
        return changed;
    }
    false
}
