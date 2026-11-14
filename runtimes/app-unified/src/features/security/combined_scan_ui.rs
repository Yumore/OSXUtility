use crate::{UnifiedApp, loading, material_card};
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
    let language = app.preferences.language;
    let text = |key| crate::language::text(language, key);
    let can_start = !app.security_operation_running();
    let operations = &mut app.combined_scan_operations;
    ui.heading(text("combined_scan_title"));
    ui.label(text("combined_scan_description"));
    ui.small(text("combined_scan_defender_advisory"));
    material_card(ui, app.theme, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(
                &mut operations.engines[0],
                scan_engine_label(ScanEngine::Defender, language),
            );
            ui.checkbox(
                &mut operations.engines[1],
                scan_engine_label(ScanEngine::ClamAv, language),
            );
            ui.checkbox(
                &mut operations.engines[2],
                scan_engine_label(ScanEngine::YaraX, language),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(text("combined_scan_type"));
            ui.radio_value(
                &mut operations.scan_level,
                DefenderScanLevel::Default,
                scan_level_label(DefenderScanLevel::Default, language),
            );
            ui.radio_value(
                &mut operations.scan_level,
                DefenderScanLevel::Quick,
                scan_level_label(DefenderScanLevel::Quick, language),
            );
            ui.radio_value(
                &mut operations.scan_level,
                DefenderScanLevel::Full,
                scan_level_label(DefenderScanLevel::Full, language),
            );
            ui.radio_value(
                &mut operations.scan_level,
                DefenderScanLevel::Custom,
                scan_level_label(DefenderScanLevel::Custom, language),
            );
        });
        if operations.scan_level == DefenderScanLevel::Custom {
            ui.horizontal_wrapped(|ui| {
                ui.label(text("combined_scan_path"));
                ui.add(
                    egui::TextEdit::singleline(&mut operations.custom_path).desired_width(320.0),
                );
                if ui.button(text("combined_scan_choose_folder")).clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_title(text("combined_scan_choose_folder_title"))
                        .pick_folder()
                    {
                        operations.custom_path = path.display().to_string();
                    }
                }
            });
        } else {
            ui.small(text("combined_scan_level_note"));
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(text("combined_scan_update_policy"));
            ui.radio_value(
                &mut operations.update_policy,
                CombinedScanUpdatePolicy::LocalScan,
                text("combined_scan_local_definitions"),
            );
            ui.radio_value(
                &mut operations.update_policy,
                CombinedScanUpdatePolicy::UpdateThenScan,
                text("combined_scan_update_then_scan"),
            );
        });
        if operations.update_policy == CombinedScanUpdatePolicy::UpdateThenScan {
            ui.checkbox(
                &mut operations.defender_options.skip_signature_update,
                text("combined_scan_skip_defender_update"),
            );
            egui::ComboBox::from_id_salt("combined_scan_signature_source")
                .selected_text(signature_source_label(
                    &operations.signature_source,
                    language,
                ))
                .show_ui(ui, |ui| {
                    for source in ["Default", "UNC", "MMPC"] {
                        ui.selectable_value(
                            &mut operations.signature_source,
                            source.to_owned(),
                            signature_source_label(source, language),
                        );
                    }
                });
            if operations.signature_source.eq_ignore_ascii_case("UNC") {
                ui.horizontal_wrapped(|ui| {
                    ui.label(text("combined_scan_optional_unc"));
                    ui.add(
                        egui::TextEdit::singleline(&mut operations.unc_path).desired_width(320.0),
                    );
                });
            }
        }
        egui::CollapsingHeader::new(text("combined_scan_advanced_title"))
            .default_open(false)
            .show(ui, |ui| {
                if operations.scan_level == DefenderScanLevel::Custom {
                    ui.checkbox(
                        &mut operations.defender_options.boot_sector_scan,
                        text("combined_scan_boot_sectors"),
                    );
                    ui.checkbox(
                        &mut operations.defender_options.disable_remediation,
                        text("combined_scan_detection_only"),
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(text("combined_scan_cpu_limit"));
                    ui.add(
                        egui::DragValue::new(&mut operations.defender_options.cpu_throttling)
                            .range(0..=100),
                    );
                    ui.label(text("combined_scan_timeout_days"));
                    ui.add(
                        egui::DragValue::new(&mut operations.defender_options.timeout_days)
                            .range(0..=30),
                    );
                    ui.checkbox(
                        &mut operations.defender_options.return_hresult,
                        text("combined_scan_return_hresult"),
                    );
                });
            });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    can_start && !operations.is_running(),
                    egui::Button::new(text("combined_scan_start")),
                )
                .clicked()
            {
                operations.start_scan();
            }
            if ui
                .add_enabled(
                    operations.pending_scan.is_some() && operations.pending_cancel.is_none(),
                    egui::Button::new(text("combined_scan_cancel")),
                )
                .clicked()
            {
                operations.start_cancel();
            }
        });
        if operations.pending_scan.is_some() {
            let message = operations.progress.as_ref().map_or_else(
                || text("combined_scan_preparing").to_owned(),
                |progress| combined_progress_label(progress, language),
            );
            loading(ui, &message);
        }
        if operations.pending_cancel.is_some() {
            loading(ui, text("combined_scan_cancelling"));
        }
        if let Some(error) = &operations.error {
            ui.colored_label(app_material::error(), localize_fixed_error(error, language));
        }
        if let Some(result) = &operations.result {
            let color = match result.status {
                CombinedScanStatus::Success => app_material::success(),
                CombinedScanStatus::Partial => app_material::warning(),
                CombinedScanStatus::Failure | CombinedScanStatus::Cancelled => {
                    app_material::error()
                }
            };
            ui.colored_label(color, localize_combined_message(&result.message, language));
            ui.small(
                text("combined_scan_result_summary")
                    .replace("{status}", combined_status_label(result.status, language))
                    .replace(
                        "{policy}",
                        update_policy_label(result.update_policy, language),
                    )
                    .replace("{elapsed}", &result.elapsed_milliseconds.to_string()),
            );
            if let Some(updates) = &result.update_result {
                ui.collapsing(text("combined_scan_update_steps"), |ui| {
                    for step in &updates.steps {
                        ui.colored_label(
                            update_status_color(step.status),
                            text("combined_scan_update_step")
                                .replace(
                                    "{component}",
                                    &update_component_label(&step.component, language),
                                )
                                .replace(
                                    "{status}",
                                    update_step_status_label(step.status, language),
                                )
                                .replace("{message}", &step.message),
                        );
                        if let Some(detail) = &step.detail {
                            ui.small(detail);
                        }
                        if !step.output.trim().is_empty() {
                            ui.collapsing(
                                text("combined_scan_component_output").replace(
                                    "{component}",
                                    &update_component_label(&step.component, language),
                                ),
                                |ui| {
                                    ui.monospace(bounded_text(&step.output, 4_000, language));
                                },
                            );
                        }
                    }
                });
            }
            if let Some(reason) = &result.defender_skipped {
                ui.colored_label(
                    app_material::warning(),
                    localize_skipped_reason(reason, ScanEngine::Defender, language),
                );
            }
            if let Some(scan) = &result.defender_result {
                ui.colored_label(
                    defender_status_color(scan.status),
                    text("combined_scan_defender_result")
                        .replace(
                            "{engine}",
                            scan_engine_label(ScanEngine::Defender, language),
                        )
                        .replace("{status}", defender_status_label(scan.status, language))
                        .replace("{message}", &scan.message),
                );
                ui.small(
                    text("combined_scan_defender_summary")
                        .replace("{scan_exit}", &format!("{:?}", scan.scan_exit_code))
                        .replace(
                            "{signature_exit}",
                            &format!("{:?}", scan.signature_update_exit_code),
                        )
                        .replace("{elapsed}", &scan.elapsed_milliseconds.to_string()),
                );
                if scan.scan_already_in_progress {
                    ui.colored_label(
                        app_material::warning(),
                        text("combined_scan_defender_already_running"),
                    );
                }
                if !scan.output.trim().is_empty() {
                    ui.collapsing(text("combined_scan_defender_output"), |ui| {
                        ui.monospace(bounded_text(&scan.output, 8_000, language));
                    });
                }
            }
            if let Some(reason) = &result.clamav_skipped {
                ui.colored_label(
                    app_material::warning(),
                    localize_skipped_reason(reason, ScanEngine::ClamAv, language),
                );
            }
            if let Some(scan) = &result.clamav_result {
                ui.colored_label(
                    clamav_status_color(scan.status),
                    text("combined_scan_clamav_result")
                        .replace("{status}", clamav_status_label(scan.status, language))
                        .replace("{scanned}", &scan.summary.scanned_files.to_string())
                        .replace("{infected}", &scan.summary.infected_files.to_string())
                        .replace("{message}", &scan.message),
                );
                ui.small(text("combined_scan_target").replace("{path}", &scan.target_path));
                if !scan.summary.threats.is_empty() {
                    egui::ScrollArea::vertical()
                        .max_height(160.0)
                        .show(ui, |ui| {
                            for threat in scan.summary.threats.iter().take(100) {
                                ui.colored_label(
                                    app_material::warning(),
                                    text("combined_scan_clamav_threat")
                                        .replace("{virus}", &threat.virus)
                                        .replace("{path}", &threat.path),
                                );
                            }
                        });
                    if scan.summary.threats.len() > 100 {
                        ui.small(
                            text("combined_scan_clamav_findings_limited")
                                .replace("{total}", &scan.summary.threats.len().to_string()),
                        );
                    }
                }
                if scan.summary.infected_files > scan.summary.threats.len() as u64 {
                    ui.small(
                        text("combined_scan_clamav_provider_count")
                            .replace("{shown}", &scan.summary.threats.len().to_string())
                            .replace("{total}", &scan.summary.infected_files.to_string()),
                    );
                }
            }
            if let Some(reason) = &result.yara_skipped {
                ui.colored_label(
                    app_material::warning(),
                    localize_skipped_reason(reason, ScanEngine::YaraX, language),
                );
            }
            if let Some(scan) = &result.yara_result {
                ui.colored_label(
                    yara_status_color(scan.status),
                    text("combined_scan_yara_result")
                        .replace("{status}", yara_status_label(scan.status, language))
                        .replace("{matches}", &scan.match_count.to_string())
                        .replace("{message}", &scan.message),
                );
                ui.small(
                    text("combined_scan_yara_summary")
                        .replace("{path}", &scan.target_path)
                        .replace("{engine}", &scan.engine_version)
                        .replace("{rules}", &scan.rule_commit)
                        .replace("{exit}", &format!("{:?}", scan.exit_code)),
                );
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for finding in scan.findings.iter().take(100) {
                            ui.small(
                                text("combined_scan_yara_finding")
                                    .replace("{rule}", &finding.rule)
                                    .replace("{path}", &finding.path),
                            );
                            if let Some(description) = &finding.description {
                                ui.small(description);
                            }
                        }
                    });
                if scan.findings.len() > 100 {
                    ui.small(
                        text("combined_scan_yara_findings_limited")
                            .replace("{total}", &scan.findings.len().to_string()),
                    );
                }
                if scan.match_count > scan.findings.len() {
                    ui.small(
                        text("combined_scan_yara_provider_count")
                            .replace("{shown}", &scan.findings.len().to_string())
                            .replace("{total}", &scan.match_count.to_string()),
                    );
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

fn bounded_text(value: &str, max_chars: usize, language: crate::language::Language) -> String {
    let mut characters = value.chars();
    let mut output = characters.by_ref().take(max_chars).collect::<String>();
    if characters.next().is_some() {
        output.push('\n');
        output.push_str(crate::language::text(
            language,
            "combined_scan_output_truncated",
        ));
    }
    output
}

fn scan_engine_label(engine: ScanEngine, language: crate::language::Language) -> &'static str {
    let key = match engine {
        ScanEngine::Defender => "engine_scan_defender",
        ScanEngine::ClamAv => "engine_scan_clamav",
        ScanEngine::YaraX => "engine_scan_yarax",
    };
    crate::language::text(language, key)
}

