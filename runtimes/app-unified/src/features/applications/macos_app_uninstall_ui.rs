use crate::macos_app_uninstall::{self, ManagedApplication, UninstallReport};
use crate::material_card;
use app_material::ThemeMode;
use eframe::egui;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

enum UninstallCommand {
    Refresh,
    Uninstall(ManagedApplication, BTreeSet<PathBuf>),
}

enum UninstallCommandResult {
    Inventory(Result<macos_app_uninstall::DiscoveryReport, String>),
    Uninstall {
        outcome: Result<UninstallReport, String>,
        inventory: Result<macos_app_uninstall::DiscoveryReport, String>,
        app_name: String,
    },
}

struct UninstallNotice {
    warning: bool,
    app_name: String,
    moved_items: usize,
    failed_items: usize,
}

pub(super) struct MacApplicationUninstallPanel {
    attempted: bool,
    applications: Vec<ManagedApplication>,
    skipped: usize,
    selected_app: Option<PathBuf>,
    selected_residuals: BTreeSet<PathBuf>,
    requested_paths: Option<BTreeSet<PathBuf>>,
    missing_requested_paths: usize,
    confirming_app: Option<PathBuf>,
    receiver: Option<Receiver<UninstallCommandResult>>,
    error: Option<String>,
    notice: Option<UninstallNotice>,
    history_events: Vec<(String, String, String)>,
}

impl MacApplicationUninstallPanel {
    pub(super) fn focus_requested_applications(&mut self, paths: Vec<PathBuf>) {
        let paths = paths.into_iter().collect::<BTreeSet<_>>();
        if paths.is_empty() {
            return;
        }
        self.requested_paths = Some(paths);
        self.missing_requested_paths = 0;
        self.applications.clear();
        self.selected_app = None;
        self.selected_residuals.clear();
        self.confirming_app = None;
        self.error = None;
        self.notice = None;
        self.attempted = true;
        self.start(UninstallCommand::Refresh);
    }

    pub(super) fn busy(&self) -> bool {
        self.receiver.is_some()
    }

