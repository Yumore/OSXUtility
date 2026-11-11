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

pub(super) struct MacApplicationUninstallPanel {
    attempted: bool,
    applications: Vec<ManagedApplication>,
    skipped: usize,
    selected_app: Option<PathBuf>,
    selected_residuals: BTreeSet<PathBuf>,
    confirming_app: Option<PathBuf>,
    receiver: Option<Receiver<UninstallCommandResult>>,
    error: Option<String>,
    notice: Option<(bool, String)>,
    history_events: Vec<(String, String, String)>,
}

impl MacApplicationUninstallPanel {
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

    pub(super) fn show(&mut self, ui: &mut egui::Ui, theme: ThemeMode, other_busy: bool) {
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
            ui.heading("Review application removal");
            ui.label("Review user Library items before removal. Exact signed App Group matches require a single owner; Team ID-only paths are lower-confidence candidates and need extra review.");
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!self.busy(), egui::Button::new("Refresh app inventory"))
                    .clicked()
                {
                    self.selected_app = None;
                    self.selected_residuals.clear();
                    self.confirming_app = None;
                    self.start(UninstallCommand::Refresh);
                }
                if self.busy() {
                    crate::loading(ui, "Scanning application bundles and known leftovers...");
                }
                ui.label(format!(
                    "{} apps · {} incomplete or skipped item(s)",
                    self.applications.len(),
                    self.skipped
                ));
            });
            if let Some(error) = &self.error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some((warning, notice)) = &self.notice {
                ui.colored_label(
                    if *warning {
                        app_material::warning()
                    } else {
                        app_material::success()
                    },
                    notice,
                );
            }
            if self.applications.is_empty() && !self.busy() && self.error.is_none() {
                ui.label("No supported non-system application bundles were found in /Applications or ~/Applications.");
            }
            ui.separator();
            ui.strong("Supported applications");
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
                                        "{} · {} · {} possible leftover(s)",
                                        application.name,
                                        display_version(&application.version),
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
                            "{} · Version {} · {}",
                            application.bundle_identifier,
                            display_version(&application.version),
                            format_bytes(application.size_bytes)
                        ));
                        ui.small(application.path.display().to_string());
                    });
                });
                if application.residuals.is_empty() {
                    ui.small(
                        "No known matching leftovers were found under the scanned Library paths.",
                    );
                } else {
                    ui.strong(format!(
                        "Review {} possible leftover(s)",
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
                                            residual.name,
                                            format_bytes(residual.size_bytes)
                                        ),
                                    )
                                    .changed()
                                {
                                    selection_changes.push((residual.path.clone(), checked));
                                }
                                ui.small(residual.path.display().to_string());
                                ui.small(&residual.explanation);
                                ui.add_space(5.0);
                            }
                        });
                }
                ui.label(format!(
                    "Selected leftovers: {}",
                    self.selected_residuals.len()
                ));
                if self.confirming_app.as_ref() == Some(&application.path) {
                    ui.colored_label(
                        app_material::warning(),
                        "The selected app and checked leftovers will move to this user's Trash. Support, preference, and sandbox data may contain personal files.",
                    );
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !self.busy() && !other_busy,
                                egui::Button::new("Confirm and move to Trash"),
                            )
                            .clicked()
                        {
                            start_uninstall =
                                Some((application.clone(), self.selected_residuals.clone()));
                        }
                        if ui.button("Cancel").clicked() {
                            self.confirming_app = None;
                        }
                    });
                } else if ui
                    .add_enabled(
                        !self.busy() && !other_busy,
                        egui::Button::new("Review and uninstall to Trash…"),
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
                self.apply_inventory_result(result);
                self.receiver = None;
            }
            Some(Ok(UninstallCommandResult::Uninstall {
                outcome,
                inventory,
                app_name,
            })) => {
                self.apply_inventory_result(inventory);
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
                        self.notice = Some((
                            !report.failures.is_empty(),
                            format!(
                                "Uninstall of {app_name}: {} item(s) moved; {} item(s) skipped or failed.",
                                report.moved_items,
                                report.failures.len()
                            ),
                        ));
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
    ) {
        match result {
            Ok(report) => {
                self.applications = report.applications;
                self.skipped = report.skipped;
                self.selected_residuals.clear();
                self.confirming_app = None;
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

fn display_version(version: &str) -> &str {
    if version.is_empty() {
        "Unknown"
    } else {
        version
    }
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
            confirming_app: None,
            receiver: None,
            error: None,
            notice: None,
            history_events: Vec::new(),
        }
    }
}
