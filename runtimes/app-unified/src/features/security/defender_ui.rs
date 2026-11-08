use crate::{loading, material_card, UnifiedApp};
use app_core::cancellation::CancellationToken;
use app_core::defender_management::{
    DefenderManagementCommand, DefenderManagementRequest, DefenderManagementResult,
};
use app_core::defender_scan::{
    DefenderScanLevel, DefenderScanOptions, DefenderScanResult, DefenderScanStatus,
};
use eframe::egui;
#[cfg(windows)]
use std::sync::mpsc;
use std::sync::mpsc::{Receiver, TryRecvError};

pub struct Operations {
    scan_level: DefenderScanLevel,
    custom_path: String,
    scan_options: DefenderScanOptions,
    scan_result: Option<DefenderScanResult>,
    scan_error: Option<String>,
    scan_label: &'static str,
    pending_scan: Option<Receiver<Result<DefenderScanResult, String>>>,
    pending_cancel: Option<Receiver<Result<DefenderScanResult, String>>>,
    cancel_error: Option<String>,
    management_command: DefenderManagementCommand,
    management_target_path: String,
    management_threat_name: String,
    management_restore_all: bool,
    management_restore_location: String,
    management_definition_action: String,
    management_dlp_trace: bool,
    management_support_location: String,
    management_apply: bool,
    management_confirmation: String,
    management_result: Option<DefenderManagementResult>,
    management_error: Option<String>,
    pending_management: Option<Receiver<Result<DefenderManagementResult, String>>>,
    management_cancellation: Option<CancellationToken>,
    #[cfg(windows)]
    scanner: app_integration::WindowsDefenderScanner,
}

impl Default for Operations {
    fn default() -> Self {
        Self {
            scan_level: DefenderScanLevel::Quick,
            custom_path: String::new(),
            scan_options: DefenderScanOptions::default(),
            scan_result: None,
            scan_error: None,
            scan_label: "Scan",
            pending_scan: None,
            pending_cancel: None,
            cancel_error: None,
            management_command: DefenderManagementCommand::CheckExclusion,
            management_target_path: String::new(),
            management_threat_name: String::new(),
            management_restore_all: false,
            management_restore_location: String::new(),
            management_definition_action: String::new(),
            management_dlp_trace: false,
            management_support_location: String::new(),
            management_apply: false,
            management_confirmation: String::new(),
            management_result: None,
            management_error: None,
            pending_management: None,
            management_cancellation: None,
            #[cfg(windows)]
            scanner: app_integration::WindowsDefenderScanner::default(),
        }
    }
}

impl Operations {
    pub(super) fn is_running(&self) -> bool {
        self.pending_scan.is_some()
            || self.pending_cancel.is_some()
            || self.pending_management.is_some()
    }

    fn start_scan(&mut self) {
        if self.is_running()
            || (self.scan_level == DefenderScanLevel::Custom && self.custom_path.trim().is_empty())
        {
            return;
        }
        let request = self.scan_request();
        self.start_scan_request(request, "Scan");
    }