fn scan_level_label(level: DefenderScanLevel, language: crate::language::Language) -> &'static str {
    let key = match level {
        DefenderScanLevel::Default => "combined_scan_level_default",
        DefenderScanLevel::Quick => "combined_scan_level_quick",
        DefenderScanLevel::Full => "combined_scan_level_full",
        DefenderScanLevel::Custom => "combined_scan_level_custom",
    };
    crate::language::text(language, key)
}

fn signature_source_label(source: &str, language: crate::language::Language) -> String {
    let key = match source {
        "Default" => Some("definitions_source_default"),
        "UNC" => Some("definitions_source_unc"),
        "MMPC" => Some("definitions_source_mmpc"),
        _ => None,
    };
    key.map(|key| crate::language::text(language, key).to_owned())
        .unwrap_or_else(|| source.to_owned())
}

fn update_policy_label(
    policy: CombinedScanUpdatePolicy,
    language: crate::language::Language,
) -> &'static str {
    let key = match policy {
        CombinedScanUpdatePolicy::LocalScan => "combined_scan_local_definitions",
        CombinedScanUpdatePolicy::UpdateThenScan => "combined_scan_update_then_scan",
    };
    crate::language::text(language, key)
}

fn combined_status_label(
    status: CombinedScanStatus,
    language: crate::language::Language,
) -> &'static str {
    let key = match status {
        CombinedScanStatus::Success => "definitions_status_success",
        CombinedScanStatus::Partial => "definitions_status_partial",
        CombinedScanStatus::Failure => "definitions_status_failure",
        CombinedScanStatus::Cancelled => "definitions_status_cancelled",
    };
    crate::language::text(language, key)
}