    pub(super) fn take_history_event(&mut self) -> Option<(String, String, String)> {
        if self.history_events.is_empty() {
            None
        } else {
            Some(self.history_events.remove(0))
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        other_busy: bool,
        language: crate::language::Language,
    ) {
        if !self.attempted {
            self.start(UninstallCommand::Refresh);
            self.attempted = true;
        }
        let selected_app = self.selected_app.as_ref().and_then(|path| {
            self.applications
                .iter()
                .find(|application| &application.path == path)
                .cloned()
        });
        let mut selected_path = None;
        let mut selection_changes = Vec::new();
        let mut start_uninstall = None;
        material_card(ui, theme, |ui| {
            ui.heading(crate::language::text(language, "app_uninstall_title"));
            ui.label(crate::language::text(language, "app_uninstall_intro"));
            if self.requested_paths.is_some() {
                ui.label(crate::language::text(
                    language,
                    "finder_uninstall_requested",
                ));
            }
            if self.missing_requested_paths > 0 {
                ui.colored_label(
                    app_material::warning(),
                    crate::language::text(language, "finder_uninstall_missing_count")
                        .replace("{count}", &self.missing_requested_paths.to_string()),
                );
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !self.busy(),
                        egui::Button::new(crate::language::text(
                            language,
                            "app_uninstall_refresh_inventory",
                        )),
                    )
                    .clicked()
                {
                    self.requested_paths = None;
                    self.missing_requested_paths = 0;
                    self.selected_app = None;
                    self.selected_residuals.clear();
                    self.confirming_app = None;
                    self.start(UninstallCommand::Refresh);
                }
                if self.busy() {
                    crate::loading(
                        ui,
                        crate::language::text(language, "app_uninstall_scanning"),
                    );
                }
                ui.label(format!(
                    "{}: {} · {}: {}",
                    crate::language::text(language, "app_uninstall_applications"),
                    self.applications.len(),
                    crate::language::text(language, "app_uninstall_incomplete_items"),
                    self.skipped
                ));
            });
            if let Some(error) = &self.error {
                ui.colored_label(
                    app_material::error(),
                    localized_uninstall_error(language, error),
                );
            }
            if let Some(notice) = &self.notice {
                ui.colored_label(
                    if notice.warning {
                        app_material::warning()
                    } else {
                        app_material::success()
                    },
                    format_uninstall_notice(language, notice),
                );
            }
            if self.applications.is_empty() && !self.busy() && self.error.is_none() {
                let message = if self.requested_paths.is_some() {
                    "finder_uninstall_no_remaining"
                } else {
                    "app_uninstall_no_supported_apps"
                };
                ui.label(crate::language::text(language, message));
            }
            ui.separator();
            ui.strong(crate::language::text(
                language,
                "app_uninstall_supported_apps",
            ));
            egui::ScrollArea::vertical()
                .id_salt("unified_macos_uninstall_applications")
                .max_height(220.0)
                .show(ui, |ui| {
                    for application in &self.applications {
                        if ui
                            .add_enabled(
                                !self.busy(),
                                egui::Button::selectable(
                                    self.selected_app.as_ref() == Some(&application.path),
                                    format!(
                                        "{} · {} · {}: {}",
                                        application.name,
                                        display_version(&application.version, language),
                                        crate::language::text(
                                            language,
                                            "app_uninstall_possible_leftovers",
                                        ),
                                        application.residuals.len()
                                    ),
                                ),
                            )
                            .clicked()
                        {
                            selected_path = Some(application.path.clone());
                        }
                    }
                });
            if let Some(application) = &selected_app {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.vertical(|ui| {
                        ui.strong(&application.name);
                        ui.label(format!(
                            "{} · {} {} · {}",
                            application.bundle_identifier,
                            crate::language::text(language, "apps_version"),
                            display_version(&application.version, language),
                            format_bytes(application.size_bytes)
                        ));
                        ui.small(application.path.display().to_string());
                    });
                });
                if application.residuals.is_empty() {
                    ui.small(crate::language::text(
                        language,
                        "app_uninstall_no_leftovers",
                    ));
                } else {
                    ui.strong(format!(
                        "{}: {}",
                        crate::language::text(language, "app_uninstall_review_leftovers"),
                        application.residuals.len()
                    ));
                    egui::ScrollArea::vertical()
                        .id_salt("unified_macos_uninstall_residuals")
                        .max_height(250.0)
                        .show(ui, |ui| {
                            for residual in &application.residuals {
                                let mut checked = self.selected_residuals.contains(&residual.path);
                                if ui
                                    .checkbox(
                                        &mut checked,
                                        format!(
                                            "{} · {}",
                                            localized_residual_text(language, &residual.name),
                                            format_bytes(residual.size_bytes)
                                        ),
                                    )
                                    .changed()
                                {
                                    selection_changes.push((residual.path.clone(), checked));
                                }
                                ui.small(residual.path.display().to_string());
                                ui.small(localized_residual_text(language, &residual.explanation));
                                ui.add_space(5.0);
                            }
                        });
                }
                ui.label(format!(
                    "{}: {}",
                    crate::language::text(language, "app_uninstall_selected_leftovers"),
                    self.selected_residuals.len()
                ));
                if self.confirming_app.as_ref() == Some(&application.path) {
                    ui.colored_label(
                        app_material::warning(),
                        crate::language::text(language, "app_uninstall_warning"),
                    );
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !self.busy() && !other_busy,
                                egui::Button::new(crate::language::text(
                                    language,
                                    "app_uninstall_confirm_trash",
                                )),
                            )
                            .clicked()
                        {
                            start_uninstall =
                                Some((application.clone(), self.selected_residuals.clone()));
                        }
                        if ui
                            .button(crate::language::text(language, "app_uninstall_cancel"))
                            .clicked()
                        {
                            self.confirming_app = None;
                        }
                    });
                } else if ui
                    .add_enabled(
                        !self.busy() && !other_busy,
                        egui::Button::new(crate::language::text(
                            language,
                            "app_uninstall_review_trash",
                        )),
                    )
                    .clicked()
                {
                    self.confirming_app = Some(application.path.clone());
                }
            }
        });
        if let Some(path) = selected_path {
            if self.selected_app.as_ref() != Some(&path) {
                self.selected_app = Some(path);
                self.selected_residuals.clear();
                self.confirming_app = None;
            }
        }
        for (path, checked) in selection_changes {
            if checked {
                self.selected_residuals.insert(path);
            } else {
                self.selected_residuals.remove(&path);
            }
            self.confirming_app = None;
        }
        if let Some((application, residuals)) = start_uninstall {
            self.confirming_app = None;
            self.start(UninstallCommand::Uninstall(application, residuals));
        }
    }

    pub(super) fn poll(&mut self, context: &egui::Context) {
        let received = self.receiver.as_ref().map(Receiver::try_recv);
        match received {
            Some(Ok(UninstallCommandResult::Inventory(result))) => {
                self.apply_inventory_result(result, true);
                self.receiver = None;
            }
            Some(Ok(UninstallCommandResult::Uninstall {
                outcome,
                inventory,
                app_name,
            })) => {
                if let (Some(requested_paths), Ok(report)) = (&mut self.requested_paths, &inventory)
                {
                    requested_paths.retain(|path| {
                        report
                            .applications
                            .iter()
                            .any(|application| &application.path == path)
                    });
                }
                self.apply_inventory_result(inventory, false);
                match outcome {
                    Ok(report) => {
                        let mut detail = format!(
                            "Moved {} app/leftover item(s) to Trash.",
                            report.moved_items
                        );
                        for failure in report.failures.iter().take(10) {
                            detail.push_str("\n");
                            detail.push_str(failure);
                        }
                        if report.failures.len() > 10 {
                            detail.push_str(&format!(
                                "\n{} additional failure(s) omitted.",
                                report.failures.len() - 10
                            ));
                        }
                        self.notice = Some(UninstallNotice {
                            warning: !report.failures.is_empty(),
                            app_name: app_name.clone(),
                            moved_items: report.moved_items,
                            failed_items: report.failures.len(),
                        });
                        self.history_events.push((
                            "Uninstall application".to_owned(),
                            app_name,
                            detail,
                        ));
                    }
                    Err(error) => self.error = Some(error),
                }
                self.receiver = None;
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.error =
                    Some("The application uninstall operation stopped unexpectedly.".to_owned());
                self.receiver = None;
            }
            Some(Err(mpsc::TryRecvError::Empty)) => {
                context.request_repaint_after(Duration::from_millis(120));
            }
            None => {}
        }
    }

    fn start(&mut self, command: UninstallCommand) {
        if self.busy() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = match command {
                UninstallCommand::Refresh => {
                    UninstallCommandResult::Inventory(macos_app_uninstall::discover())
                }
                UninstallCommand::Uninstall(application, selected_residuals) => {
                    let app_name = application.name.clone();
                    let outcome = macos_app_uninstall::uninstall(&application, &selected_residuals);
                    UninstallCommandResult::Uninstall {
                        outcome,
                        inventory: macos_app_uninstall::discover(),
                        app_name,
                    }
                }
            };
            let _ = sender.send(result);
        });
        self.error = None;
        self.notice = None;
        self.receiver = Some(receiver);
    }

    fn apply_inventory_result(
        &mut self,
        result: Result<macos_app_uninstall::DiscoveryReport, String>,
        report_missing_finder_request: bool,
    ) {
        match result {
            Ok(report) => {
                let requested_count = self.requested_paths.as_ref().map(BTreeSet::len);
                self.applications = match &self.requested_paths {
                    Some(requested_paths) => report
                        .applications
                        .into_iter()
                        .filter(|application| requested_paths.contains(&application.path))
                        .collect(),
                    None => report.applications,
                };
                self.skipped = report.skipped;
                self.selected_residuals.clear();
                self.confirming_app = None;
                if self.requested_paths.is_some() {
                    self.missing_requested_paths = requested_count
                        .unwrap_or_default()
                        .saturating_sub(self.applications.len());
                    if self.applications.is_empty() {
                        self.missing_requested_paths = 0;
                    }
                    self.selected_app = self.applications.first().map(|app| app.path.clone());
                    if self.applications.is_empty() && report_missing_finder_request {
                        self.error = Some(
                            "Finder-selected applications are no longer in a supported Applications folder."
                                .to_owned(),
                        );
                    }
                }
                if self
                    .selected_app
                    .as_ref()
                    .is_some_and(|path| !self.applications.iter().any(|app| &app.path == path))
                {
                    self.selected_app = None;
                }
            }
            Err(error) => self.error = Some(error),
        }
    }
}

