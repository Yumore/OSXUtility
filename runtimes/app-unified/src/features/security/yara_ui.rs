use crate::{loading, material_card, UnifiedApp};
use app_core::yara_maintenance::{YaraMaintenanceResult, YaraMaintenanceStatus};
use app_core::yara_scan::{YaraScanRequest, YaraScanResult, YaraScanStatus};
use eframe::egui;
#[cfg(windows)]
use std::sync::mpsc;
use std::sync::mpsc::{Receiver, TryRecvError};

pub struct Operations {
    custom_path: String,
    scan_result: Option<YaraScanResult>,
    scan_error: Option<String>,
    pending_scan: Option<Receiver<Result<YaraScanResult, String>>>,
    pending_scan_cancel: Option<Receiver<Result<(), String>>>,
    maintenance_result: Option<YaraMaintenanceResult>,
    maintenance_error: Option<String>,
    maintenance_label: &'static str,
    pending_maintenance: Option<Receiver<Result<YaraMaintenanceResult, String>>>,
    pending_maintenance_cancel: Option<Receiver<Result<(), String>>>,
    #[cfg(windows)]
    scanner: app_integration::WindowsYaraScanner,
    #[cfg(windows)]
    maintainer: app_integration::WindowsYaraMaintainer,
}

impl Default for Operations {
    fn default() -> Self {
        Self {
            custom_path: String::new(),
            scan_result: None,
            scan_error: None,
            pending_scan: None,
            pending_scan_cancel: None,
            maintenance_result: None,
            maintenance_error: None,
            maintenance_label: "YARA-X",
            pending_maintenance: None,
            pending_maintenance_cancel: None,
            #[cfg(windows)]
            scanner: app_integration::WindowsYaraScanner::default(),
            #[cfg(windows)]
            maintainer: app_integration::WindowsYaraMaintainer::default(),
        }
    }
}

impl Operations {
    pub(super) fn is_running(&self) -> bool {
        self.pending_scan.is_some()
            || self.pending_scan_cancel.is_some()
            || self.pending_maintenance.is_some()
            || self.pending_maintenance_cancel.is_some()
    }

    fn start_scan(&mut self) {
        if self.is_running() {
            return;
        }
        let custom_path = (!self.custom_path.trim().is_empty()).then(|| self.custom_path.clone());
        let request = YaraScanRequest { custom_path };
        #[cfg(windows)]
        {
            use app_core::yara_scan::YaraScanner;
            let scanner = self.scanner.clone();
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let result = scanner.scan(&request).map_err(|error| error.to_string());
                let _ = sender.send(result);
            });
            self.pending_scan = Some(receiver);
            self.scan_result = None;
            self.scan_error = None;
        }
        #[cfg(not(windows))]
        {
            let _ = request;
            self.scan_error = Some("YARA-X scanning is available only on Windows.".to_owned());
        }
    }

    fn start_scan_cancel(&mut self) {
        if self.pending_scan.is_none() || self.pending_scan_cancel.is_some() {
            return;
        }
        #[cfg(windows)]
        {
            use app_core::yara_scan::YaraScanner;
            let scanner = self.scanner.clone();
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let result = scanner.cancel_scan().map_err(|error| error.to_string());
                let _ = sender.send(result);
            });
            self.pending_scan_cancel = Some(receiver);
        }
    }

    fn start_maintenance(&mut self, update_runtime: bool) {
        if self.is_running() {
            return;
        }
        #[cfg(windows)]
        {
            use app_core::yara_maintenance::YaraMaintainer;
            let maintainer = self.maintainer.clone();
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let result = if update_runtime {
                    maintainer.update_runtime()
                } else {
                    maintainer.update_rules()
                }
                .map_err(|error| error.to_string());
                let _ = sender.send(result);
            });
            self.pending_maintenance = Some(receiver);
            self.maintenance_result = None;
            self.maintenance_error = None;
            self.maintenance_label = if update_runtime {
                "YARA-X runtime update"
            } else {
                "YARA-X rules update"
            };
        }
        #[cfg(not(windows))]
        {
            let _ = update_runtime;
            self.maintenance_error =
                Some("YARA-X maintenance is available only on Windows.".to_owned());
        }
    }

    fn start_maintenance_cancel(&mut self) {
        if self.pending_maintenance.is_none() || self.pending_maintenance_cancel.is_some() {
            return;
        }
        #[cfg(windows)]
        {
            use app_core::yara_maintenance::YaraMaintainer;
            let maintainer = self.maintainer.clone();
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let result = maintainer
                    .cancel_update()
                    .map_err(|error| error.to_string());
                let _ = sender.send(result);
            });
            self.pending_maintenance_cancel = Some(receiver);
        }
    }
}

