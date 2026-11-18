use crate::app_store::{MasAction, MasOperation};
use crate::linux_operations::{Action as LinuxAction, Operation as LinuxOperation};
use crate::linux_packages;
use crate::{
    homebrew, loading, macports, material_card, platform, windows_updates, PackageSource,
    PackageTab, UnifiedApp,
};
use app_core::kudu_software_updater::SoftwareUpdateRequestItem;
use eframe::egui;
use homebrew::{BatchUninstall, BatchUpgrade, BrewAction, Operation as BrewOperation, PackageKind};
use macports::{PortAction, PortBatchUpgrade, PortOperation};

impl UnifiedApp {
    pub(super) fn show_packages(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        ui.heading(text("packages_title"));
        if cfg!(target_os = "linux") {
            self.show_linux_packages(ui);
            return;
        }
        if cfg!(target_os = "windows") {
            self.show_windows_packages(ui);
            return;
        }
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut self.package_source,
                PackageSource::MacPorts,
                "MacPorts",
            );
            ui.selectable_value(
                &mut self.package_source,
                PackageSource::Homebrew,
                "Homebrew",
            );
            ui.selectable_value(
                &mut self.package_source,
                PackageSource::AppStore,
                "App Store",
            );
            #[cfg(target_os = "macos")]
            ui.selectable_value(
                &mut self.package_source,
                PackageSource::RepoStore,
                text("packages_repo_store_title"),
            );
        });
        ui.add_space(10.0);
        match self.package_source {
            PackageSource::MacPorts => self.show_macports(ui),
            PackageSource::Homebrew => self.show_homebrew(ui),
            PackageSource::AppStore => self.show_app_store(ui),
            PackageSource::RepoStore => {
                #[cfg(target_os = "macos")]
                self.show_repo_store(ui);
                #[cfg(not(target_os = "macos"))]
                ui.label(text("packages_repo_store_unsupported"));
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn show_repo_store(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        ui.heading(text("packages_repo_store_title"));
        ui.label(text("packages_repo_store_description"));
        ui.small(text("packages_repo_store_install_warning"));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.repo_store_query)
                    .hint_text(text("packages_repo_store_search_hint")),
            );
            let submit = ui
                .add_enabled(
                    self.pending_repo_store_search.is_none()
                        && self.pending_repo_store_prepare.is_none()
                        && self.pending_repo_store_install.is_none(),
                    egui::Button::new(text("packages_search")),
                )
                .clicked()
                || (response.lost_focus()
                    && ui.input(|input| input.key_pressed(egui::Key::Enter)));
            if submit {
                self.search_repo_store();
            }
        });
        if let Some(error) = &self.repo_store_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(notice) = &self.repo_store_notice {
            match notice {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(message) => {
                    ui.colored_label(app_material::error(), message);
                }
            }
        }
        if self.pending_repo_store_search.is_some() {
            loading(ui, text("packages_repo_store_searching"));
        }
        if self.pending_repo_store_prepare.is_some() {
            loading(ui, text("packages_repo_store_loading_release"));
        }
        if self.pending_repo_store_install.is_some() {
            let waiting_for_authorization = self
                .repo_store_install_progress
                .as_ref()
                .is_some_and(|(stage, _, _, _)| {
                    stage == "Waiting for administrator authorization"
                });
            ui.horizontal(|ui| {
                loading(ui, text("packages_repo_store_installing"));
                if ui
                    .add_enabled(!waiting_for_authorization, egui::Button::new(text("cancel")))
                    .clicked()
                {
                    if let Some(cancel) = &self.repo_store_install_cancel {
                        cancel.cancel();
                    }
                }
            });
            if let Some((stage, completed, total, message)) = &self.repo_store_install_progress {
                let stage = repo_store_stage_label(stage, language);
                let summary = match (completed, total) {
                    (Some(completed), Some(total)) if *total > 0 => format!(
                        "{} · {}% · {}",
                        stage,
                        ((*completed as u128 * 100) / *total as u128).min(100),
                        message
                    ),
                    _ if message.is_empty() => stage.to_owned(),
                    _ => format!("{stage} · {message}"),
                };
                ui.small(summary);
            }
        }
        if !self.repo_store_install_logs.is_empty() {
            egui::CollapsingHeader::new(text("packages_repo_store_activity"))
                .default_open(false)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(120.0)
                        .show(ui, |ui| {
                            for line in &self.repo_store_install_logs {
                                ui.small(line);
                            }
                        });
                });
        }
        if self.repo_store_results.is_empty()
            && self.pending_repo_store_search.is_none()
            && self.pending_repo_store_prepare.is_none()
            && self.pending_repo_store_install.is_none()
        {
            ui.label(if self.repo_store_searched {
                text("packages_repo_store_no_results")
            } else {
                text("packages_repo_store_search_prompt")
            });
        }
        if !self.repo_store_results.is_empty() {
            ui.label(
                text("packages_results_count")
                    .replace("{count}", &self.repo_store_results.len().to_string()),
            );
            ui.add_space(8.0);
            let mut requested_repository = None;
            egui::ScrollArea::vertical().show(ui, |ui| {
                for result in &self.repo_store_results {
                    material_card(ui, self.theme, |ui| {
                        ui.horizontal(|ui| {
                            ui.strong(&result.full_name);
                            ui.small(
                                text("packages_repo_store_stars")
                                    .replace("{count}", &result.stars.to_string()),
                            );
                        });
                        if result.has_macos_installer {
                            ui.small(text("packages_repo_store_macos_available"));
                        }
                        if let Some(description) = result
                            .description
                            .as_deref()
                            .map(str::trim)
                            .filter(|description| !description.is_empty())
                        {
                            ui.label(description);
                        }
                        ui.horizontal(|ui| {
                            if let Some(tag) = &result.latest_tag {
                                ui.small(
                                    text("packages_repo_store_latest")
                                        .replace("{version}", tag),
                                );
                            }
                            if let Ok(url) = url::Url::parse(&result.release_url) {
                                if url.scheme() == "https"
                                    && url.host_str() == Some("github.com")
                                    && url.username().is_empty()
                                    && url.password().is_none()
                                    && url.port_or_known_default() == Some(443)
                                {
                                    ui.hyperlink_to(
                                        text("packages_repo_store_release_page"),
                                        url.as_str(),
                                    );
                                }
                            }
                        });
                        if ui
                            .add_enabled(
                                self.pending_repo_store_prepare.is_none()
                                    && self.pending_repo_store_install.is_none(),
                                egui::Button::new(text("packages_repo_store_review_install")),
                            )
                            .clicked()
                        {
                            requested_repository = Some(result.full_name.clone());
                        }
                    });
                    ui.add_space(8.0);
                }
            });
            if let Some(repository) = requested_repository {
                self.prepare_repo_store_install(repository);
            }
        }

        let Some(plan) = self.repo_store_candidate.clone() else {
            return;
        };
        let installation_busy = self.sparkle_update_busy();
        let format_label = repo_store_format_label(&plan.asset_name, language);
        let was_review_open = self.repo_store_review_open;
        let mut confirm = false;
        let mut close = false;
        egui::Window::new(text("packages_repo_store_confirm_title"))
            .open(&mut self.repo_store_review_open)
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                ui.label(
                    text("packages_repo_store_confirm_prompt")
                        .replace("{repository}", &plan.repository)
                        .replace("{tag}", &plan.release_tag),
                );
                ui.label(
                    text("packages_repo_store_asset")
                        .replace("{asset}", &plan.asset_name),
                );
                ui.label(
                    text("packages_repo_store_asset_details")
                        .replace("{format}", &format_label)
                        .replace("{size}", &format_repo_size(plan.size)),
                );
                ui.label(text("packages_repo_store_confirm_warning"));
                ui.horizontal(|ui| {
                    if ui.button(text("cancel")).clicked() {
                        close = true;
                    }
                    if ui
                        .add_enabled(
                            self.pending_repo_store_install.is_none() && !installation_busy,
                            egui::Button::new(text("packages_repo_store_install")),
                        )
                        .clicked()
                    {
                        confirm = true;
                    }
                });
            });
        if close {
            self.repo_store_review_open = false;
            self.repo_store_candidate = None;
        }
        if was_review_open && !self.repo_store_review_open && !confirm {
            self.repo_store_candidate = None;
        }
        if confirm {
            self.repo_store_review_open = false;
            self.start_repo_store_install();
        }
    }

    fn show_app_store(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        if let Some(operation) = &self.running_mas_operation {
            loading(
                ui,
                &text("packages_store_action_running")
                    .replace("{action}", mas_action_label(operation.action, language))
                    .replace("{name}", &operation.name),
            );
        }
        if let Some(result) = &self.mas_notice {
            match result {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(message) => {
                    ui.colored_label(app_material::error(), message);
                }
            }
        }
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut self.app_store_tab,
                PackageTab::Installed,
                text("packages_installed"),
            );
            ui.selectable_value(
                &mut self.app_store_tab,
                PackageTab::Search,
                text("packages_search_catalog"),
            );
        });
        ui.add_space(10.0);
        if self.app_store_tab == PackageTab::Installed {
            self.show_mas_installed(ui);
            return;
        }
        ui.heading(text("packages_store_catalog"));
        ui.small(text("packages_store_catalog_note"));
        let previous_region = self.preferences.app_store_region;
        ui.horizontal(|ui| {
            ui.label(text("packages_store_region"));
            ui.add_enabled_ui(self.pending_app_store.is_none(), |ui| {
                egui::ComboBox::from_id_salt("app_store_storefront_region")
                    .selected_text(text(self.preferences.app_store_region.label_key()))
                    .show_ui(ui, |ui| {
                        for region in crate::user_preferences::AppStoreRegion::ALL {
                            ui.selectable_value(
                                &mut self.preferences.app_store_region,
                                region,
                                text(region.label_key()),
                            );
                        }
                    });
            });
        });
        ui.small(text("packages_store_region_description"));
        if previous_region != self.preferences.app_store_region {
            self.app_store_results.clear();
            self.app_store_searched = false;
            self.app_store_error = None;
            self.preferences_error = self.preferences.save().err();
            if let Some(error) = self.preferences_error.as_deref() {
                self.record_preferences_save_error(error);
            }
        }
        let mas_available = platform::mas_executable().is_some();
        if !mas_available {
            ui.small(text("packages_store_mas_required"));
        }
        ui.horizontal(|ui| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.app_store_query)
                    .hint_text(text("packages_store_search_hint")),
            );
            let submit = ui
                .add_enabled(
                    self.pending_app_store.is_none(),
                    egui::Button::new(text("packages_search")),
                )
                .clicked()
                || (response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)));
            if submit {
                self.search_app_store();
            }
        });
        if let Some(error) = &self.app_store_error {
            ui.colored_label(app_material::error(), error);
        }
        if self.pending_app_store.is_some() {
            loading(ui, text("packages_store_searching"));
            return;
        }
        if self.app_store_results.is_empty() {
            ui.label(
                if self.app_store_searched && self.app_store_error.is_none() {
                    text("packages_store_no_results")
                } else {
                    text("packages_store_search_prompt")
                },
            );
            return;
        }
        ui.label(
            text("packages_results_count")
                .replace("{count}", &self.app_store_results.len().to_string()),
        );
        ui.add_space(8.0);
        let mut requested_operation = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for result in &self.app_store_results {
                material_card(ui, self.theme, |ui| {
                    ui.strong(&result.name);
                    ui.small(text("packages_store_id").replace("{id}", &result.id.to_string()));
                    if !result.version.is_empty() {
                        ui.label(text("packages_version").replace("{version}", &result.version));
                    }
                    if !result.developer.is_empty() {
                        ui.small(&result.developer);
                    }
                    let (action, label) = if result.is_free {
                        (MasAction::Get, text("packages_store_get_free"))
                    } else {
                        (MasAction::Install, text("packages_store_install_obtained"))
                    };
                    if ui
                        .add_enabled(
                            mas_available
                                && self.pending_mas.is_none()
                                && self.pending_mas_operation.is_none(),
                            egui::Button::new(label),
                        )
                        .clicked()
                    {
                        requested_operation =
                            MasOperation::new(result.id, &result.name, action).ok();
                    }
                });
                ui.add_space(8.0);
            }
        });
        if let Some(operation) = requested_operation {
            self.confirm_mas_operation = Some(operation);
        }
    }

    fn show_mas_installed(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        if !self.mas_loaded {
            self.refresh_mas();
        }
        ui.horizontal(|ui| {
            ui.heading(text("packages_store_installed_title"));
            if ui
                .add_enabled(
                    self.pending_mas.is_none() && self.pending_mas_operation.is_none(),
                    egui::Button::new(text("refresh")),
                )
                .clicked()
            {
                self.refresh_mas();
            }
        });
        if let Some(error) = &self.mas_error {
            ui.colored_label(app_material::error(), error);
        }
        if self.pending_mas_operation.is_some() {
            loading(ui, text("packages_store_changing"));
            return;
        }
        if self.pending_mas.is_some() {
            loading(ui, text("packages_store_loading"));
            return;
        }
        let Some(inventory) = &self.mas_inventory else {
            return;
        };
        if let Some(error) = &inventory.update_error {
            ui.colored_label(app_material::warning(), error);
        }
        ui.label(
            text("packages_store_installed_summary")
                .replace("{installed}", &inventory.apps.len().to_string())
                .replace(
                    "{updates}",
                    &inventory.apps.iter().filter(|app| app.outdated).count().to_string(),
                ),
        );
        ui.add_space(8.0);
        let mut requested_operation = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for app in &inventory.apps {
                material_card(ui, self.theme, |ui| {
                    ui.strong(&app.name);
                    ui.small(
                        text("packages_store_app_version")
                            .replace("{id}", &app.id.to_string())
                            .replace("{version}", &app.version),
                    );
                    if app.outdated {
                        ui.colored_label(app_material::warning(), text("packages_updates_available"));
                    }
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                app.outdated
                                    && inventory.update_error.is_none()
                                    && self.pending_mas.is_none()
                                    && self.pending_mas_operation.is_none(),
                                egui::Button::new(text("action_update")),
                            )
                            .clicked()
                        {
                            requested_operation =
                                MasOperation::new(app.id, &app.name, MasAction::Update).ok();
                        }
                        if ui
                            .add_enabled(
                                self.pending_mas.is_none() && self.pending_mas_operation.is_none(),
                                egui::Button::new(text("action_uninstall")),
                            )
                            .clicked()
                        {
                            requested_operation =
                                MasOperation::new(app.id, &app.name, MasAction::Uninstall).ok();
                        }
                    });
                });
                ui.add_space(8.0);
            }
        });
        if let Some(operation) = requested_operation {
            self.confirm_mas_operation = Some(operation);
        }
    }

    pub(super) fn show_mas_confirmation(&mut self, context: &egui::Context) {
        let Some(operation) = self.confirm_mas_operation.clone() else {
            return;
        };
        let mut open = true;
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        egui::Window::new(text("packages_store_confirm_title"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                ui.label(
                    text("packages_store_confirm_prompt")
                        .replace("{action}", mas_action_label(operation.action, language))
                        .replace("{name}", &operation.name)
                        .replace("{id}", &operation.id.to_string()),
                );
                ui.label(text("packages_store_authorization_note"));
                if operation.action == MasAction::Install {
                    ui.label(text("packages_store_install_note"));
                }
                ui.horizontal(|ui| {
                    if ui.button(text("cancel")).clicked() {
                        self.confirm_mas_operation = None;
                    }
                    if ui.add_enabled(
                        self.pending_mas.is_none() && self.pending_mas_operation.is_none(),
                        egui::Button::new(
                            text("packages_store_confirm_action")
                                .replace("{action}", mas_action_label(operation.action, language)),
                        ),
                    ).clicked() {
                        self.start_mas_operation(operation.clone());
                        self.confirm_mas_operation = None;
                    }
                });
            });
        if !open {
            self.confirm_mas_operation = None;
        }
    }

    fn show_linux_packages(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        if let Some(operation) = &self.running_linux_operation {
            loading(ui, &linux_operation_summary(operation, language));
        }
        if let Some(result) = &self.linux_operation_notice {
            match result {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(message) => {
                    ui.colored_label(app_material::error(), message);
                }
            }
        }
        if platform::pkexec_executable().is_none() {
            ui.small(text("packages_linux_pkexec_required"));
        }
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut self.linux_tab,
                PackageTab::Installed,
                text("packages_installed"),
            );
            ui.selectable_value(
                &mut self.linux_tab,
                PackageTab::Search,
                text("packages_search_catalog"),
            );
        });
        ui.add_space(10.0);
        match self.linux_tab {
            PackageTab::Installed => self.show_linux_installed(ui),
            PackageTab::Search => self.show_linux_search(ui),
        }
    }

    fn show_linux_installed(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        if !self.linux_loaded && self.pending_linux_operation.is_none() {
            self.refresh_linux_packages();
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.linux_filter)
                    .hint_text(text("packages_filter_installed")),
            );
            if ui
                .add_enabled(
                    self.pending_linux_packages.is_none() && self.pending_linux_operation.is_none(),
                    egui::Button::new(text("refresh")),
                )
                .clicked()
            {
                self.refresh_linux_packages();
            }
        });
        if let Some(error) = &self.linux_error {
            ui.colored_label(app_material::error(), error);
        }
        if self.pending_linux_packages.is_some() && self.linux_inventory.is_none() {
            loading(ui, text("packages_linux_loading"));
            return;
        }
        if self.pending_linux_packages.is_some() {
            loading(ui, text("packages_linux_refreshing"));
        }
        let Some(inventory) = &self.linux_inventory else {
            return;
        };
        ui.label(
            text("packages_linux_inventory_summary")
                .replace("{count}", &inventory.packages.len().to_string())
                .replace("{manager}", inventory.manager.label()),
        );
        let manager = inventory.manager;
        let can_change = platform::pkexec_executable().is_some()
            && self.pending_linux_packages.is_none()
            && self.pending_linux_operation.is_none();
        let mut requested = None;
        if manager == linux_packages::Manager::Pacman
            && ui
                .add_enabled(can_change, egui::Button::new(text("packages_linux_upgrade_all")))
                .clicked()
        {
            requested = Some(LinuxOperation::new(manager, LinuxAction::UpgradeAll, ""));
        }
        let query = self.linux_filter.trim().to_lowercase();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for package in inventory
                .packages
                .iter()
                .filter(|package| package.name.to_lowercase().contains(&query))
            {
                material_card(ui, self.theme, |ui| {
                    ui.strong(&package.name);
                    ui.small(&package.version);
                    ui.horizontal(|ui| {
                        if manager != linux_packages::Manager::Pacman
                            && ui
                                .add_enabled(can_change, egui::Button::new(text("packages_linux_upgrade")))
                                .clicked()
                        {
                            requested = Some(LinuxOperation::new(
                                manager,
                                LinuxAction::Upgrade,
                                &package.name,
                            ));
                        }
                        if ui
                            .add_enabled(can_change, egui::Button::new(text("packages_linux_remove")))
                            .clicked()
                        {
                            requested = Some(LinuxOperation::new(
                                manager,
                                LinuxAction::Remove,
                                &package.name,
                            ));
                        }
                    });
                });
                ui.add_space(8.0);
            }
        });
        if let Some(requested) = requested {
            match requested {
                Ok(operation) => self.confirm_linux_operation = Some(operation),
                Err(error) => self.linux_operation_notice = Some(Err(error)),
            }
        }
    }

    fn show_linux_search(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        ui.heading(text("packages_linux_catalog"));
        ui.horizontal(|ui| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.linux_query)
                    .hint_text(text("packages_linux_search_hint")),
            );
            let submit = ui
                .add_enabled(
                    self.pending_linux_search.is_none() && self.pending_linux_operation.is_none(),
                    egui::Button::new(text("packages_search")),
                )
                .clicked()
                || (response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)));
            if submit && self.pending_linux_operation.is_none() {
                self.search_linux_catalog();
            }
        });
        if let Some(error) = &self.linux_search_error {
            ui.colored_label(app_material::error(), error);
        }
        if self.pending_linux_search.is_some() {
            loading(ui, text("packages_linux_searching"));
            return;
        }
        if self.linux_results.is_empty() {
            ui.label(
                if self.linux_searched && self.linux_search_error.is_none() {
                    text("packages_linux_no_results")
                } else {
                    text("packages_linux_search_prompt")
                },
            );
            return;
        }
        ui.label(
            text("packages_results_count")
                .replace("{count}", &self.linux_results.len().to_string()),
        );
        ui.add_space(8.0);
        let manager = linux_packages::available_manager().map(|(manager, _)| manager);
        let can_change = manager.is_some()
            && platform::pkexec_executable().is_some()
            && self.pending_linux_search.is_none()
            && self.pending_linux_operation.is_none()
            && self.pending_linux_packages.is_none();
        let mut requested = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for result in &self.linux_results {
                material_card(ui, self.theme, |ui| {
                    ui.strong(&result.name);
                    ui.small(&result.source);
                    if !result.summary.is_empty() {
                        ui.label(&result.summary);
                    }
                    if result.installable
                        && ui
                            .add_enabled(can_change, egui::Button::new(text("action_install")))
                            .clicked()
                    {
                        if let Some(manager) = manager {
                            requested = Some(LinuxOperation::new(
                                manager,
                                LinuxAction::Install,
                                &result.name,
                            ));
                        }
                    }
                });
                ui.add_space(8.0);
            }
        });
        if let Some(requested) = requested {
            match requested {
                Ok(operation) => self.confirm_linux_operation = Some(operation),
                Err(error) => self.linux_operation_notice = Some(Err(error)),
            }
        }
    }

    pub(super) fn show_linux_confirmation(&mut self, context: &egui::Context) {
        let Some(operation) = self.confirm_linux_operation.clone() else {
            return;
        };
        let mut confirm = false;
        let mut cancel = false;
        let mut open = true;
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        egui::Window::new(text("packages_linux_confirm_title")).collapsible(false).resizable(false).open(&mut open).show(context, |ui| {
            ui.label(linux_operation_summary(&operation, language));
            ui.label(text("packages_linux_confirm_description"));
            ui.horizontal(|ui| {
                cancel = ui.button(text("cancel")).clicked();
                confirm = ui.add_enabled(self.pending_linux_operation.is_none(), egui::Button::new(text("packages_linux_authorize_run"))).clicked();
            });
        });
        if cancel || !open {
            self.confirm_linux_operation = None;
        }
        if confirm {
            self.confirm_linux_operation = None;
            self.running_linux_operation = Some(operation.clone());
            self.linux_operation_notice = None;
            let (sender, receiver) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = sender.send(operation.execute());
            });
            self.pending_linux_operation = Some(receiver);
        }
    }

    pub(super) fn poll_linux_operation(&mut self, context: &egui::Context) {
        let Some(receiver) = &self.pending_linux_operation else {
            return;
        };
        match receiver.try_recv() {
            Ok(result) => {
                self.linux_operation_notice = Some(result);
                self.running_linux_operation = None;
                self.pending_linux_operation = None;
                self.refresh_linux_packages();
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.linux_operation_notice = Some(Err(
                    crate::language::text(self.preferences.language, "packages_linux_operation_stopped")
                        .to_owned(),
                ));
                self.running_linux_operation = None;
                self.pending_linux_operation = None;
                self.refresh_linux_packages();
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                context.request_repaint_after(std::time::Duration::from_millis(100))
            }
        }
    }

    fn show_windows_packages(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        let updater_busy = self
            .windows_software_updater_panel
            .as_ref()
            .is_some_and(crate::software_updater::SoftwareUpdaterPanel::is_busy);
        let other_windows_operation_busy =
            (self.security_operation_running() && !self.windows_package_operations_busy())
                || updater_busy;
        ui.heading(text("packages_windows_title"));
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut self.windows_package_view,
                crate::WindowsPackageView::PackageManager,
                text("packages_windows_manager_tab"),
            );
            ui.selectable_value(
                &mut self.windows_package_view,
                crate::WindowsPackageView::SoftwareUpdates,
                text("software_updater_title"),
            );
        });
        if self.windows_package_view == crate::WindowsPackageView::SoftwareUpdates {
            let default_manager = self.engine_settings_operations.software_default();
            let other_operations_busy = (self.security_operation_running()
                && !self.windows_package_operations_busy())
                || self.windows_package_manager_operations_busy()
                || self.windows_software_update_history_receiver.is_some();
            if let Some(panel) = self.windows_software_updater_panel.as_mut() {
                panel.set_default_manager(default_manager);
                panel.show(ui, self.theme, language, other_operations_busy);
            } else {
                ui.colored_label(app_material::error(), text("software_updater_unavailable"));
            }
            if let Some(error) = &self.windows_software_update_history_error {
                let message = if error.is_empty() {
                    text("software_updater_history_stopped").to_owned()
                } else {
                    text("software_updater_history_failed").replace("{error}", error)
                };
                ui.colored_label(
                    app_material::error(),
                    message,
                );
            }
            return;
        }
        ui.small(text("packages_windows_description"));
        if other_windows_operation_busy {
            loading(ui, text("packages_windows_waiting"));
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.windows_filter)
                    .hint_text(text("packages_filter_scanned")),
            );
            if ui
                .add_enabled(
                    !other_windows_operation_busy
                        && self.pending_windows_updates.is_none()
                        && self.pending_windows_update.is_none()
                        && self.confirm_windows_package_action.is_none()
                        && self.confirm_windows_update.is_none(),
                    egui::Button::new(text("packages_windows_scan")),
                )
                .clicked()
            {
                self.confirm_windows_scan = true;
            }
        });
        if !self.windows_updates_loaded {
            ui.label(text("packages_windows_scan_prompt"));
        }
        if let Some(error) = &self.windows_updates_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(item) = &self.running_windows_update {
            loading(
                ui,
                &text("packages_windows_updating").replace("{id}", &item.id),
            );
        }
        if let Some((action, item)) = &self.running_windows_package_action {
            loading(
                ui,
                &text("packages_windows_action_running")
                    .replace("{action}", windows_package_action_label(*action, language))
                    .replace("{id}", &item.id)
                    .replace("{source}", &item.source),
            );
        }
        if let Some(result) = &self.windows_update_notice {
            match result {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(message) => {
                    ui.colored_label(app_material::error(), message);
                }
            }
        }
        if self.pending_windows_updates.is_some() && self.windows_updates.is_none() {
            loading(ui, text("packages_windows_scanning"));
            return;
        }
        if self.pending_windows_updates.is_some() {
            loading(ui, text("packages_windows_refreshing"));
        }
        let Some(report) = &self.windows_updates else {
            return;
        };
        for manager in &report.managers {
            if let Some(error) = &manager.error {
                ui.colored_label(
                    app_material::warning(),
                    format!("{} · {error}", manager.name.label()),
                );
            } else if !manager.available {
                ui.colored_label(
                    app_material::text_secondary(),
                    text("packages_windows_manager_unavailable")
                        .replace("{manager}", manager.name.label()),
                );
            } else {
                ui.small(
                    text("packages_windows_outdated")
                        .replace("{manager}", manager.name.label())
                        .replace("{count}", &manager.outdated_count.to_string()),
                );
            }
        }
        ui.label(
            text("packages_windows_counts")
                .replace("{updates}", &report.apps.len().to_string())
                .replace("{current}", &report.up_to_date.len().to_string()),
        );
        let manager_options = self.engine_settings_operations.software_order();
        if !manager_options.contains(&self.windows_install_manager) {
            if let Some(manager) = manager_options.first() {
                self.windows_install_manager = *manager;
            }
        }
        material_card(ui, self.theme, |ui| {
            ui.strong(text("packages_windows_install_exact_title"));
            ui.small(text("packages_windows_install_exact_description"));
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("windows_package_install_manager")
                    .selected_text(self.windows_install_manager.label())
                    .show_ui(ui, |ui| {
                        for manager in &manager_options {
                            ui.selectable_value(
                                &mut self.windows_install_manager,
                                *manager,
                                manager.label(),
                            );
                        }
                    });
                ui.add(
                    egui::TextEdit::singleline(&mut self.windows_install_id)
                        .hint_text(text("packages_exact_id_hint")),
                );
                let manager_available = report
                    .managers
                    .iter()
                    .any(|status| status.name == self.windows_install_manager && status.available);
                let id_valid = app_core::kudu_software_updater::validate_software_update_id(
                    &self.windows_install_id,
                    self.windows_install_manager.as_str(),
                );
                let already_installed = report
                    .apps
                    .iter()
                    .any(|package| {
                        package.id.eq_ignore_ascii_case(self.windows_install_id.trim())
                            && package.source == self.windows_install_manager.as_str()
                    })
                    || report.up_to_date.iter().any(|package| {
                        package.id.eq_ignore_ascii_case(self.windows_install_id.trim())
                            && package.source == self.windows_install_manager.as_str()
                    });
                if ui
                    .add_enabled(
                        manager_available
                            && id_valid
                            && !already_installed
                            && self.pending_windows_updates.is_none()
                            && self.pending_windows_update.is_none()
                            && self.pending_windows_package_action.is_none()
                            && self.confirm_windows_package_action.is_none()
                            && !other_windows_operation_busy,
                        egui::Button::new(text("action_install")),
                    )
                    .clicked()
                {
                    self.confirm_windows_package_action = Some((
                        windows_updates::PackageAction::Install,
                        SoftwareUpdateRequestItem {
                            id: self.windows_install_id.trim().to_owned(),
                            source: self.windows_install_manager.as_str().to_owned(),
                        },
                    ));
                }
                if already_installed {
                    ui.small(text("packages_windows_id_already_installed"));
                }
            });
            if !manager_options.is_empty()
                && !report
                    .managers
                    .iter()
                    .any(|status| status.name == self.windows_install_manager && status.available)
            {
                ui.small(text("packages_windows_scan_manager_first"));
            }
        });
        let query = self.windows_filter.trim().to_lowercase();
        let mut requested_update = None;
        let mut requested_package_action = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            if !report.apps.is_empty() {
                ui.heading(text("packages_updates_available"));
                for package in report
                    .apps
                    .iter()
                    .filter(|package| {
                        package.name.to_lowercase().contains(&query)
                            || package.id.to_lowercase().contains(&query)
                    })
                    .take(500)
                {
                    material_card(ui, self.theme, |ui| {
                        ui.strong(&package.name);
                        ui.small(format!(
                            "{} · {} → {}",
                            package.id, package.current_version, package.available_version
                        ));
                        let supported_source = matches!(
                            package.source.as_str(),
                            "winget" | "msstore" | "choco" | "scoop" | "npm"
                        ) && app_core::kudu_software_updater::validate_software_update_id(
                            &package.id,
                            &package.source,
                        );
                        if !supported_source {
                            ui.small(text("packages_windows_unsafe_source"));
                        }
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    self.pending_windows_updates.is_none()
                                        && self.pending_windows_update.is_none()
                                        && self.pending_windows_package_action.is_none()
                                        && self.confirm_windows_package_action.is_none()
                                        && self.confirm_windows_update.is_none()
                                        && !other_windows_operation_busy
                                        && supported_source,
                                    egui::Button::new(text("action_update")),
                                )
                                .clicked()
                            {
                                requested_update = Some(SoftwareUpdateRequestItem {
                                    id: package.id.clone(),
                                    source: package.source.clone(),
                                });
                            }
                            if ui
                                .add_enabled(
                                    self.pending_windows_updates.is_none()
                                        && self.pending_windows_update.is_none()
                                        && self.pending_windows_package_action.is_none()
                                        && self.confirm_windows_package_action.is_none()
                                        && self.confirm_windows_update.is_none()
                                        && !other_windows_operation_busy
                                        && supported_source,
                                    egui::Button::new(text("action_uninstall")),
                                )
                                .clicked()
                            {
                                requested_package_action = Some((
                                    windows_updates::PackageAction::Uninstall,
                                    SoftwareUpdateRequestItem {
                                        id: package.id.clone(),
                                        source: package.source.clone(),
                                    },
                                ));
                            }
                        });
                    });
                    ui.add_space(8.0);
                }
            }
            if !report.up_to_date.is_empty() {
                ui.heading(text("packages_installed"));
                for package in report
                    .up_to_date
                    .iter()
                    .filter(|package| {
                        package.name.to_lowercase().contains(&query)
                            || package.id.to_lowercase().contains(&query)
                    })
                    .take(500)
                {
                    material_card(ui, self.theme, |ui| {
                        ui.strong(&package.name);
                        ui.small(format!("{} · {}", package.id, package.version));
                        let supported_source = matches!(
                            package.source.as_str(),
                            "winget" | "msstore" | "choco" | "scoop" | "npm"
                        ) && app_core::kudu_software_updater::validate_software_update_id(
                            &package.id,
                            &package.source,
                        );
                        if ui
                            .add_enabled(
                                self.pending_windows_updates.is_none()
                                    && self.pending_windows_update.is_none()
                                    && self.pending_windows_package_action.is_none()
                                    && self.confirm_windows_package_action.is_none()
                                    && self.confirm_windows_update.is_none()
                                    && !other_windows_operation_busy
                                    && supported_source,
                                egui::Button::new(text("action_uninstall")),
                            )
                            .clicked()
                        {
                            requested_package_action = Some((
                                windows_updates::PackageAction::Uninstall,
                                SoftwareUpdateRequestItem {
                                    id: package.id.clone(),
                                    source: package.source.clone(),
                                },
                            ));
                        }
                    });
                    ui.add_space(8.0);
                }
            }
        });
        if let Some(item) = requested_update {
            self.confirm_windows_update = Some(item);
        }
        if let Some(action) = requested_package_action {
            self.confirm_windows_package_action = Some(action);
        }
    }

    pub(super) fn show_windows_scan_confirmation(&mut self, context: &egui::Context) {
        if !self.confirm_windows_scan {
            return;
        }
        let other_windows_operation_busy =
            self.security_operation_running() && !self.windows_package_operations_busy();
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        let mut open = true;
        egui::Window::new(text("packages_windows_confirm_scan_title"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                ui.label(text("packages_windows_confirm_scan_description"));
                ui.horizontal(|ui| {
                    if ui.button(text("cancel")).clicked() {
                        self.confirm_windows_scan = false;
                    }
                    if ui
                        .add_enabled(
                            self.pending_windows_updates.is_none()
                                && self.pending_windows_update.is_none()
                                && self.confirm_windows_package_action.is_none()
                                && self.confirm_windows_update.is_none()
                                && !other_windows_operation_busy,
                            egui::Button::new(text("packages_windows_scan")),
                        )
                        .clicked()
                    {
                        self.refresh_windows_updates();
                        self.confirm_windows_scan = false;
                    }
                });
            });
        if !open {
            self.confirm_windows_scan = false;
        }
    }

    pub(super) fn show_windows_update_confirmation(&mut self, context: &egui::Context) {
        let Some(item) = self.confirm_windows_update.clone() else {
            return;
        };
        let other_windows_operation_busy =
            self.security_operation_running() && !self.windows_package_operations_busy();
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        let mut open = true;
        egui::Window::new(text("packages_windows_confirm_update_title"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                ui.label(
                    text("packages_windows_confirm_update_prompt")
                        .replace("{id}", &item.id)
                        .replace("{source}", &item.source),
                );
                ui.label(text("packages_windows_confirm_update_description"));
                ui.horizontal(|ui| {
                    if ui.button(text("cancel")).clicked() {
                        self.confirm_windows_update = None;
                    }
                    if ui
                        .add_enabled(
                            self.pending_windows_updates.is_none()
                                && self.pending_windows_update.is_none()
                                && self.confirm_windows_package_action.is_none()
                                && !other_windows_operation_busy,
                            egui::Button::new(text("packages_windows_accept_update")),
                        )
                        .clicked()
                    {
                        self.start_windows_update(item.clone());
                        self.confirm_windows_update = None;
                    }
                });
            });
        if !open {
            self.confirm_windows_update = None;
        }
    }

    pub(super) fn show_windows_package_action_confirmation(&mut self, context: &egui::Context) {
        let Some((action, item)) = self.confirm_windows_package_action.clone() else {
            return;
        };
        let other_windows_operation_busy =
            self.security_operation_running() && !self.windows_package_operations_busy();
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        let mut open = true;
        egui::Window::new(text("packages_windows_confirm_action_title"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                ui.label(
                    text("packages_windows_confirm_action_prompt")
                        .replace("{action}", windows_package_action_label(action, language))
                        .replace("{id}", &item.id)
                        .replace("{source}", &item.source),
                );
                ui.label(text("packages_windows_confirm_action_description"));
                if action == windows_updates::PackageAction::Uninstall {
                    ui.small(text("packages_windows_uninstall_recheck"));
                }
                ui.horizontal(|ui| {
                    if ui.button(text("cancel")).clicked() {
                        self.confirm_windows_package_action = None;
                    }
                    if ui
                        .add_enabled(
                            self.pending_windows_updates.is_none()
                                && self.pending_windows_update.is_none()
                                && self.pending_windows_package_action.is_none()
                                && self.confirm_windows_update.is_none()
                                && !other_windows_operation_busy,
                            egui::Button::new(match action {
                                windows_updates::PackageAction::Install => {
                                    text("packages_windows_accept_install")
                                }
                                windows_updates::PackageAction::Uninstall => {
                                    text("packages_windows_accept_uninstall")
                                }
                            }),
                        )
                        .clicked()
                    {
                        self.confirm_windows_package_action = None;
                        self.start_windows_package_action(action, item.clone());
                    }
                });
            });
        if !open {
            self.confirm_windows_package_action = None;
        }
    }

    fn show_macports(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        ui.heading(text("packages_macports_title"));
        if let Some(notice) = self.install_queue_notice.as_deref() {
            ui.small(notice);
        }
        if let Some(error) = self.install_queue_error.as_deref() {
            ui.colored_label(app_material::error(), error);
        }
        #[cfg(target_os = "macos")]
        self.macports_credentials_panel
            .show(ui, self.theme, language);
        if platform::macports_executable().is_none() {
            ui.label(text("packages_macports_unavailable"));
            return;
        }
        if ui
            .add_enabled(
                self.pending_ports.is_none()
                    && self.pending_operation.is_none()
                    && self.pending_port_batch.is_none()
                    && self.pending_port_selfupdate.is_none()
                    && self.pending_port_source_apply.is_none(),
                egui::Button::new(text("packages_macports_self_update")),
            )
            .clicked()
        {
            self.confirm_port_selfupdate = true;
        }
        if self.pending_port_selfupdate.is_some() {
            loading(ui, text("packages_macports_updating"));
        }
        ui.horizontal(|ui| {
            if ui
                .selectable_label(
                    !self.show_port_source && self.package_tab == PackageTab::Installed,
                    text("packages_installed"),
                )
                .clicked()
            {
                self.package_tab = PackageTab::Installed;
                self.show_port_source = false;
            }
            if ui
                .selectable_label(
                    !self.show_port_source && self.package_tab == PackageTab::Search,
                    text("packages_search_catalog"),
                )
                .clicked()
            {
                self.package_tab = PackageTab::Search;
                self.show_port_source = false;
            }
            if ui
                .selectable_label(self.show_port_source, text("packages_source_tab"))
                .clicked()
            {
                self.show_port_source = true;
            }
        });
        ui.add_space(10.0);
        if let Some(operation) = &self.running_operation {
            loading(
                ui,
                &text("packages_port_action_running")
                    .replace("{action}", port_action_label(operation.action, language))
                    .replace("{name}", &operation.name),
            );
        }
        if self.running_install_queue {
            loading(ui, text("packages_macports_installing_queue"));
        }
        if let Some(plan) = &self.running_port_batch {
            loading(
                ui,
                &text("packages_macports_upgrading_batch")
                    .replace("{count}", &plan.updates.len().to_string()),
            );
        }
        if let Some(result) = &self.operation_notice {
            match result {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(message) => {
                    ui.colored_label(app_material::error(), message);
                }
            }
        }
        if !self.install_queue.is_empty() {
            material_card(ui, self.theme, |ui| {
                ui.strong(
                    text("packages_macports_queue_header")
                        .replace("{count}", &self.install_queue.len().to_string()),
                );
                if self.install_queue.len() > crate::macports::MAX_INSTALL_QUEUE_ITEMS {
                    ui.colored_label(
                        app_material::warning(),
                        text("packages_macports_queue_limit_warning").replace(
                            "{limit}",
                            &crate::macports::MAX_INSTALL_QUEUE_ITEMS.to_string(),
                        ),
                    );
                }
                let mut remove = None;
                egui::ScrollArea::vertical()
                    .max_height(100.0)
                    .show(ui, |ui| {
                        for name in &self.install_queue {
                            ui.horizontal(|ui| {
                                ui.monospace(name);
                                if ui
                                    .add_enabled(
                                        self.pending_operation.is_none()
                                            && !self.running_install_queue,
                                        egui::Button::new(text("action_remove")),
                                    )
                                    .clicked()
                                {
                                    remove = Some(name.clone());
                                }
                            });
                        }
                    });
                if let Some(name) = remove {
                    self.install_queue.retain(|queued| queued != &name);
                    self.persist_macports_install_queue();
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            self.pending_operation.is_none() && !self.running_install_queue,
                            egui::Button::new(text("packages_macports_clear_queue")),
                        )
                        .clicked()
                    {
                        self.install_queue.clear();
                        self.persist_macports_install_queue();
                    }
                    if ui
                        .add_enabled(
                            self.pending_operation.is_none()
                                && !self.running_install_queue
                                && self.pending_ports.is_none()
                                && self.pending_port_batch.is_none()
                                && self.pending_port_selfupdate.is_none()
                                && self.pending_port_source_apply.is_none()
                                && !self.install_queue.is_empty()
                                && self.install_queue.len()
                                    <= crate::macports::MAX_INSTALL_QUEUE_ITEMS,
                            egui::Button::new(text("packages_macports_install_queued")),
                        )
                        .clicked()
                    {
                        self.confirm_install_queue = true;
                    }
                });
            });
            ui.add_space(10.0);
        }
        if self.show_port_source {
            self.show_port_source_settings(ui);
        } else {
            match self.package_tab {
                PackageTab::Installed => self.show_installed_ports(ui),
                PackageTab::Search => self.show_port_search(ui),
            }
        }
    }

    fn show_port_source_settings(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        if !self.port_source_loaded {
            self.load_port_source();
        }
        ui.horizontal(|ui| {
            ui.heading(text("packages_macports_source_title"));
            if ui
                .add_enabled(
                    self.pending_port_source.is_none() && self.pending_port_source_apply.is_none(),
                    egui::Button::new(text("packages_macports_reload")),
                )
                .clicked()
            {
                self.load_port_source();
            }
        });
        if self.pending_port_source.is_some() {
            loading(ui, text("packages_macports_reading_source"));
            return;
        }
        if self.pending_port_source_apply.is_some() {
            loading(ui, text("packages_macports_changing_source"));
            return;
        }
        if let Some(error) = &self.port_source_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(result) = &self.port_source_notice {
            match result {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(message) => {
                    ui.colored_label(app_material::error(), message);
                }
            }
        }
        let Some(source) = &self.port_source else {
            return;
        };
        material_card(ui, self.theme, |ui| {
            ui.strong(text("packages_macports_current_source"));
            ui.monospace(&source.current);
        });
        ui.add_space(8.0);
        if ui
            .add(
                egui::TextEdit::singleline(&mut self.port_source_input)
                    .hint_text(text("packages_macports_source_hint")),
            )
            .changed()
        {
            self.port_source_preview = None;
        }
        if ui
            .add_enabled(
                self.pending_port_source.is_none()
                    && self.pending_port_source_apply.is_none()
                    && !self.port_source_input.is_empty(),
                egui::Button::new(text("packages_macports_preview_source")),
            )
            .clicked()
        {
            self.preview_port_source();
        }
        if let Some(preview) = &self.port_source_preview {
            material_card(ui, self.theme, |ui| {
                ui.strong(text("packages_macports_proposed_source"));
                ui.small(format!("{} → {}", preview.previous, preview.proposed));
                ui.small(text("packages_macports_preserve_source_lines"));
            });
            if ui
                .add_enabled(
                    self.pending_port_source.is_none()
                        && self.pending_port_source_apply.is_none()
                        && self.pending_ports.is_none()
                        && self.pending_operation.is_none()
                        && self.pending_port_batch.is_none()
                        && self.pending_port_selfupdate.is_none(),
                    egui::Button::new(text("packages_macports_apply_source")),
                )
                .clicked()
            {
                self.confirm_port_source_apply = true;
            }
        }
    }

    fn show_homebrew(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        ui.heading(text("packages_homebrew_title"));
        if self.pending_brew_prepare.is_some() {
            loading(ui, text("packages_homebrew_preparing_runtime"));
            return;
        }
        if platform::homebrew_executable().is_none() {
            ui.label(text("packages_homebrew_unavailable"));
            ui.small(text("packages_homebrew_prepare_runtime_help"));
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
            #[cfg(target_os = "macos")]
            if ui
                .add_enabled(
                    self.pending_brew_prepare.is_none(),
                    egui::Button::new(text("packages_homebrew_prepare_runtime")),
                )
                .clicked()
            {
                self.prepare_brew();
            }
            return;
        }
        if !self.brew_loaded {
            self.refresh_brew();
        }
        if ui
            .add_enabled(
                self.pending_brew.is_none()
                    && self.pending_brew_operation.is_none()
                    && self.pending_brew_uninstall.is_none()
                    && !self.homebrew_cask_update_busy()
                    && self.pending_brew_batch.is_none()
                    && self.pending_brew_search.is_none()
                    && self.pending_brew_update.is_none(),
                egui::Button::new(text("packages_homebrew_update_metadata")),
            )
            .clicked()
        {
            self.confirm_brew_update = true;
        }
        if self.pending_brew_update.is_some() {
            loading(ui, text("packages_homebrew_updating_metadata"));
        }
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut self.brew_tab,
                PackageTab::Installed,
                text("packages_installed"),
            );
            ui.selectable_value(
                &mut self.brew_tab,
                PackageTab::Search,
                text("packages_search_catalog"),
            );
        });
        if let Some(operation) = &self.running_brew_operation {
            loading(
                ui,
                &text("packages_homebrew_running_operation")
                    .replace("{action}", brew_action_label(operation.action, language))
                    .replace("{kind}", brew_package_kind_label(operation.kind, language))
                    .replace("{name}", &operation.name),
            );
        }
        if let Some(plan) = &self.running_brew_batch {
            loading(
                ui,
                &text("packages_homebrew_upgrading_batch")
                    .replace("{count}", &plan.len().to_string()),
            );
        }
        if let Some(plan) = &self.running_brew_uninstall {
            loading(
                ui,
                &text("packages_homebrew_uninstalling_batch")
                    .replace("{count}", &plan.len().to_string()),
            );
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
        match self.brew_tab {
            PackageTab::Installed => self.show_installed_brew(ui),
            PackageTab::Search => self.show_brew_search(ui),
        }
    }

    fn show_installed_brew(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.brew_filter)
                    .hint_text(text("packages_homebrew_filter_hint")),
            );
            if ui
                .add_enabled(
                    self.pending_brew.is_none()
                        && self.pending_brew_operation.is_none()
                        && self.pending_brew_batch.is_none()
                        && self.pending_brew_uninstall.is_none()
                        && !self.homebrew_cask_update_busy()
                        && self.pending_brew_update.is_none(),
                    egui::Button::new(text("refresh")),
                )
                .clicked()
            {
                self.refresh_brew();
            }
        });
        if let Some(error) = &self.brew_error {
            ui.colored_label(app_material::error(), error);
        }
        if self.pending_brew.is_some() && self.brew_packages.is_empty() {
            loading(ui, text("packages_homebrew_loading_inventory"));
            return;
        }
        if self.pending_brew.is_some() {
            loading(ui, text("packages_homebrew_refreshing_inventory"));
        }
        let outdated_count = self
            .brew_packages
            .iter()
            .filter(|package| package.outdated)
            .count();
        let operation_idle = self.pending_brew.is_none()
            && self.pending_brew_operation.is_none()
            && self.pending_brew_search.is_none()
            && self.pending_brew_batch.is_none()
            && self.pending_brew_uninstall.is_none()
            && !self.homebrew_cask_update_busy()
            && self.pending_brew_update.is_none();
        ui.horizontal(|ui| {
            ui.checkbox(
                &mut self.brew_remove_cask_leftovers,
                text("packages_homebrew_remove_cask_data"),
            );
            let selected_count = self.brew_selected_packages.len();
            if ui
                .add_enabled(
                    operation_idle && selected_count > 0,
                    egui::Button::new(
                        text("packages_homebrew_uninstall_selected")
                            .replace("{count}", &selected_count.to_string()),
                    ),
                )
                .clicked()
            {
                match BatchUninstall::from_packages(
                    &self.brew_packages,
                    &self.brew_selected_packages,
                    self.brew_remove_cask_leftovers,
                ) {
                    Ok(plan) => self.confirm_brew_uninstall = Some(plan),
                    Err(error) => self.brew_notice = Some(Err(error)),
                }
            }
            ui.label(
                text("packages_homebrew_inventory_summary")
                    .replace("{installed}", &self.brew_packages.len().to_string())
                    .replace("{outdated}", &outdated_count.to_string()),
            );
            if ui
                .add_enabled(
                    outdated_count > 0
                        && self.pending_brew.is_none()
                        && self.pending_brew_operation.is_none()
                        && self.pending_brew_search.is_none()
                        && self.pending_brew_uninstall.is_none()
                        && !self.homebrew_cask_update_busy()
                        && self.pending_brew_batch.is_none()
                        && self.pending_brew_update.is_none(),
                    egui::Button::new(text("packages_homebrew_upgrade_all")),
                )
                .clicked()
            {
                match BatchUpgrade::from_packages(&self.brew_packages) {
                    Ok(plan) => self.confirm_brew_batch = Some(plan),
                    Err(error) => self.brew_notice = Some(Err(error)),
                }
            }
        });
        let query = self.brew_filter.trim().to_lowercase();
        let visible_packages = self
            .brew_packages
            .iter()
            .filter(|package| package.name.to_lowercase().contains(&query))
            .cloned()
            .collect::<Vec<_>>();
        let mut requested_operation = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for package in &visible_packages {
                material_card(ui, self.theme, |ui| {
                    let key = (package.kind, package.name.clone());
                    let mut selected = self.brew_selected_packages.contains(&key);
                    if ui
                        .add_enabled(
                            operation_idle,
                            egui::Checkbox::new(&mut selected, text("packages_homebrew_select")),
                        )
                        .changed()
                    {
                        if selected {
                            self.brew_selected_packages.insert(key.clone());
                        } else {
                            self.brew_selected_packages.remove(&key);
                        }
                    }
                    ui.strong(&package.name);
                    ui.small(format!(
                        "{} · {}",
                        brew_package_kind_label(package.kind, language),
                        if package.version.is_empty() {
                            text("packages_homebrew_unknown_version")
                        } else {
                            &package.version
                        }
                    ));
                    if package.outdated {
                        ui.colored_label(
                            app_material::warning(),
                            text("packages_homebrew_update_available"),
                        );
                    }
                    ui.horizontal(|ui| {
                        for action in [BrewAction::Upgrade, BrewAction::Uninstall] {
                            if ui
                                .add_enabled(
                                    operation_idle
                                        && (action != BrewAction::Upgrade || package.outdated),
                                    egui::Button::new(brew_action_label(action, language)),
                                )
                                .clicked()
                            {
                                requested_operation =
                                    BrewOperation::new(action, package.kind, &package.name)
                                        .ok()
                                        .map(|operation| {
                                            operation.with_zap(self.brew_remove_cask_leftovers)
                                        });
                            }
                        }
                    });
                });
                ui.add_space(8.0);
            }
        });
        if let Some(operation) = requested_operation {
            self.confirm_brew_operation = Some(operation);
        }
    }

    fn show_brew_search(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        ui.horizontal(|ui| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.brew_query)
                    .hint_text(text("packages_homebrew_search_hint")),
            );
            let submit = ui
                .add_enabled(
                    self.pending_brew_search.is_none()
                        && self.pending_brew_operation.is_none()
                        && self.pending_brew_uninstall.is_none()
                        && !self.homebrew_cask_update_busy()
                        && self.pending_brew_batch.is_none()
                        && self.pending_brew_update.is_none(),
                    egui::Button::new(text("packages_search")),
                )
                .clicked()
                || (response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)));
            if submit {
                self.search_brew();
            }
        });
        if let Some(error) = &self.brew_search_error {
            ui.colored_label(app_material::error(), error);
        }
        if self.pending_brew_search.is_some() {
            loading(ui, text("packages_homebrew_searching"));
            return;
        }
        if self.brew_results.is_empty() {
            ui.label(if self.brew_searched && self.brew_search_error.is_none() {
                text("packages_homebrew_no_results")
            } else {
                text("packages_homebrew_search_prompt")
            });
            return;
        }
        ui.label(
            text("packages_results_count").replace("{count}", &self.brew_results.len().to_string()),
        );
        let mut requested_operation = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for result in &self.brew_results {
                material_card(ui, self.theme, |ui| {
                    ui.strong(&result.name);
                    ui.small(brew_package_kind_label(result.kind, language));
                    let installed = self
                        .brew_packages
                        .iter()
                        .any(|package| package.name == result.name && package.kind == result.kind);
                    if installed {
                        ui.small(text("packages_homebrew_installed_badge"));
                    }
                    if ui
                        .add_enabled(
                            self.pending_brew.is_none()
                                && self.pending_brew_operation.is_none()
                                && self.pending_brew_search.is_none()
                                && self.pending_brew_uninstall.is_none()
                                && !self.homebrew_cask_update_busy()
                                && self.pending_brew_batch.is_none()
                                && self.pending_brew_update.is_none()
                                && !installed,
                            egui::Button::new(text("action_install")),
                        )
                        .clicked()
                    {
                        requested_operation =
                            BrewOperation::new(BrewAction::Install, result.kind, &result.name).ok();
                    }
                });
                ui.add_space(8.0);
            }
        });
        if let Some(operation) = requested_operation {
            self.confirm_brew_operation = Some(operation);
        }
    }

    pub(super) fn show_brew_confirmation(&mut self, context: &egui::Context) {
        let Some(operation) = self.confirm_brew_operation.clone() else {
            return;
        };
        let mut open = true;
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        egui::Window::new(text("packages_homebrew_confirm_operation_title"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                ui.label(
                    text("packages_homebrew_confirm_operation_prompt")
                        .replace("{action}", brew_action_label(operation.action, language))
                        .replace("{kind}", brew_package_kind_label(operation.kind, language))
                        .replace("{name}", &operation.name),
                );
                ui.label(text("packages_homebrew_operation_impact"));
                if operation.zap {
                    ui.colored_label(
                        app_material::warning(),
                        text("packages_homebrew_zap_warning"),
                    );
                }
                if operation.greedy {
                    ui.label(text("packages_homebrew_greedy_warning"));
                }
                ui.horizontal(|ui| {
                    if ui.button(text("cancel")).clicked() {
                        self.confirm_brew_operation = None;
                    }
                    if ui
                        .add_enabled(
                            self.pending_brew.is_none()
                                && self.pending_brew_operation.is_none()
                                && self.pending_brew_search.is_none()
                                && self.pending_brew_uninstall.is_none()
                                && !self.homebrew_cask_update_busy()
                                && self.pending_brew_batch.is_none()
                                && self.pending_brew_update.is_none(),
                            egui::Button::new(brew_action_label(operation.action, language)),
                        )
                        .clicked()
                    {
                        self.start_brew_operation(operation.clone());
                        self.confirm_brew_operation = None;
                    }
                });
            });
        if !open {
            self.confirm_brew_operation = None;
        }
    }

    pub(super) fn show_brew_batch_confirmation(&mut self, context: &egui::Context) {
        let Some(plan) = self.confirm_brew_batch.clone() else {
            return;
        };
        let mut open = true;
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        egui::Window::new(text("packages_homebrew_confirm_batch_upgrade_title"))
            .collapsible(false)
            .resizable(true)
            .open(&mut open)
            .show(context, |ui| {
                ui.label(
                    text("packages_homebrew_confirm_batch_upgrade_prompt")
                        .replace("{count}", &plan.len().to_string()),
                );
                ui.label(text("packages_homebrew_batch_upgrade_impact"));
                egui::ScrollArea::vertical()
                    .max_height(240.0)
                    .show(ui, |ui| {
                        for name in &plan.formulae {
                            ui.label(format!("{} · {name}", text("packages_homebrew_formula")));
                        }
                        for name in &plan.casks {
                            ui.label(format!("{} · {name}", text("packages_homebrew_cask")));
                        }
                    });
                ui.horizontal(|ui| {
                    if ui.button(text("cancel")).clicked() {
                        self.confirm_brew_batch = None;
                    }
                    if ui
                        .add_enabled(
                            self.pending_brew.is_none()
                                && self.pending_brew_operation.is_none()
                                && self.pending_brew_search.is_none()
                                && self.pending_brew_uninstall.is_none()
                                && !self.homebrew_cask_update_busy()
                                && self.pending_brew_batch.is_none()
                                && self.pending_brew_update.is_none(),
                            egui::Button::new(text("packages_homebrew_upgrade_listed")),
                        )
                        .clicked()
                    {
                        self.start_brew_batch(plan.clone());
                        self.confirm_brew_batch = None;
                    }
                });
            });
        if !open {
            self.confirm_brew_batch = None;
        }
    }

    pub(super) fn show_brew_uninstall_confirmation(&mut self, context: &egui::Context) {
        let Some(plan) = self.confirm_brew_uninstall.clone() else {
            return;
        };
        let mut open = true;
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        egui::Window::new(text("packages_homebrew_confirm_batch_uninstall_title"))
            .collapsible(false)
            .resizable(true)
            .open(&mut open)
            .show(context, |ui| {
                ui.label(
                    text("packages_homebrew_confirm_batch_uninstall_prompt")
                        .replace("{count}", &plan.len().to_string()),
                );
                ui.label(text("packages_homebrew_batch_uninstall_impact"));
                if plan.zap {
                    ui.colored_label(
                        app_material::warning(),
                        text("packages_homebrew_zap_warning"),
                    );
                }
                egui::ScrollArea::vertical()
                    .max_height(240.0)
                    .show(ui, |ui| {
                        for name in &plan.formulae {
                            ui.label(format!("{} · {name}", text("packages_homebrew_formula")));
                        }
                        for name in &plan.casks {
                            ui.label(format!(
                                "{}{zap} · {name}",
                                text("packages_homebrew_cask"),
                                zap = if plan.zap { " (--zap)" } else { "" }
                            ));
                        }
                    });
                ui.horizontal(|ui| {
                    if ui.button(text("cancel")).clicked() {
                        self.confirm_brew_uninstall = None;
                    }
                    if ui
                        .add_enabled(
                            self.pending_brew.is_none()
                                && self.pending_brew_operation.is_none()
                                && self.pending_brew_search.is_none()
                                && self.pending_brew_batch.is_none()
                                && self.pending_brew_uninstall.is_none()
                                && !self.homebrew_cask_update_busy()
                                && self.pending_brew_update.is_none(),
                            egui::Button::new(text("packages_homebrew_uninstall_listed")),
                        )
                        .clicked()
                    {
                        self.start_brew_uninstall(plan.clone());
                        self.confirm_brew_uninstall = None;
                    }
                });
            });
        if !open {
            self.confirm_brew_uninstall = None;
        }
    }

    pub(super) fn show_brew_update_confirmation(&mut self, context: &egui::Context) {
        if !self.confirm_brew_update {
            return;
        }
        let mut open = true;
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        egui::Window::new(text("packages_homebrew_confirm_metadata_title"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                ui.label(text("packages_homebrew_confirm_metadata_prompt"));
                ui.label(text("packages_homebrew_confirm_metadata_description"));
                ui.horizontal(|ui| {
                    if ui.button(text("cancel")).clicked() {
                        self.confirm_brew_update = false;
                    }
                    if ui
                        .add_enabled(
                            self.pending_brew.is_none()
                                && self.pending_brew_operation.is_none()
                                && self.pending_brew_uninstall.is_none()
                                && !self.homebrew_cask_update_busy()
                                && self.pending_brew_batch.is_none()
                                && self.pending_brew_search.is_none()
                                && self.pending_brew_update.is_none(),
                            egui::Button::new(text("packages_homebrew_update_metadata")),
                        )
                        .clicked()
                    {
                        self.start_brew_update();
                        self.confirm_brew_update = false;
                    }
                });
            });
        if !open {
            self.confirm_brew_update = false;
        }
    }

    fn show_installed_ports(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        if !self.ports_loaded {
            self.refresh_ports();
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.package_search)
                    .hint_text(text("packages_macports_filter_ports")),
            );
            if ui
                .add_enabled(
                    self.pending_ports.is_none()
                        && self.pending_operation.is_none()
                        && self.pending_port_batch.is_none()
                        && self.pending_port_selfupdate.is_none()
                        && self.pending_port_source_apply.is_none(),
                    egui::Button::new(text("refresh")),
                )
                .clicked()
            {
                self.refresh_ports();
            }
        });
        if let Some(error) = &self.ports_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(error) = &self.update_error {
            ui.colored_label(app_material::warning(), error);
        }
        if self.pending_ports.is_some() && self.ports.is_empty() {
            loading(ui, text("packages_macports_loading_ports"));
            return;
        }
        if self.pending_ports.is_some() {
            loading(ui, text("packages_macports_refreshing_ports"));
        }
        let update_count = self
            .ports
            .iter()
            .filter(|port| port.update.is_some())
            .count();
        ui.label(
            text("packages_macports_inventory_summary")
                .replace("{installed}", &self.ports.len().to_string())
                .replace("{updates}", &update_count.to_string()),
        );
        if ui
            .add_enabled(
                update_count > 0
                    && self.update_error.is_none()
                    && self.pending_ports.is_none()
                    && self.pending_operation.is_none()
                    && self.pending_port_batch.is_none()
                    && self.pending_port_selfupdate.is_none()
                    && self.pending_port_source_apply.is_none(),
                egui::Button::new(text("packages_macports_upgrade_all")),
            )
            .clicked()
        {
            match PortBatchUpgrade::from_ports(&self.ports) {
                Ok(plan) => self.confirm_port_batch = Some(plan),
                Err(error) => self.operation_notice = Some(Err(error)),
            }
        }
        let query = self.package_search.to_lowercase();
        ui.add_space(8.0);
        let mut requested_operation = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for port in self
                .ports
                .iter()
                .filter(|port| port.name.to_lowercase().contains(&query))
            {
                material_card(ui, self.theme, |ui| {
                    ui.horizontal(|ui| {
                        ui.strong(&port.name);
                        if let Some(update) = &port.update {
                            ui.colored_label(
                                app_material::warning(),
                                text("packages_macports_update_available")
                                    .replace("{version}", update),
                            );
                        }
                    });
                    ui.small(format!(
                        "{}{}",
                        port.version,
                        if port.active {
                            text("packages_macports_active_suffix")
                        } else {
                            text("packages_macports_inactive_suffix")
                        }
                    ));
                    ui.horizontal(|ui| {
                        if port.update.is_some()
                            && ui
                                .add_enabled(
                                    self.pending_operation.is_none()
                                        && self.pending_ports.is_none()
                                        && self.pending_port_batch.is_none()
                                        && self.pending_port_selfupdate.is_none()
                                        && self.pending_port_source_apply.is_none(),
                                    egui::Button::new(text("packages_linux_upgrade")),
                                )
                                .clicked()
                        {
                            requested_operation =
                                PortOperation::new(PortAction::Upgrade, &port.name).ok();
                        }
                        if ui
                            .add_enabled(
                                self.pending_operation.is_none()
                                    && self.pending_ports.is_none()
                                    && self.pending_port_batch.is_none()
                                    && self.pending_port_selfupdate.is_none()
                                    && self.pending_port_source_apply.is_none(),
                                egui::Button::new(text("action_uninstall")),
                            )
                            .clicked()
                        {
                            requested_operation =
                                PortOperation::new(PortAction::Uninstall, &port.name).ok();
                        }
                    });
                });
                ui.add_space(8.0);
            }
        });
        if let Some(operation) = requested_operation {
            self.confirm_operation = Some(operation);
        }
    }

    fn show_port_search(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        ui.horizontal(|ui| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.catalog_query)
                    .hint_text(text("packages_port_search_hint")),
            );
            let submit = ui
                .add_enabled(self.pending_catalog.is_none(), egui::Button::new(text("packages_search")))
                .clicked()
                || (response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)));
            if submit {
                self.search_catalog();
            }
        });
        if let Some(error) = &self.catalog_error {
            ui.colored_label(app_material::error(), error);
        }
        if self.pending_catalog.is_some() {
            loading(ui, text("packages_macports_searching"));
            return;
        }
        if self.catalog_results.is_empty() {
            ui.label(text("packages_macports_search_prompt"));
            return;
        }
        ui.label(
            text("packages_results_count")
                .replace("{count}", &self.catalog_results.len().to_string()),
        );
        ui.add_space(8.0);
        let mut requested_operation = None;
        let mut requested_queue_name = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for result in &self.catalog_results {
                material_card(ui, self.theme, |ui| {
                    ui.strong(&result.name);
                    ui.small(format!("{} · {}", result.version, result.category));
                    if !result.summary.is_empty() {
                        ui.label(&result.summary);
                    }
                    if ui
                        .add_enabled(
                            self.pending_operation.is_none()
                                && self.pending_ports.is_none()
                                && self.pending_port_batch.is_none()
                                && self.pending_port_selfupdate.is_none()
                                && self.pending_port_source_apply.is_none(),
                            egui::Button::new(text("action_install")),
                        )
                        .clicked()
                    {
                        requested_operation =
                            PortOperation::new(PortAction::Install, &result.name).ok();
                    }
                    let queued = self.install_queue.contains(&result.name);
                    let installed = self.ports.iter().any(|port| port.name == result.name);
                    if ui
                        .add_enabled(
                            !queued
                                && !installed
                                && PortOperation::new(PortAction::Install, &result.name).is_ok()
                                && self.install_queue.len()
                                    < crate::macports::MAX_INSTALL_QUEUE_ITEMS
                                && self.pending_operation.is_none()
                                && !self.running_install_queue,
                            egui::Button::new(if queued {
                                text("packages_macports_queued")
                            } else {
                                text("packages_macports_add_to_queue")
                            }),
                        )
                        .clicked()
                    {
                        requested_queue_name = Some(result.name.clone());
                    }
                });
                ui.add_space(8.0);
            }
        });
        if let Some(operation) = requested_operation {
            self.confirm_operation = Some(operation);
        }
        if let Some(name) = requested_queue_name {
            if PortOperation::new(PortAction::Install, &name).is_ok()
                && !self.install_queue.contains(&name)
            {
                self.install_queue.push(name);
                self.persist_macports_install_queue();
            }
        }
    }

    pub(super) fn show_port_install_queue_confirmation(&mut self, context: &egui::Context) {
        if !self.confirm_install_queue {
            return;
        }
        if self.install_queue.is_empty() {
            self.confirm_install_queue = false;
            return;
        }
        let mut open = true;
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        egui::Window::new(text("packages_macports_confirm_queue_title"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                ui.label(
                    text("packages_macports_confirm_queue_prompt")
                        .replace("{count}", &self.install_queue.len().to_string()),
                );
                ui.label(self.install_queue.join(", "));
                ui.label(text("packages_macports_authorization_note"));
                if self.install_queue.len() > crate::macports::MAX_INSTALL_QUEUE_ITEMS {
                    ui.colored_label(
                        app_material::warning(),
                        text("packages_macports_queue_limit_warning").replace(
                            "{limit}",
                            &crate::macports::MAX_INSTALL_QUEUE_ITEMS.to_string(),
                        ),
                    );
                }
                ui.horizontal(|ui| {
                    if ui.button(text("cancel")).clicked() {
                        self.confirm_install_queue = false;
                    }
                    if ui
                        .add_enabled(
                            self.pending_operation.is_none()
                                && self.pending_ports.is_none()
                                && self.pending_port_batch.is_none()
                                && self.pending_port_selfupdate.is_none()
                                && self.pending_port_source_apply.is_none()
                                && self.install_queue.len()
                                    <= crate::macports::MAX_INSTALL_QUEUE_ITEMS,
                            egui::Button::new(text("packages_macports_install_queued")),
                        )
                        .clicked()
                    {
                        self.start_port_install_queue();
                        self.confirm_install_queue = false;
                    }
                });
            });
        if !open {
            self.confirm_install_queue = false;
        }
    }

    pub(super) fn show_port_source_confirmation(&mut self, context: &egui::Context) {
        if !self.confirm_port_source_apply {
            return;
        }
        let Some(preview) = self.port_source_preview.clone() else {
            self.confirm_port_source_apply = false;
            return;
        };
        let mut open = true;
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        egui::Window::new(text("packages_macports_confirm_source_title"))
            .collapsible(false).resizable(false).open(&mut open)
            .show(context, |ui| {
                ui.label(
                    text("packages_macports_confirm_source_prompt")
                        .replace("{previous}", &preview.previous)
                        .replace("{proposed}", &preview.proposed),
                );
                ui.label(text("packages_macports_confirm_source_description"));
                ui.horizontal(|ui| {
                    if ui.button(text("cancel")).clicked() { self.confirm_port_source_apply = false; }
                    if ui.add_enabled(
                        self.pending_port_source.is_none() && self.pending_port_source_apply.is_none()
                            && self.pending_ports.is_none() && self.pending_operation.is_none()
                            && self.pending_port_batch.is_none() && self.pending_port_selfupdate.is_none(),
                        egui::Button::new(text("packages_macports_apply_sync_source")),
                    ).clicked() {
                        self.apply_port_source();
                        self.confirm_port_source_apply = false;
                    }
                });
            });
        if !open {
            self.confirm_port_source_apply = false;
        }
    }

    pub(super) fn show_port_selfupdate_confirmation(&mut self, context: &egui::Context) {
        if !self.confirm_port_selfupdate {
            return;
        }
        let mut open = true;
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        egui::Window::new(text("packages_macports_confirm_self_update_title"))
            .collapsible(false).resizable(false).open(&mut open)
            .show(context, |ui| {
                ui.label(text("packages_macports_confirm_self_update_prompt"));
                ui.label(text("packages_macports_confirm_self_update_description"));
                ui.horizontal(|ui| {
                    if ui.button(text("cancel")).clicked() { self.confirm_port_selfupdate = false; }
                    if ui.add_enabled(
                        self.pending_ports.is_none() && self.pending_operation.is_none()
                            && self.pending_port_batch.is_none() && self.pending_port_selfupdate.is_none()
                            && self.pending_port_source_apply.is_none(),
                        egui::Button::new(text("packages_macports_self_update")),
                    ).clicked() {
                        self.start_port_selfupdate();
                        self.confirm_port_selfupdate = false;
                    }
                });
            });
        if !open {
            self.confirm_port_selfupdate = false;
        }
    }

    pub(super) fn show_port_batch_confirmation(&mut self, context: &egui::Context) {
        let Some(plan) = self.confirm_port_batch.clone() else {
            return;
        };
        let mut open = true;
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        egui::Window::new(text("packages_macports_confirm_batch_title"))
            .collapsible(false).resizable(true).open(&mut open)
            .show(context, |ui| {
                ui.label(
                    text("packages_macports_confirm_batch_prompt")
                        .replace("{count}", &plan.updates.len().to_string()),
                );
                ui.label(text("packages_macports_confirm_batch_description"));
                egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                    for (name, version) in &plan.updates { ui.label(format!("{name} → {version}")); }
                });
                ui.horizontal(|ui| {
                    if ui.button(text("cancel")).clicked() { self.confirm_port_batch = None; }
                    if ui.add_enabled(
                        self.pending_ports.is_none() && self.pending_operation.is_none() && self.pending_port_batch.is_none() && self.pending_port_selfupdate.is_none() && self.pending_port_source_apply.is_none(),
                        egui::Button::new(text("packages_macports_upgrade_outdated")),
                    ).clicked() {
                        self.start_port_batch(plan.clone());
                        self.confirm_port_batch = None;
                    }
                });
            });
        if !open {
            self.confirm_port_batch = None;
        }
    }

    pub(super) fn show_port_confirmation(&mut self, context: &egui::Context) {
        let Some(operation) = self.confirm_operation.clone() else {
            return;
        };
        let mut open = true;
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        egui::Window::new(text("packages_macports_confirm_port_title"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                ui.label(
                    text("packages_macports_confirm_port_prompt")
                        .replace("{action}", port_action_label(operation.action, language))
                        .replace("{name}", &operation.name),
                );
                if operation.action == PortAction::Uninstall {
                    ui.label(text("packages_macports_uninstall_cache_note"));
                }
                ui.label(text("packages_macports_authorization_note"));
                ui.horizontal(|ui| {
                    if ui.button(text("cancel")).clicked() {
                        self.confirm_operation = None;
                    }
                    if ui
                        .add_enabled(
                            self.pending_operation.is_none()
                                && self.pending_ports.is_none()
                                && self.pending_port_batch.is_none()
                                && self.pending_port_selfupdate.is_none()
                                && self.pending_port_source_apply.is_none(),
                            egui::Button::new(
                                text("packages_macports_confirm_port_action")
                                    .replace("{action}", port_action_label(operation.action, language)),
                            ),
                        )
                        .clicked()
                    {
                        self.start_port_operation(operation.clone());
                        self.confirm_operation = None;
                    }
                });
            });
        if !open {
            self.confirm_operation = None;
        }
    }
}