    fn start_scan_request(
        &mut self,
        request: app_core::defender_scan::DefenderScanRequest,
        label: &'static str,
    ) {
        #[cfg(windows)]
        {
            let scanner = self.scanner.clone();
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let result = scanner.scan(&request).map_err(|error| error.to_string());
                let _ = sender.send(result);
            });
            self.pending_scan = Some(receiver);
            self.scan_result = None;
            self.scan_error = None;
            self.cancel_error = None;
            self.scan_label = label;
        }
        #[cfg(not(windows))]
        {
            let _ = (request, label);
            self.scan_error =
                Some("Microsoft Defender operations are available only on Windows.".to_owned());
        }
    }

    fn scan_request(&self) -> app_core::defender_scan::DefenderScanRequest {
        let custom = self.scan_level == DefenderScanLevel::Custom;
        app_core::defender_scan::DefenderScanRequest {
            level: self.scan_level,
            custom_path: custom.then(|| self.custom_path.trim().to_owned()),
            boot_sector_scan: custom && self.scan_options.boot_sector_scan,
            cpu_throttling: self.scan_options.cpu_throttling,
            disable_remediation: custom && self.scan_options.disable_remediation,
            return_hresult: self.scan_options.return_hresult,
            timeout_days: self.scan_options.timeout_days,
            skip_signature_update: self.scan_options.skip_signature_update,
            signature_source: self.scan_options.signature_source.clone(),
            unc_path: self
                .scan_options
                .signature_source
                .eq_ignore_ascii_case("UNC")
                .then(|| self.scan_options.unc_path.clone())
                .flatten()
                .filter(|path| !path.trim().is_empty()),
        }
    }

    fn start_signature_update(&mut self) {
        if self.is_running() {
            return;
        }
        let source = self.scan_options.signature_source.clone();
        let unc_path = self
            .scan_options
            .signature_source
            .eq_ignore_ascii_case("UNC")
            .then(|| self.scan_options.unc_path.clone())
            .flatten()
            .filter(|path| !path.trim().is_empty());
        #[cfg(windows)]
        {
            let scanner = self.scanner.clone();
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let result = scanner
                    .update_signatures(&source, unc_path.as_deref())
                    .map_err(|error| error.to_string());
                let _ = sender.send(result);
            });
            self.pending_scan = Some(receiver);
            self.scan_result = None;
            self.scan_error = None;
            self.cancel_error = None;
            self.scan_label = "Signature update";
        }
        #[cfg(not(windows))]
        {
            let _ = (source, unc_path);
            self.scan_error =
                Some("Microsoft Defender operations are available only on Windows.".to_owned());
        }
    }

    fn start_cancel(&mut self) {
        if self.pending_scan.is_none() || self.scan_label != "Scan" || self.pending_cancel.is_some()
        {
            return;
        }
        #[cfg(windows)]
        {
            let scanner = self.scanner.clone();
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let result = scanner.cancel().map_err(|error| error.to_string());
                let _ = sender.send(result);
            });
            self.pending_cancel = Some(receiver);
            self.cancel_error = None;
        }
    }

    fn management_request(&self) -> DefenderManagementRequest {
        let text = |value: &str| (!value.trim().is_empty()).then(|| value.trim().to_owned());
        let (
            target_path,
            threat_name,
            restore_all,
            restore_location,
            definition_action,
            dlp_trace,
            support_log_location,
        ) = match self.management_command {
            DefenderManagementCommand::CheckExclusion | DefenderManagementCommand::TrustCheck => (
                text(&self.management_target_path),
                None,
                false,
                None,
                None,
                false,
                None,
            ),
            DefenderManagementCommand::CollectDiagnostics => (
                None,
                None,
                false,
                None,
                None,
                self.management_dlp_trace,
                text(&self.management_support_location),
            ),
            DefenderManagementCommand::RestoreQuarantine => (
                text(&self.management_target_path),
                text(&self.management_threat_name),
                self.management_restore_all,
                text(&self.management_restore_location),
                None,
                false,
                None,
            ),
            DefenderManagementCommand::RemoveDefinitions => (
                None,
                None,
                false,
                None,
                text(&self.management_definition_action),
                false,
                None,
            ),
            _ => (None, None, false, None, None, false, None),
        };
        DefenderManagementRequest {
            command: Some(self.management_command),
            target_path,
            threat_name,
            restore_all,
            restore_location,
            definition_action,
            dlp_trace,
            support_log_location,
            apply: self.management_apply,
            confirmation_phrase: text(&self.management_confirmation),
        }
    }

    fn start_management(&mut self) {
        if self.is_running() {
            return;
        }
        let request = self.management_request();
        if let Err(error) = request.validate_and_build_arguments() {
            self.management_error = Some(error.to_string());
            return;
        }
        #[cfg(windows)]
        {
            let provider = app_integration::WindowsDefenderManagement;
            let cancellation = CancellationToken::default();
            let worker_cancellation = cancellation.clone();
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let result = provider
                    .execute(&request, &worker_cancellation)
                    .map_err(|error| error.to_string());
                let _ = sender.send(result);
            });
            self.pending_management = Some(receiver);
            self.management_cancellation = Some(cancellation);
            self.management_result = None;
            self.management_error = None;
            self.management_apply = false;
            self.management_confirmation.clear();
        }
        #[cfg(not(windows))]
        {
            self.management_error =
                Some("Microsoft Defender management is available only on Windows.".to_owned());
        }
    }
}

