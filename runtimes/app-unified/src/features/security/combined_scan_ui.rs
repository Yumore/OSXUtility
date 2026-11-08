use crate::{loading, material_card, UnifiedApp};
use app_core::combined_scan::{
    CombinedScanProgress, CombinedScanRequest, CombinedScanResult, CombinedScanStatus,
    CombinedScanUpdatePolicy, ScanEngine,
};
use app_core::defender_scan::{DefenderScanLevel, DefenderScanOptions};
use eframe::egui;
#[cfg(windows)]
use std::sync::mpsc;
use std::sync::mpsc::{Receiver, TryRecvError};

pub struct Operations {
    scan_level: DefenderScanLevel,
    custom_path: String,
    update_policy: CombinedScanUpdatePolicy,
    engines: [bool; 3],
    defender_options: DefenderScanOptions,
    signature_source: String,
    unc_path: String,
    result: Option<CombinedScanResult>,
    error: Option<String>,
    progress: Option<CombinedScanProgress>,
    pending_scan: Option<Receiver<Result<CombinedScanResult, String>>>,
    pending_progress: Option<Receiver<CombinedScanProgress>>,
    pending_cancel: Option<Receiver<Result<(), String>>>,
    #[cfg(windows)]
    scanner: app_integration::WindowsDefinitionUpdater,
}

impl Default for Operations {
    fn default() -> Self {
        Self {
            scan_level: DefenderScanLevel::Quick,
            custom_path: String::new(),
            update_policy: CombinedScanUpdatePolicy::LocalScan,
            engines: [true, true, true],
            defender_options: DefenderScanOptions::default(),
            signature_source: "Default".to_owned(),
            unc_path: String::new(),
            result: None,
            error: None,
            progress: None,
            pending_scan: None,
            pending_progress: None,
            pending_cancel: None,
            #[cfg(windows)]
            scanner: app_integration::WindowsDefinitionUpdater::default(),
        }
    }
}

impl Operations {
    pub(super) fn is_running(&self) -> bool {
        self.pending_scan.is_some() || self.pending_cancel.is_some()
    }

    pub(super) fn apply_scan_default(
        &mut self,
        scan_default: Option<crate::engine_preferences::ScanEngine>,
    ) {
        self.engines = match scan_default {
            Some(crate::engine_preferences::ScanEngine::Defender) => [true, false, false],
            Some(crate::engine_preferences::ScanEngine::ClamAv) => [false, true, false],
            Some(crate::engine_preferences::ScanEngine::YaraX) => [false, false, true],
            None => [true, true, true],
        };
    }

    fn request(&self) -> Result<CombinedScanRequest, String> {
        let engines = [ScanEngine::Defender, ScanEngine::ClamAv, ScanEngine::YaraX]
            .into_iter()
            .zip(self.engines)
            .filter_map(|(engine, selected)| selected.then_some(engine))
            .collect::<Vec<_>>();
        if engines.is_empty() {
            return Err("Select at least one scan engine.".to_owned());
        }
        let custom = self.scan_level == DefenderScanLevel::Custom;
        if custom && self.custom_path.trim().is_empty() {
            return Err("Choose a path for the custom scan.".to_owned());
        }
        let updates_enabled = self.update_policy == CombinedScanUpdatePolicy::UpdateThenScan;
        let signature_source = if updates_enabled {
            self.signature_source.clone()
        } else {
            "Default".to_owned()
        };
        let defender_options = DefenderScanOptions {
            boot_sector_scan: custom && self.defender_options.boot_sector_scan,
            cpu_throttling: self.defender_options.cpu_throttling,
            disable_remediation: custom && self.defender_options.disable_remediation,
            return_hresult: self.defender_options.return_hresult,
            timeout_days: self.defender_options.timeout_days,
            skip_signature_update: updates_enabled && self.defender_options.skip_signature_update,
            signature_source: signature_source.clone(),
            unc_path: (updates_enabled
                && signature_source.eq_ignore_ascii_case("UNC")
                && !self.unc_path.trim().is_empty())
            .then(|| self.unc_path.trim().to_owned()),
        };
        Ok(CombinedScanRequest {
            level: self.scan_level,
            custom_path: custom.then(|| self.custom_path.trim().to_owned()),
            update_policy: self.update_policy,
            defender_options,
            engines,
        })
    }