fn display_version(version: &str, language: crate::language::Language) -> String {
    if version.is_empty() {
        crate::language::text(language, "apps_unknown_version").to_owned()
    } else {
        version.to_owned()
    }
}

fn localized_uninstall_error(language: crate::language::Language, error: &str) -> String {
    if error == "Finder-selected applications are no longer in a supported Applications folder." {
        return crate::language::text(language, "finder_uninstall_not_found").to_owned();
    }
    if error == "The application uninstall operation stopped unexpectedly." {
        crate::language::text(language, "app_uninstall_operation_stopped").to_owned()
    } else {
        error.to_owned()
    }
}

fn format_uninstall_notice(
    language: crate::language::Language,
    notice: &UninstallNotice,
) -> String {
    crate::language::text(language, "app_uninstall_result_template")
        .replace("{moved}", &notice.moved_items.to_string())
        .replace("{failed}", &notice.failed_items.to_string())
        .replace("{app}", &notice.app_name)
}

pub(crate) fn localized_residual_text(language: crate::language::Language, value: &str) -> String {
    let key = match value {
        "Application cache" => "app_uninstall_residual_cache",
        "Application logs" => "app_uninstall_residual_logs",
        "Application support data" => "app_uninstall_residual_support",
        "App sandbox container" => "app_uninstall_residual_sandbox",
        "Application preferences" => "app_uninstall_residual_preferences",
        "Application scripts" => "app_uninstall_residual_scripts",
        "HTTP storage" => "app_uninstall_residual_http",
        "WebKit data" => "app_uninstall_residual_webkit",
        "Launch agent" => "app_uninstall_residual_launch_agent",
        "Saved application state" => "app_uninstall_residual_saved_state",
        "Application cookies" => "app_uninstall_residual_cookies",
        "Application preferences (by host)" => "app_uninstall_residual_preferences_by_host",
        "Application support data (app name)" => "app_uninstall_residual_support_by_name",
        "Application logs (app name)" => "app_uninstall_residual_logs_by_name",
        "Possible App Group data" => "app_uninstall_residual_possible_group",
        "App Group data" => "app_uninstall_residual_group",
        "Matched by bundle ID; cache files are usually recreatable." => {
            "app_uninstall_reason_cache"
        }
        "Matched by bundle ID; logs may help diagnose problems." => "app_uninstall_reason_logs",
        "Matched by bundle ID; review for user-created data." => "app_uninstall_reason_user_data",
        "Matched by bundle ID; may contain documents or other user data." => {
            "app_uninstall_reason_documents"
        }
        "Matched by bundle ID; contains application settings." => "app_uninstall_reason_settings",
        "Matched by bundle ID; review before removing." => "app_uninstall_reason_review",
        "Matched by bundle ID; check whether this background task is still needed." => {
            "app_uninstall_reason_background_task"
        }
        "Matched by bundle ID; stores the previous window state." => {
            "app_uninstall_reason_previous_state"
        }
        "Matched by the exact app name; review before removing." => "app_uninstall_reason_app_name",
        "Matched by the developer Team ID only; verify that this app owns the data." => {
            "app_uninstall_reason_team_id"
        }
        "Matched by the app's signed App Group entitlement; review for shared or user data." => {
            "app_uninstall_reason_signed_group"
        }
        _ => return value.to_owned(),
    };
    crate::language::text(language, key).to_owned()
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

impl Default for MacApplicationUninstallPanel {
    fn default() -> Self {
        Self {
            attempted: false,
            applications: Vec::new(),
            skipped: 0,
            selected_app: None,
            selected_residuals: BTreeSet::new(),
            requested_paths: None,
            missing_requested_paths: 0,
            confirming_app: None,
            receiver: None,
            error: None,
            notice: None,
            history_events: Vec::new(),
        }
    }
}