fn update_step_status_label(
    status: app_core::definition_update::UpdateStepStatus,
    language: crate::language::Language,
) -> &'static str {
    let key = match status {
        app_core::definition_update::UpdateStepStatus::Success => "definitions_status_success",
        app_core::definition_update::UpdateStepStatus::Partial => "definitions_status_partial",
        app_core::definition_update::UpdateStepStatus::Failure => "definitions_status_failure",
        app_core::definition_update::UpdateStepStatus::Cancelled => "definitions_status_cancelled",
    };
    crate::language::text(language, key)
}

fn defender_status_label(
    status: app_core::defender_scan::DefenderScanStatus,
    language: crate::language::Language,
) -> &'static str {
    let key = match status {
        app_core::defender_scan::DefenderScanStatus::Success => "definitions_status_success",
        app_core::defender_scan::DefenderScanStatus::Partial => "definitions_status_partial",
        app_core::defender_scan::DefenderScanStatus::Failure => "definitions_status_failure",
        app_core::defender_scan::DefenderScanStatus::Cancelled => "definitions_status_cancelled",
    };
    crate::language::text(language, key)
}

fn clamav_status_label(
    status: app_core::clamav_scan::ClamAvStatus,
    language: crate::language::Language,
) -> &'static str {
    let key = match status {
        app_core::clamav_scan::ClamAvStatus::Success => "definitions_status_success",
        app_core::clamav_scan::ClamAvStatus::Partial => "definitions_status_partial",
        app_core::clamav_scan::ClamAvStatus::Failure => "definitions_status_failure",
        app_core::clamav_scan::ClamAvStatus::Cancelled => "definitions_status_cancelled",
    };
    crate::language::text(language, key)
}