    fn start_scan(&mut self) {
        if self.is_running() {
            return;
        }
        let request = match self.request() {
            Ok(request) => request,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        #[cfg(windows)]
        {
            use app_core::combined_scan::CombinedScanner;
            let scanner = self.scanner.clone();
            let (sender, receiver) = mpsc::channel();
            let (progress_sender, progress_receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let mut on_progress = |progress| {
                    let _ = progress_sender.send(progress);
                };
                let result = scanner
                    .scan_combined_with_progress(&request, &mut on_progress)
                    .map_err(|error| error.to_string());
                let _ = sender.send(result);
            });
            self.pending_scan = Some(receiver);
            self.pending_progress = Some(progress_receiver);
            self.progress = None;
            self.result = None;
            self.error = None;
        }
        #[cfg(not(windows))]
        {
            let _ = request;
            self.error = Some(
                "Combined Defender/ClamAV/YARA-X scanning is available on Windows only.".to_owned(),
            );
        }
    }

    fn start_cancel(&mut self) {
        if self.pending_scan.is_none() || self.pending_cancel.is_some() {
            return;
        }
        #[cfg(windows)]
        {
            use app_core::combined_scan::CombinedScanner;
            let scanner = self.scanner.clone();
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = sender.send(scanner.cancel_combined().map_err(|error| error.to_string()));
            });
            self.pending_cancel = Some(receiver);
        }
    }
}