pub(super) fn show(app: &mut UnifiedApp, ui: &mut egui::Ui) {
    let can_start = !app.security_operation_running();
    let operations = &mut app.yara_operations;
    ui.heading("YARA-X malware rule scan");
    ui.label("Uses the locally active ReversingLabs rule set to scan the current Windows user directory or a selected path. Matches are review signals; this scan does not quarantine or delete files.");
    material_card(ui, app.theme, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label("Custom scan path (blank scans Users)");
            ui.add(egui::TextEdit::singleline(&mut operations.custom_path).desired_width(320.0));
            if ui.button("Choose folder").clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("Choose YARA-X scan path")
                    .pick_folder()
                {
                    operations.custom_path = path.display().to_string();
                }
            }
        });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    can_start && !operations.is_running(),
                    egui::Button::new("Start YARA-X scan"),
                )
                .clicked()
            {
                operations.start_scan();
            }
            if ui
                .add_enabled(
                    operations.pending_scan.is_some() && operations.pending_scan_cancel.is_none(),
                    egui::Button::new("Cancel scan"),
                )
                .clicked()
            {
                operations.start_scan_cancel();
            }
        });
        if operations.pending_scan.is_some() {
            loading(ui, "YARA-X scan is running...");
        }
        if operations.pending_scan_cancel.is_some() {
            loading(ui, "Requesting YARA-X scan cancellation...");
        }
        if let Some(error) = &operations.scan_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(result) = &operations.scan_result {
            let color = match result.status {
                YaraScanStatus::Success => app_material::success(),
                YaraScanStatus::Partial => app_material::warning(),
                YaraScanStatus::Failure | YaraScanStatus::Cancelled => app_material::error(),
            };
            ui.colored_label(color, &result.message);
            ui.small(format!(
                "{} · engine {} · rules {} · {} match(es) · {} ms · exit {:?}",
                result.status.as_str(),
                result.engine_version,
                result.rule_commit,
                result.match_count,
                result.elapsed_milliseconds,
                result.exit_code
            ));
            ui.small(format!("Target: {}", result.target_path));
            if !result.findings.is_empty() {
                egui::ScrollArea::vertical()
                    .max_height(260.0)
                    .show(ui, |ui| {
                        for finding in result.findings.iter().take(300) {
                            ui.colored_label(
                                app_material::warning(),
                                format!("{} · {}", finding.rule, finding.path),
                            );
                            if let Some(description) = &finding.description {
                                ui.small(description);
                            }
                        }
                    });
                if result.findings.len() > 300 {
                    ui.small(format!(
                        "Showing 300 of {} reported matches.",
                        result.findings.len()
                    ));
                }
            }
            if result.match_count > result.findings.len() {
                ui.small(format!(
                    "The provider retained {} of {} matches for display.",
                    result.findings.len(),
                    result.match_count
                ));
            }
            if !result.output.trim().is_empty() {
                let output = bounded_output(&result.output, 12_000);
                ui.collapsing("YARA-X scan output", |ui| ui.monospace(output));
            }
        }
    });

    ui.add_space(12.0);
    material_card(ui, app.theme, |ui| {
        ui.heading("YARA-X runtime and rules");
        ui.label("The engine is built into the app; the rule update downloads the source archive and validates its contents and engine compatibility before activation.");
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    can_start && !operations.is_running(),
                    egui::Button::new("Check/update YARA-X runtime"),
                )
                .clicked()
            {
                operations.start_maintenance(true);
            }
            if ui
                .add_enabled(
                    can_start && !operations.is_running(),
                    egui::Button::new("Update YARA rules"),
                )
                .clicked()
            {
                operations.start_maintenance(false);
            }
            if ui
                .add_enabled(
                    operations.pending_maintenance.is_some()
                        && operations.pending_maintenance_cancel.is_none(),
                    egui::Button::new("Cancel update"),
                )
                .clicked()
            {
                operations.start_maintenance_cancel();
            }
        });
        if operations.pending_maintenance.is_some() {
            loading(
                ui,
                if operations.maintenance_label == "YARA-X runtime update" {
                    "Updating the YARA-X runtime..."
                } else {
                    "Updating YARA-X rules..."
                },
            );
        }
        if operations.pending_maintenance_cancel.is_some() {
            loading(ui, "Requesting YARA-X update cancellation...");
        }
        if let Some(error) = &operations.maintenance_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(result) = &operations.maintenance_result {
            let color = match result.status {
                YaraMaintenanceStatus::Success => app_material::success(),
                YaraMaintenanceStatus::Partial => app_material::warning(),
                YaraMaintenanceStatus::Failure | YaraMaintenanceStatus::Cancelled => {
                    app_material::error()
                }
            };
            ui.colored_label(color, &result.message);
            ui.small(format!(
                "{} · current {} · latest {} · {} ms",
                result.component,
                result.current_version.as_deref().unwrap_or("Unknown"),
                result.latest_version.as_deref().unwrap_or("Unknown"),
                result.elapsed_milliseconds
            ));
            if let Some(detail) = &result.detail {
                ui.small(detail);
            }
            if !result.output.trim().is_empty() {
                let output = bounded_output(&result.output, 12_000);
                ui.collapsing("YARA-X update output", |ui| ui.monospace(output));
            }
        }
    });
}