fn windows_package_action_label(
    action: windows_updates::PackageAction,
    language: crate::language::Language,
) -> &'static str {
    let key = match action.label() {
        "Install" => "action_install",
        "Uninstall" => "action_uninstall",
        label => return label,
    };
    crate::language::text(language, key)
}

fn mas_action_label(action: MasAction, language: crate::language::Language) -> &'static str {
    let key = match action.label() {
        "Get" => "packages_store_action_get",
        "Install" => "action_install",
        "Update" => "action_update",
        "Uninstall" => "action_uninstall",
        label => return label,
    };
    crate::language::text(language, key)
}

fn linux_operation_summary(
    operation: &LinuxOperation,
    language: crate::language::Language,
) -> String {
    let text = |key| crate::language::text(language, key);
    if operation.action == LinuxAction::UpgradeAll {
        return text("packages_linux_upgrade_all_summary").to_owned();
    }
    let action = match operation.action {
        LinuxAction::Install => text("action_install"),
        LinuxAction::Upgrade => text("packages_linux_upgrade"),
        LinuxAction::Remove => text("packages_linux_remove"),
        LinuxAction::UpgradeAll => unreachable!(),
    };
    text("packages_linux_operation_summary")
        .replace("{action}", action)
        .replace("{name}", &operation.name)
        .replace("{manager}", operation.manager.label())
}