pub(super) fn show(app: &mut UnifiedApp, ui: &mut egui::Ui) {
    let can_start = !app.security_operation_running();
    let operations = &mut app.combined_scan_operations;
    ui.heading("Combined security scan");
    ui.label("Runs selected Windows Defender, ClamAV, and YARA-X engines in order. Requires Windows administrator rights. Engines that are not ready are skipped with a reason. YARA-X matches are review signals and are never quarantined automatically.");
    ui.small("Defender Default/Quick/Full scans may automatically remediate detections. To disable automatic remediation, select Custom and enable Detection only.");
    material_card(ui, app.theme, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut operations.engines[0], "Windows Defender");
            ui.checkbox(&mut operations.engines[1], "ClamAV");
            ui.checkbox(&mut operations.engines[2], "YARA-X");
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Defender scan type");
            ui.radio_value(
                &mut operations.scan_level,
                DefenderScanLevel::Default,
                "Default",
            );
            ui.radio_value(
                &mut operations.scan_level,
                DefenderScanLevel::Quick,
                "Quick",
            );
            ui.radio_value(&mut operations.scan_level, DefenderScanLevel::Full, "Full");
            ui.radio_value(
                &mut operations.scan_level,
                DefenderScanLevel::Custom,
                "Custom path",
            );
        });
        if operations.scan_level == DefenderScanLevel::Custom {
            ui.horizontal_wrapped(|ui| {
                ui.label("Path for selected engines");
                ui.add(
                    egui::TextEdit::singleline(&mut operations.custom_path).desired_width(320.0),
                );
                if ui.button("Choose folder").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_title("Choose combined scan path")
                        .pick_folder()
                    {
                        operations.custom_path = path.display().to_string();
                    }
                }
            });
        } else {
            ui.small("Default, Quick, and Full apply to Defender. ClamAV and YARA-X use their provider defaults.");
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Definition policy");
            ui.radio_value(
                &mut operations.update_policy,
                CombinedScanUpdatePolicy::LocalScan,
                "Use local definitions",
            );
            ui.radio_value(
                &mut operations.update_policy,
                CombinedScanUpdatePolicy::UpdateThenScan,
                "Update definitions, then scan",
            );
        });
        if operations.update_policy == CombinedScanUpdatePolicy::UpdateThenScan {
            ui.checkbox(
                &mut operations.defender_options.skip_signature_update,
                "Skip Defender signature update",
            );
            egui::ComboBox::from_id_salt("combined_scan_signature_source")
                .selected_text(&operations.signature_source)
                .show_ui(ui, |ui| {
                    for source in ["Default", "UNC", "MMPC"] {
                        ui.selectable_value(
                            &mut operations.signature_source,
                            source.to_owned(),
                            source,
                        );
                    }
                });
            if operations.signature_source.eq_ignore_ascii_case("UNC") {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Optional UNC source path");
                    ui.add(
                        egui::TextEdit::singleline(&mut operations.unc_path).desired_width(320.0),
                    );
                });
            }
        }
        egui::CollapsingHeader::new("Defender advanced options")
            .default_open(false)
            .show(ui, |ui| {
                if operations.scan_level == DefenderScanLevel::Custom {
                    ui.checkbox(
                        &mut operations.defender_options.boot_sector_scan,
                        "Scan boot sectors",
                    );
                    ui.checkbox(
                        &mut operations.defender_options.disable_remediation,
                        "Detection only; disable automatic remediation",
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label("CPU limit 0–100");
                    ui.add(
                        egui::DragValue::new(&mut operations.defender_options.cpu_throttling)
                            .range(0..=100),
                    );
                    ui.label("Timeout days 0–30");
                    ui.add(
                        egui::DragValue::new(&mut operations.defender_options.timeout_days)
                            .range(0..=30),
                    );
                    ui.checkbox(
                        &mut operations.defender_options.return_hresult,
                        "Return HRESULT",
                    );
                });
            });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    can_start && !operations.is_running(),
                    egui::Button::new("Start combined scan"),
                )
                .clicked()
            {
                operations.start_scan();
            }
            if ui
                .add_enabled(
                    operations.pending_scan.is_some() && operations.pending_cancel.is_none(),
                    egui::Button::new("Cancel scan"),
                )
                .clicked()
            {
                operations.start_cancel();
            }
        });
        if operations.pending_scan.is_some() {
            let message = operations.progress.as_ref().map_or(
                "Preparing combined security scan...".to_owned(),
                |progress| {
                    format!(
                        "{} · {} · {}/{} · {}",
                        progress.engine.as_str(),
                        progress.stage,
                        progress.completed,
                        progress.total,
                        progress.message
                    )
                },
            );
            loading(ui, &message);
        }
        if operations.pending_cancel.is_some() {
            loading(ui, "Requesting combined scan cancellation...");
        }
        if let Some(error) = &operations.error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(result) = &operations.result {
            let color = match result.status {
                CombinedScanStatus::Success => app_material::success(),
                CombinedScanStatus::Partial => app_material::warning(),
                CombinedScanStatus::Failure | CombinedScanStatus::Cancelled => {
                    app_material::error()
                }
            };
            ui.colored_label(color, &result.message);
            ui.small(format!(
                "{} · {} · {} ms",
                result.status.as_str(),
                result.update_policy.as_str(),
                result.elapsed_milliseconds
            ));
            if let Some(updates) = &result.update_result {
                ui.collapsing("Definition update steps", |ui| {
                    for step in &updates.steps {
                        ui.colored_label(
                            update_status_color(step.status),
                            format!(
                                "{} · {} · {}",
                                step.component,
                                step.status.as_str(),
                                step.message
                            ),
                        );
                        if let Some(detail) = &step.detail {
                            ui.small(detail);
                        }
                        if !step.output.trim().is_empty() {
                            ui.collapsing(format!("{} output", step.component), |ui| {
                                ui.monospace(bounded_text(&step.output, 4_000));
                            });
                        }
                    }
                });
            }
            if let Some(reason) = &result.defender_skipped {
                ui.colored_label(app_material::warning(), reason);
            }
            if let Some(scan) = &result.defender_result {
                ui.colored_label(
                    defender_status_color(scan.status),
                    format!("Defender · {} · {}", scan.status.as_str(), scan.message),
                );
                ui.small(format!(
                    "Scan exit {:?} · signature update exit {:?} · {} ms",
                    scan.scan_exit_code, scan.signature_update_exit_code, scan.elapsed_milliseconds
                ));
                if scan.scan_already_in_progress {
                    ui.colored_label(
                        app_material::warning(),
                        "Defender reported that another scan was already in progress.",
                    );
                }
                if !scan.output.trim().is_empty() {
                    ui.collapsing("Defender output", |ui| {
                        ui.monospace(bounded_text(&scan.output, 8_000));
                    });
                }
            }
            if let Some(reason) = &result.clamav_skipped {
                ui.colored_label(app_material::warning(), reason);
            }
            if let Some(scan) = &result.clamav_result {
                ui.colored_label(
                    clamav_status_color(scan.status),
                    format!(
                        "ClamAV · {} · {} file(s) scanned · {} infected · {}",
                        scan.status.as_str(),
                        scan.summary.scanned_files,
                        scan.summary.infected_files,
                        scan.message
                    ),
                );
                ui.small(format!("Target: {}", scan.target_path));
                if !scan.summary.threats.is_empty() {
                    egui::ScrollArea::vertical()
                        .max_height(160.0)
                        .show(ui, |ui| {
                            for threat in scan.summary.threats.iter().take(100) {
                                ui.colored_label(
                                    app_material::warning(),
                                    format!("{} · {}", threat.virus, threat.path),
                                );
                            }
                        });
                    if scan.summary.threats.len() > 100 {
                        ui.small(format!(
                            "Showing 100 of {} retained ClamAV findings.",
                            scan.summary.threats.len()
                        ));
                    }
                }
                if scan.summary.infected_files > scan.summary.threats.len() as u64 {
                    ui.small(format!(
                        "Provider retained {} of {} infected-file records.",
                        scan.summary.threats.len(),
                        scan.summary.infected_files
                    ));
                }
            }
            if let Some(reason) = &result.yara_skipped {
                ui.colored_label(app_material::warning(), reason);
            }
            if let Some(scan) = &result.yara_result {
                ui.colored_label(
                    yara_status_color(scan.status),
                    format!(
                        "YARA-X · {} · {} match(es) · {}",
                        scan.status.as_str(),
                        scan.match_count,
                        scan.message
                    ),
                );
                ui.small(format!(
                    "Target: {} · engine {} · rules {} · exit {:?}",
                    scan.target_path, scan.engine_version, scan.rule_commit, scan.exit_code
                ));
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for finding in scan.findings.iter().take(100) {
                            ui.small(format!("{} · {}", finding.rule, finding.path));
                            if let Some(description) = &finding.description {
                                ui.small(description);
                            }
                        }
                    });
                if scan.findings.len() > 100 {
                    ui.small(format!(
                        "Showing 100 of {} retained matches.",
                        scan.findings.len()
                    ));
                }
                if scan.match_count > scan.findings.len() {
                    ui.small(format!(
                        "Provider retained {} of {} YARA-X matches.",
                        scan.findings.len(),
                        scan.match_count
                    ));
                }
            }
        }
    });
}