pub(super) fn show_operations(app: &mut UnifiedApp, ui: &mut egui::Ui) {
    let can_start = !app.security_operation_running();
    let operations = &mut app.defender_operations;
    ui.heading("Microsoft Defender scans and management");
    ui.label("Scanning and signature updates require Windows administrator permission. Management commands are validated by the shared Rust provider; state-changing commands require explicit confirmation.");
    material_card(ui, app.theme, |ui| {
        ui.heading("Scan and signature update");
        egui::ComboBox::from_id_salt("defender_scan_level")
            .selected_text(operations.scan_level.as_str())
            .show_ui(ui, |ui| {
                for level in [
                    DefenderScanLevel::Default,
                    DefenderScanLevel::Quick,
                    DefenderScanLevel::Full,
                    DefenderScanLevel::Custom,
                ] {
                    ui.selectable_value(&mut operations.scan_level, level, level.as_str());
                }
            });
        if operations.scan_level == DefenderScanLevel::Custom {
            ui.horizontal_wrapped(|ui| {
                ui.label("Scan path");
                ui.add(
                    egui::TextEdit::singleline(&mut operations.custom_path).desired_width(320.0),
                );
                if ui.button("Choose folder").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_title("Choose Defender scan directory")
                        .pick_folder()
                    {
                        operations.custom_path = path.display().to_string();
                    }
                }
            });
            ui.checkbox(
                &mut operations.scan_options.boot_sector_scan,
                "Scan boot sector",
            );
            ui.checkbox(
                &mut operations.scan_options.disable_remediation,
                "Detect only; do not automatically remediate threats",
            );
        }
        ui.checkbox(
            &mut operations.scan_options.skip_signature_update,
            "Skip security intelligence update before scan",
        );
        egui::ComboBox::from_id_salt("defender_signature_source")
            .selected_text(&operations.scan_options.signature_source)
            .show_ui(ui, |ui| {
                for source in ["Default", "UNC", "MMPC"] {
                    ui.selectable_value(
                        &mut operations.scan_options.signature_source,
                        source.to_owned(),
                        source,
                    );
                }
            });
        if operations
            .scan_options
            .signature_source
            .eq_ignore_ascii_case("UNC")
        {
            ui.horizontal_wrapped(|ui| {
                ui.label("Optional UNC path");
                ui.add(
                    egui::TextEdit::singleline(
                        operations
                            .scan_options
                            .unc_path
                            .get_or_insert_with(String::new),
                    )
                    .desired_width(320.0),
                );
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("CPU throttle 0–100");
            ui.add(
                egui::DragValue::new(&mut operations.scan_options.cpu_throttling).range(0..=100),
            );
            ui.label("Timeout days 0–30");
            ui.add(egui::DragValue::new(&mut operations.scan_options.timeout_days).range(0..=30));
            ui.checkbox(
                &mut operations.scan_options.return_hresult,
                "Return HRESULT",
            );
        });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    can_start
                        && !operations.is_running()
                        && (operations.scan_level != DefenderScanLevel::Custom
                            || !operations.custom_path.trim().is_empty()),
                    egui::Button::new("Start scan"),
                )
                .clicked()
            {
                operations.start_scan();
            }
            if ui
                .add_enabled(
                    can_start && !operations.is_running(),
                    egui::Button::new("Update signatures only"),
                )
                .clicked()
            {
                operations.start_signature_update();
            }
            if ui
                .add_enabled(
                    operations.pending_scan.is_some()
                        && operations.scan_label == "Scan"
                        && operations.pending_cancel.is_none(),
                    egui::Button::new("Cancel scan"),
                )
                .clicked()
            {
                operations.start_cancel();
            }
        });
        if operations.pending_scan.is_some() {
            loading(
                ui,
                if operations.scan_label == "Scan" {
                    "Microsoft Defender scan is running..."
                } else {
                    "Updating Microsoft Defender signatures..."
                },
            );
        }
        if operations.pending_cancel.is_some() {
            loading(ui, "Requesting scan cancellation...");
        }
        if let Some(error) = &operations.cancel_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(result) = &operations.scan_result {
            let color = match result.status {
                DefenderScanStatus::Success => app_material::success(),
                DefenderScanStatus::Partial => app_material::warning(),
                DefenderScanStatus::Failure | DefenderScanStatus::Cancelled => {
                    app_material::error()
                }
            };
            ui.colored_label(color, &result.message);
            ui.small(format!(
                "{} · {} ms · signature exit {:?} · scan exit {:?}",
                result.status.as_str(),
                result.elapsed_milliseconds,
                result.signature_update_exit_code,
                result.scan_exit_code
            ));
            if !result.output.trim().is_empty() {
                let output = bounded_output(&result.output, 12_000);
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .show(ui, |ui| ui.monospace(output));
            }
        }
        if let Some(error) = &operations.scan_error {
            ui.colored_label(app_material::error(), error);
        }
    });

    ui.add_space(12.0);
    material_card(ui, app.theme, |ui| {
        ui.heading("Defender management commands");
        egui::ComboBox::from_id_salt("defender_management_command")
            .selected_text(operations.management_command.as_str())
            .show_ui(ui, |ui| {
                for command in management_commands() {
                    ui.selectable_value(
                        &mut operations.management_command,
                        command,
                        command.as_str(),
                    );
                }
            });
        match operations.management_command {
            DefenderManagementCommand::CheckExclusion | DefenderManagementCommand::TrustCheck => {
                labeled_text(ui, "Target path", &mut operations.management_target_path);
                if operations.management_command == DefenderManagementCommand::TrustCheck {
                    ui.small("TrustCheck requires an existing file; Windows environment variables are expanded by the provider.");
                }
            }
            DefenderManagementCommand::CollectDiagnostics => {
                ui.checkbox(
                    &mut operations.management_dlp_trace,
                    "Include DLP trace in collected diagnostics",
                );
                labeled_text(
                    ui,
                    "Optional support log location",
                    &mut operations.management_support_location,
                );
            }
            DefenderManagementCommand::RestoreQuarantine => {
                labeled_text(
                    ui,
                    "Threat name (or use file path)",
                    &mut operations.management_threat_name,
                );
                labeled_text(
                    ui,
                    "Quarantined file path (or use threat name)",
                    &mut operations.management_target_path,
                );
                ui.checkbox(
                    &mut operations.management_restore_all,
                    "Restore all items for this threat name",
                );
                labeled_text(
                    ui,
                    "Optional restore location",
                    &mut operations.management_restore_location,
                );
            }
            DefenderManagementCommand::RemoveDefinitions => {
                egui::ComboBox::from_id_salt("defender_definition_action")
                    .selected_text(if operations.management_definition_action.is_empty() {
                        "Default"
                    } else {
                        &operations.management_definition_action
                    })
                    .show_ui(ui, |ui| {
                        for action in ["", "All", "DynamicSignatures", "Engine"] {
                            ui.selectable_value(
                                &mut operations.management_definition_action,
                                action.to_owned(),
                                if action.is_empty() { "Default" } else { action },
                            );
                        }
                    });
            }
            _ => {}
        }
        let modifies = operations.management_command.modifies_state();
        if modifies {
            ui.separator();
            ui.colored_label(app_material::error(), "This command changes Defender state or writes diagnostic data. Review the command and its target before execution.");
            ui.checkbox(
                &mut operations.management_apply,
                "I reviewed this action and authorize it",
            );
            labeled_text(
                ui,
                "Confirmation phrase (DEFENDER-MANAGE)",
                &mut operations.management_confirmation,
            );
        }
        let authorized = !modifies
            || (operations.management_apply
                && operations.management_confirmation == "DEFENDER-MANAGE");
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    can_start && !operations.is_running() && authorized,
                    egui::Button::new(if modifies {
                        "Run confirmed command"
                    } else {
                        "Run read-only command"
                    }),
                )
                .clicked()
            {
                operations.start_management();
            }
            if operations.pending_management.is_some() && ui.button("Cancel command").clicked() {
                if let Some(cancellation) = &operations.management_cancellation {
                    cancellation.cancel();
                }
            }
        });
        if operations.pending_management.is_some() {
            loading(ui, "Running Defender management command...");
        }
        if let Some(error) = &operations.management_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(result) = &operations.management_result {
            let success = result.exit_code == Some(0) && !result.timed_out && !result.cancelled;
            ui.colored_label(
                if success {
                    app_material::success()
                } else {
                    app_material::error()
                },
                format!(
                    "{} · exit {:?} · {} ms{}{}",
                    result.command.as_str(),
                    result.exit_code,
                    result.elapsed.as_millis(),
                    if result.timed_out {
                        " · timed out"
                    } else {
                        ""
                    },
                    if result.cancelled {
                        " · cancelled"
                    } else {
                        ""
                    }
                ),
            );
            if !result.output.trim().is_empty() {
                let output = bounded_output(&result.output, 12_000);
                egui::ScrollArea::vertical()
                    .max_height(240.0)
                    .show(ui, |ui| ui.monospace(output));
            }
        }
    });
}

