use crate::{loading, material_card, platform, security, UnifiedApp};
use app_core::defender_status::DefenderStatus;
use eframe::egui;
use std::sync::mpsc;

impl UnifiedApp {
    pub(super) fn show_security(&mut self, ui: &mut egui::Ui) {
        if cfg!(windows) {
            self.show_defender_status(ui);
            ui.separator();
        }
        ui.heading("ClamAV security");
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    platform::freshclam_executable().is_some()
                        && self.pending_signature_update.is_none()
                        && self.pending_security_scan.is_none()
                        && self.pending_quarantine.is_none()
                        && self.confirm_quarantine.is_none(),
                    egui::Button::new("Update official signatures"),
                )
                .clicked()
            {
                self.start_signature_update();
            }
            if platform::freshclam_executable().is_none() {
                ui.small("Install freshclam to update official signatures.");
            }
        });
        if self.pending_signature_update.is_some() {
            loading(ui, "Updating ClamAV signatures...");
        }
        if let Some(error) = &self.signature_update_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(report) = &self.signature_update {
            ui.colored_label(
                app_material::success(),
                format!(
                    "Official signatures available at {}",
                    report.database.display()
                ),
            );
            if report.truncated {
                ui.colored_label(
                    app_material::warning(),
                    "FreshClam output was truncated at 2 MiB per stream.",
                );
            }
            egui::ScrollArea::vertical()
                .max_height(120.0)
                .show(ui, |ui| ui.monospace(&report.output));
        }
        ui.add_space(12.0);
        ui.heading("Scan target");
        ui.label("Scan a file or a directory with an installed ClamAV engine.");
        material_card(ui, self.theme, |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.scan_path)
                    .hint_text("Absolute file or directory path"),
            );
            let ready = self.pending_security_scan.is_none()
                && self.pending_signature_update.is_none()
                && self.pending_quarantine.is_none()
                && self.confirm_quarantine.is_none()
                && platform::clamav_executable().is_some()
                && !self.scan_path.trim().is_empty();
            if ui
                .add_enabled(ready, egui::Button::new("Scan target"))
                .clicked()
            {
                let path = self.scan_path.clone();
                self.security_scan_target = Some(path.clone());
                let (sender, receiver) = mpsc::channel();
                std::thread::spawn(move || {
                    let _ = sender.send(security::scan_target(&path));
                });
                self.pending_security_scan = Some(receiver);
                self.scan_report = None;
                self.scan_error = None;
            }
        });
        if platform::clamav_executable().is_none() {
            ui.label("Install clamscan to enable this feature.");
        } else if let Some(database) = platform::clamav_database_directory() {
            ui.small(format!("Signatures: {}", database.display()));
        }
        if self.pending_security_scan.is_some() {
            loading(ui, "Scanning...");
        }
        if self.pending_quarantine.is_some() {
            loading(ui, "Verifying detection and moving it to Trash...");
        }
        if let Some(error) = &self.scan_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(result) = &self.quarantine_notice {
            match result {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(error) => {
                    ui.colored_label(app_material::error(), error);
                }
            }
        }
        if let Some(report) = &self.scan_report {
            let mut selected_candidate = None;
            ui.add_space(12.0);
            material_card(ui, self.theme, |ui| {
                let color = if report.exit_code == Some(0)
                    && !report.timed_out
                    && !report.signatures_outdated
                {
                    app_material::success()
                } else if report.exit_code == Some(1) {
                    app_material::warning()
                } else {
                    app_material::error()
                };
                let status = if report.timed_out {
                    "Time limit reached"
                } else if report.exit_code == Some(0) {
                    if report.signatures_outdated {
                        "No detections (signatures outdated)"
                    } else {
                        "No detections"
                    }
                } else if report.exit_code == Some(1) {
                    "Detections found"
                } else {
                    "Scan incomplete"
                };
                ui.colored_label(color, status);
                ui.small(&report.target);
                ui.label(format!(
                    "{} files scanned · {} infected · {} directories",
                    report.summary.scanned_files,
                    report.summary.infected_files,
                    report.summary.scanned_directories
                ));
                if report.truncated {
                    ui.colored_label(
                        app_material::warning(),
                        "ClamAV output was truncated at 2 MiB per stream.",
                    );
                }
                if !report.summary.threats.is_empty() {
                    ui.separator();
                    ui.strong("Detected threats");
                    for threat in report.summary.threats.iter().take(50) {
                        ui.horizontal_wrapped(|ui| {
                            ui.colored_label(
                                app_material::error(),
                                format!("{}: {}", threat.path, threat.virus),
                            );
                            if let Some(candidate) =
                                report.quarantine_candidates.iter().find(|candidate| {
                                    candidate.reported_path == threat.path
                                        && candidate.virus == threat.virus
                                })
                            {
                                if ui
                                    .add_enabled(
                                        self.pending_quarantine.is_none(),
                                        egui::Button::new("Move to Trash…"),
                                    )
                                    .clicked()
                                {
                                    selected_candidate = Some(candidate.clone());
                                }
                            } else {
                                ui.small("Cannot be quarantined safely from this scan.");
                            }
                        });
                    }
                    if report.summary.threats.len() > 50 {
                        ui.small(format!(
                            "Showing first 50 of {} threats.",
                            report.summary.threats.len()
                        ));
                    }
                }
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(240.0)
                    .show(ui, |ui| {
                        ui.monospace(&report.output);
                    });
                if report.quarantine_unavailable_count > 0 {
                    ui.small(format!(
                        "{} detections are unavailable for quarantine because they exceed safety limits or could not be verified.",
                        report.quarantine_unavailable_count
                    ));
                }
            });
            if let Some(candidate) = selected_candidate {
                self.confirm_quarantine = Some(candidate);
                self.quarantine_notice = None;
            }
        }
    }

    pub(super) fn show_quarantine_confirmation(&mut self, context: &egui::Context) {
        let Some(candidate) = self.confirm_quarantine.clone() else {
            return;
        };
        let mut open = true;
        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new("Quarantine detection")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                ui.strong(&candidate.virus);
                ui.monospace(&candidate.path);
                ui.label("The file will be moved to the system Trash. ClamAV will scan it again, then the file fingerprint and path will be rechecked.");
                ui.horizontal(|ui| {
                    cancel = ui.button("Cancel").clicked();
                    confirm = ui
                        .add_enabled(
                            self.pending_quarantine.is_none()
                                && self.pending_security_scan.is_none()
                                && self.pending_signature_update.is_none(),
                            // Do not launch a second ClamAV process if another operation
                            // became active while the confirmation window was open.
                            // The window is modal in normal use, but keep the action guarded.
                            egui::Button::new("Move to Trash"),
                        )
                        .clicked();
                });
            });
        if confirm {
            self.confirm_quarantine = None;
            let task_candidate = candidate.clone();
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = sender.send(security::quarantine_to_trash(&task_candidate));
            });
            self.pending_quarantine = Some((candidate, receiver));
        } else if cancel || !open {
            self.confirm_quarantine = None;
        }
    }

    fn show_defender_status(&mut self, ui: &mut egui::Ui) {
        ui.heading("Microsoft Defender");
        if !self.defender_loaded {
            self.refresh_defender_status();
        }
        if ui
            .add_enabled(
                self.pending_defender_status.is_none(),
                egui::Button::new("Refresh status"),
            )
            .clicked()
        {
            self.refresh_defender_status();
        }
        if self.pending_defender_status.is_some() {
            loading(ui, "Reading Defender status...");
        }
        match &self.defender_status {
            Some(DefenderStatus::Available(status)) => {
                material_card(ui, self.theme, |ui| {
                    ui.label(format!("Service: {}", enabled(status.service_enabled)));
                    ui.label(format!("Antivirus: {}", enabled(status.antivirus_enabled)));
                    ui.label(format!(
                        "Real-time protection: {}",
                        enabled(status.real_time_protection_enabled)
                    ));
                    ui.small(format!(
                        "Signature version: {}",
                        status.signature_version.as_deref().unwrap_or("Unknown")
                    ));
                    if let Some(days) = status.quick_scan_age_days {
                        ui.small(format!("Last quick scan: {days} days ago"));
                    }
                    if let Some(days) = status.full_scan_age_days {
                        ui.small(format!("Last full scan: {days} days ago"));
                    }
                });
            }
            Some(DefenderStatus::Unavailable { reason }) => {
                ui.colored_label(app_material::warning(), reason);
            }
            None => {}
        }
    }
}

fn enabled(value: bool) -> &'static str {
    if value {
        "Enabled"
    } else {
        "Disabled"
    }
}