pub(super) fn poll(app: &mut UnifiedApp, context: &egui::Context) {
    let scan_completion = poll_receiver(&app.yara_operations.pending_scan, context);
    if let Some(result) = scan_completion {
        let detail = {
            let operations = &mut app.yara_operations;
            operations.pending_scan = None;
            match result {
                Ok(result) => {
                    let detail = format!(
                        "{} · {} match(es) · {}",
                        result.status.as_str(),
                        result.match_count,
                        result.message
                    );
                    operations.scan_result = Some(result);
                    detail
                }
                Err(error) => {
                    operations.scan_error = Some(error.clone());
                    error
                }
            }
        };
        app.record_automation_action("YARA-X Scan", "Windows", &detail);
    }
    if let Some(result) = poll_receiver(&app.yara_operations.pending_scan_cancel, context) {
        let operations = &mut app.yara_operations;
        operations.pending_scan_cancel = None;
        if let Err(error) = result {
            operations.scan_error = Some(error);
        }
    }
    let maintenance_completion = poll_receiver(&app.yara_operations.pending_maintenance, context);
    if let Some(result) = maintenance_completion {
        let (action, detail) = {
            let operations = &mut app.yara_operations;
            let label = operations.maintenance_label;
            operations.pending_maintenance = None;
            match result {
                Ok(result) => {
                    let detail = format!(
                        "{} · {} · {}",
                        result.status.as_str(),
                        result.component,
                        result.message
                    );
                    operations.maintenance_result = Some(result);
                    (label, detail)
                }
                Err(error) => {
                    operations.maintenance_error = Some(error.clone());
                    (label, error)
                }
            }
        };
        app.record_automation_action(action, "Windows", &detail);
    }
    if let Some(result) = poll_receiver(&app.yara_operations.pending_maintenance_cancel, context) {
        let operations = &mut app.yara_operations;
        operations.pending_maintenance_cancel = None;
        if let Err(error) = result {
            operations.maintenance_error = Some(error);
        }
    }
}

fn poll_receiver<T>(
    receiver: &Option<Receiver<Result<T, String>>>,
    context: &egui::Context,
) -> Option<Result<T, String>> {
    match receiver.as_ref().map(Receiver::try_recv) {
        Some(Ok(result)) => Some(result),
        Some(Err(TryRecvError::Disconnected)) => Some(Err(
            "YARA-X background task stopped unexpectedly.".to_owned(),
        )),
        Some(Err(TryRecvError::Empty)) => {
            context.request_repaint_after(std::time::Duration::from_millis(100));
            None
        }
        None => None,
    }
}

fn bounded_output(value: &str, limit: usize) -> String {
    let mut output = value.chars().take(limit).collect::<String>();
    if value.chars().count() > limit {
        output.push_str("\n… output truncated");
    }
    output
}