pub(super) fn poll(app: &mut UnifiedApp, context: &egui::Context) {
    if let Some(receiver) = &app.combined_scan_operations.pending_progress {
        while let Ok(progress) = receiver.try_recv() {
            app.combined_scan_operations.progress = Some(progress);
        }
    }
    let completion = poll_receiver(&app.combined_scan_operations.pending_scan, context);
    if let Some(result) = completion {
        let detail = {
            let operations = &mut app.combined_scan_operations;
            operations.pending_scan = None;
            operations.pending_progress = None;
            match result {
                Ok(result) => {
                    let detail = format!("{} · {}", result.status.as_str(), result.message);
                    operations.result = Some(result);
                    detail
                }
                Err(error) => {
                    operations.error = Some(error.clone());
                    error
                }
            }
        };
        app.record_automation_action("Windows Combined Security Scan", "Windows", &detail);
    }
    if let Some(result) = poll_receiver(&app.combined_scan_operations.pending_cancel, context) {
        let operations = &mut app.combined_scan_operations;
        operations.pending_cancel = None;
        if let Err(error) = result {
            operations.error = Some(error);
        }
    }
    if app.combined_scan_operations.is_running() {
        context.request_repaint_after(std::time::Duration::from_millis(100));
    }
}

fn poll_receiver<T>(
    receiver: &Option<Receiver<Result<T, String>>>,
    context: &egui::Context,
) -> Option<Result<T, String>> {
    match receiver.as_ref().map(Receiver::try_recv) {
        Some(Ok(result)) => Some(result),
        Some(Err(TryRecvError::Disconnected)) => Some(Err(
            "Combined security scan task stopped unexpectedly.".to_owned(),
        )),
        Some(Err(TryRecvError::Empty)) => {
            context.request_repaint_after(std::time::Duration::from_millis(100));
            None
        }
        None => None,
    }
}

fn update_status_color(status: app_core::definition_update::UpdateStepStatus) -> egui::Color32 {
    match status {
        app_core::definition_update::UpdateStepStatus::Success => app_material::success(),
        app_core::definition_update::UpdateStepStatus::Partial => app_material::warning(),
        app_core::definition_update::UpdateStepStatus::Failure
        | app_core::definition_update::UpdateStepStatus::Cancelled => app_material::error(),
    }
}

fn defender_status_color(status: app_core::defender_scan::DefenderScanStatus) -> egui::Color32 {
    match status {
        app_core::defender_scan::DefenderScanStatus::Success => app_material::success(),
        app_core::defender_scan::DefenderScanStatus::Partial => app_material::warning(),
        app_core::defender_scan::DefenderScanStatus::Failure
        | app_core::defender_scan::DefenderScanStatus::Cancelled => app_material::error(),
    }
}

fn clamav_status_color(status: app_core::clamav_scan::ClamAvStatus) -> egui::Color32 {
    match status {
        app_core::clamav_scan::ClamAvStatus::Success => app_material::success(),
        app_core::clamav_scan::ClamAvStatus::Partial => app_material::warning(),
        app_core::clamav_scan::ClamAvStatus::Failure
        | app_core::clamav_scan::ClamAvStatus::Cancelled => app_material::error(),
    }
}

fn yara_status_color(status: app_core::yara_scan::YaraScanStatus) -> egui::Color32 {
    match status {
        app_core::yara_scan::YaraScanStatus::Success => app_material::success(),
        app_core::yara_scan::YaraScanStatus::Partial => app_material::warning(),
        app_core::yara_scan::YaraScanStatus::Failure
        | app_core::yara_scan::YaraScanStatus::Cancelled => app_material::error(),
    }
}

fn bounded_text(value: &str, max_chars: usize) -> String {
    let mut characters = value.chars();
    let mut output = characters.by_ref().take(max_chars).collect::<String>();
    if characters.next().is_some() {
        output.push_str("\n… output truncated for display …");
    }
    output
}