pub(super) fn poll(app: &mut UnifiedApp, context: &egui::Context) {
    let mut scan_completion = None;
    if let Some(receiver) = &app.defender_operations.pending_scan {
        match receiver.try_recv() {
            Ok(result) => scan_completion = Some(result),
            Err(TryRecvError::Disconnected) => {
                scan_completion = Some(Err("Defender operation stopped unexpectedly.".to_owned()))
            }
            Err(TryRecvError::Empty) => {
                context.request_repaint_after(std::time::Duration::from_millis(100))
            }
        }
    }
    if let Some(result) = scan_completion {
        let (action, detail) = {
            let operations = &mut app.defender_operations;
            let label = operations.scan_label;
            operations.pending_scan = None;
            match result {
                Ok(result) => {
                    let detail = format!(
                        "{} · {} · {}",
                        result.status.as_str(),
                        result.level.as_str(),
                        result.message
                    );
                    operations.scan_result = Some(result);
                    (
                        if label == "Scan" {
                            "Microsoft Defender Scan"
                        } else {
                            "Microsoft Defender Signature Update"
                        },
                        detail,
                    )
                }
                Err(error) => {
                    operations.scan_error = Some(error.clone());
                    ("Microsoft Defender Operation", error)
                }
            }
        };
        app.record_automation_action(action, "Windows", &detail);
    }
    let mut cancel_completion = None;
    if let Some(receiver) = &app.defender_operations.pending_cancel {
        match receiver.try_recv() {
            Ok(result) => cancel_completion = Some(result),
            Err(TryRecvError::Disconnected) => {
                cancel_completion = Some(Err(
                    "Defender cancel request stopped unexpectedly.".to_owned()
                ))
            }
            Err(TryRecvError::Empty) => {
                context.request_repaint_after(std::time::Duration::from_millis(100))
            }
        }
    }
    if let Some(result) = cancel_completion {
        let operations = &mut app.defender_operations;
        operations.pending_cancel = None;
        if let Err(error) = result {
            operations.cancel_error = Some(error);
        }
    }
    let mut management_completion = None;
    if let Some(receiver) = &app.defender_operations.pending_management {
        match receiver.try_recv() {
            Ok(result) => management_completion = Some(result),
            Err(TryRecvError::Disconnected) => {
                management_completion = Some(Err(
                    "Defender management command stopped unexpectedly.".to_owned(),
                ))
            }
            Err(TryRecvError::Empty) => {
                context.request_repaint_after(std::time::Duration::from_millis(100))
            }
        }
    }
    if let Some(result) = management_completion {
        let detail = {
            let operations = &mut app.defender_operations;
            operations.pending_management = None;
            operations.management_cancellation = None;
            match result {
                Ok(result) => {
                    let success =
                        result.exit_code == Some(0) && !result.timed_out && !result.cancelled;
                    let detail = format!(
                        "{} · {} · exit {:?}{}{}",
                        result.command.as_str(),
                        if success {
                            "completed"
                        } else {
                            "failed or cancelled"
                        },
                        result.exit_code,
                        if result.timed_out {
                            " · timed out"
                        } else {
                            ""
                        },
                        if result.cancelled {
                            " · cancelled"
                        } else {
                            ""
                        }
                    );
                    operations.management_result = Some(result);
                    detail
                }
                Err(error) => {
                    operations.management_error = Some(error.clone());
                    error
                }
            }
        };
        app.record_automation_action("Microsoft Defender Management", "Windows", &detail);
    }
}

fn management_commands() -> [DefenderManagementCommand; 12] {
    [
        DefenderManagementCommand::CheckExclusion,
        DefenderManagementCommand::ValidateMapsConnection,
        DefenderManagementCommand::TrustCheck,
        DefenderManagementCommand::ListDynamicSignatures,
        DefenderManagementCommand::ListCustomAsr,
        DefenderManagementCommand::DisplayEcsConnection,
        DefenderManagementCommand::ListQuarantine,
        DefenderManagementCommand::Osca,
        DefenderManagementCommand::CollectDiagnostics,
        DefenderManagementCommand::RestoreQuarantine,
        DefenderManagementCommand::RemoveDefinitions,
        DefenderManagementCommand::EnableAntivirus,
    ]
}

fn labeled_text(ui: &mut egui::Ui, label: &str, value: &mut String) {
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        ui.add(egui::TextEdit::singleline(value).desired_width(320.0));
    });
}

fn bounded_output(value: &str, limit: usize) -> String {
    let mut output = value.chars().take(limit).collect::<String>();
    if value.chars().count() > limit {
        output.push_str("\n… output truncated");
    }
    output
}