fn yara_status_label(
    status: app_core::yara_scan::YaraScanStatus,
    language: crate::language::Language,
) -> &'static str {
    let key = match status {
        app_core::yara_scan::YaraScanStatus::Success => "definitions_status_success",
        app_core::yara_scan::YaraScanStatus::Partial => "definitions_status_partial",
        app_core::yara_scan::YaraScanStatus::Failure => "definitions_status_failure",
        app_core::yara_scan::YaraScanStatus::Cancelled => "definitions_status_cancelled",
    };
    crate::language::text(language, key)
}

fn update_component_label(component: &str, language: crate::language::Language) -> String {
    let key = match component {
        "ClamAVRuntimeUpdate" => Some("definitions_component_clamav_runtime"),
        "YaraXRuntimeUpdate" => Some("definitions_component_yarax_runtime"),
        "YaraXRulesUpdate" => Some("definitions_component_yarax_rules"),
        "ClamAVUpdate" => Some("definitions_component_clamav_signatures"),
        "DefenderSignatureUpdate" => Some("definitions_component_defender_signatures"),
        _ => None,
    };
    key.map(|key| crate::language::text(language, key).to_owned())
        .unwrap_or_else(|| component.to_owned())
}

fn localize_skipped_reason(
    reason: &str,
    engine: ScanEngine,
    language: crate::language::Language,
) -> String {
    let prefix = format!("{} 未就绪，已跳过：", engine.as_str());
    let Some(details) = reason.strip_prefix(&prefix) else {
        return reason.to_owned();
    };
    crate::language::text(language, "combined_scan_engine_skipped")
        .replace("{engine}", scan_engine_label(engine, language))
        .replace("{details}", details)
}