fn port_action_label(action: PortAction, language: crate::language::Language) -> &'static str {
    let key = match action.label() {
        "Install" => "action_install",
        "Uninstall" => "action_uninstall",
        "Upgrade" => "packages_linux_upgrade",
        label => return label,
    };
    crate::language::text(language, key)
}

fn brew_action_label(action: BrewAction, language: crate::language::Language) -> &'static str {
    let key = match action {
        BrewAction::Install => "action_install",
        BrewAction::Upgrade => "packages_linux_upgrade",
        BrewAction::Uninstall => "action_uninstall",
    };
    crate::language::text(language, key)
}

fn brew_package_kind_label(kind: PackageKind, language: crate::language::Language) -> &'static str {
    let key = match kind {
        PackageKind::Formula => "packages_homebrew_formula",
        PackageKind::Cask => "packages_homebrew_cask",
    };
    crate::language::text(language, key)
}

fn format_repo_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

fn repo_store_format_label(asset_name: &str, language: crate::language::Language) -> String {
    let name = asset_name.to_ascii_lowercase();
    let key = if name.ends_with(".mpkg") {
        "packages_repo_store_format_mpkg"
    } else if name.ends_with(".pkg") {
        "packages_repo_store_format_pkg"
    } else if name.ends_with(".dmg") {
        "packages_repo_store_format_dmg"
    } else if name.ends_with(".zip") {
        "packages_repo_store_format_zip"
    } else {
        "packages_repo_store_format_tar"
    };
    crate::language::text(language, key).to_owned()
}

fn repo_store_stage_label(stage: &str, language: crate::language::Language) -> String {
    match stage {
        "Downloading release package" => {
            crate::language::text(language, "packages_repo_store_stage_downloading").to_owned()
        }
        "Download complete" => {
            crate::language::text(language, "packages_repo_store_stage_download_complete")
                .to_owned()
        }
        "Mounting release disk image" => {
            crate::language::text(language, "packages_repo_store_stage_mounting").to_owned()
        }
        "Extracting release archive" => {
            crate::language::text(language, "packages_repo_store_stage_extracting").to_owned()
        }
        "Waiting for administrator authorization" => {
            crate::language::text(language, "packages_repo_store_stage_authorization").to_owned()
        }
        "Complete" => {
            crate::language::text(language, "packages_repo_store_stage_complete").to_owned()
        }
        _ => stage.to_owned(),
    }
}