fn combined_progress_label(
    progress: &CombinedScanProgress,
    language: crate::language::Language,
) -> String {
    let engine = scan_engine_label(progress.engine, language);
    let stage = match progress.stage.as_str() {
        "检查就绪" => crate::language::text(language, "combined_scan_stage_readiness"),
        "已跳过" => crate::language::text(language, "combined_scan_stage_skipped"),
        "扫描中" => crate::language::text(language, "combined_scan_stage_scanning"),
        "扫描完成" => crate::language::text(language, "combined_scan_stage_complete"),
        _ => &progress.stage,
    };
    let message = match progress.stage.as_str() {
        "检查就绪" => crate::language::text(language, "combined_scan_progress_checking")
            .replace("{engine}", engine),
        "扫描中" => crate::language::text(language, "combined_scan_progress_scanning")
            .replace("{engine}", engine),
        "已跳过" => localize_skipped_reason(&progress.message, progress.engine, language),
        "扫描完成" => progress
            .message
            .strip_prefix(&format!("{}：", progress.engine.as_str()))
            .and_then(|message| message.strip_suffix('。'))
            .map(|message| {
                crate::language::text(language, "combined_scan_progress_completed")
                    .replace("{engine}", engine)
                    .replace("{message}", message)
            })
            .unwrap_or_else(|| progress.message.clone()),
        _ => progress.message.clone(),
    };
    crate::language::text(language, "combined_scan_progress_summary")
        .replace("{engine}", engine)
        .replace("{stage}", stage)
        .replace("{completed}", &progress.completed.to_string())
        .replace("{total}", &progress.total.to_string())
        .replace("{message}", &message)
}

fn localize_combined_message(message: &str, language: crate::language::Language) -> &str {
    let key = match message {
        "扫描完成，所选引擎均正常结束。" => "combined_scan_message_success",
        "扫描部分完成；部分引擎跳过、失败或更新不完整，详见逐项结果。" => {
            "combined_scan_message_partial"
        }
        "扫描失败；没有引擎成功完成，请查看各引擎状态。" => {
            "combined_scan_message_failure"
        }
        "扫描已取消，未继续启动后续引擎。" => "combined_scan_message_cancelled",
        "联合查杀在更新阶段取消；扫描没有启动。" => {
            "combined_scan_message_update_cancelled"
        }
        _ => return message,
    };
    crate::language::text(language, key)
}

fn localize_fixed_error(error: &str, language: crate::language::Language) -> &str {
    let key = match error {
        "Select at least one scan engine." => "combined_scan_error_select_engine",
        "Choose a path for the custom scan." => "combined_scan_error_custom_path",
        "Combined Defender/ClamAV/YARA-X scanning is available on Windows only." => {
            "combined_scan_error_windows_only"
        }
        "Combined security scan task stopped unexpectedly." => "combined_scan_error_stopped",
        _ => return error,
    };
    crate::language::text(language, key)
}
