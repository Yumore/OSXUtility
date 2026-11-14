use crate::{
    combined_scan_ui, community_signatures, defender_ui, definition_update_ui, engine_settings_ui,
    loading, material_card, memory_automation, platform, rootkit_ui, security, yara_ui, UnifiedApp,
};
use app_core::defender_status::DefenderStatus;
use eframe::egui;
use std::sync::mpsc;

impl UnifiedApp {
    pub(super) fn show_security(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        if cfg!(windows) {
            #[cfg(windows)]
            {
                let cloud_context = ui.ctx().clone();
                self.windows_kudu_cloud_panel
                    .show(ui, &cloud_context, self.theme, self.preferences.language);
                let threat_context = ui.ctx().clone();
                material_card(ui, self.theme, |ui| {
                    self.windows_kudu_threat_monitor_panel
                        .show(ui, &threat_context, self.theme, self.preferences.language);
                });
                let breach_context = ui.ctx().clone();
                material_card(ui, self.theme, |ui| {
                    self.windows_kudu_breach_monitor_panel
                        .show(ui, &breach_context, self.theme, self.preferences.language);
                });
            }
            combined_scan_ui::show(self, ui);
            ui.separator();
            rootkit_ui::show(self, ui);
            ui.separator();
            engine_settings_ui::show(self, ui);
            ui.separator();
            self.show_defender_status(ui);
            ui.separator();
            defender_ui::show_operations(self, ui);
            ui.separator();
            yara_ui::show(self, ui);
            ui.separator();
            definition_update_ui::show(self, ui);
            ui.separator();
            let firewall_host_busy = self.security_operation_running();
            let language = self.preferences.language;
            if let Some(panel) = self.windows_firewall_audit_panel.as_mut() {
                material_card(ui, self.theme, |ui| {
                    ui.heading(crate::language::text(language, "firewall_title"));
                    panel.show(ui, firewall_host_busy, language);
                });
            }
            let cve_host_busy = self.security_operation_running()
                && !self
                    .windows_cve_scanner_panel
                    .as_ref()
                    .is_some_and(crate::windows_cve_scanner::KuduCveScannerPanel::is_busy);
            let mut request_package_scan = false;
            if let Some(panel) = self.windows_cve_scanner_panel.as_mut() {
                material_card(ui, self.theme, |ui| {
                    ui.heading(crate::language::text(language, "cve_title"));
                    panel.show(ui, self.theme, cve_host_busy, language);
                });
                request_package_scan = panel.take_package_scan_request();
            }
            if request_package_scan {
                self.page = crate::Page::Packages;
                self.confirm_windows_scan = true;
            }
            let app_privacy_host_busy = self.security_operation_running()
                && !self
                    .windows_app_privacy_panel
                    .as_ref()
                    .is_some_and(crate::windows_app_privacy_panel::WindowsAppPrivacyPanel::is_busy);
            if let Some(panel) = self.windows_app_privacy_panel.as_mut() {
                material_card(ui, self.theme, |ui| {
                    ui.heading(crate::language::text(language, "app_privacy_title"));
                    panel.show(ui, self.theme, app_privacy_host_busy, language);
                });
            }
            let privacy_settings_host_busy = self.security_operation_running()
                && !self
                    .windows_privacy_settings_panel
                    .as_ref()
                    .is_some_and(crate::windows_privacy_settings_panel::WindowsPrivacySettingsPanel::is_busy);
            if let Some(panel) = self.windows_privacy_settings_panel.as_mut() {
                material_card(ui, self.theme, |ui| {
                    ui.heading(crate::language::text(language, "privacy_title"));
                    panel.show(ui, self.theme, privacy_settings_host_busy, language);
                });
            }
        }
        if cfg!(target_os = "macos") {
            ui.heading("BeagleX comprehensive local security audit");
            ui.label("Runs the migrated ClamAV file scan, launch-item and network signature checks, sensitive-permission review, malware path markers, process-visibility comparison, Hosts integrity check, and the read-only Machunt audit. Checks are read-only; this composite action never quarantines or changes system settings.");
            let mut composite_schedule_changed = false;
            egui::ComboBox::from_id_salt("beaglex_composite_scan_schedule")
                .selected_text(self.automation.beaglex_scan_schedule.label())
                .show_ui(ui, |ui| {
                    for schedule in [
                        memory_automation::SecurityScanSchedule::Off,
                        memory_automation::SecurityScanSchedule::Daily,
                        memory_automation::SecurityScanSchedule::Weekly,
                    ] {
                        composite_schedule_changed |= ui
                            .selectable_value(
                                &mut self.automation.beaglex_scan_schedule,
                                schedule,
                                schedule.label(),
                            )
                            .changed();
                    }
                });
            if composite_schedule_changed {
                self.persist_automation();
            }
            ui.small("The BeagleX schedule is separate from the ClamAV target schedule and runs only while this app is open.");
            if let Some(last) = self.automation.last_beaglex_scan_at_millis {
                ui.small(format!(
                    "Last BeagleX composite scan: {}",
                    memory_automation::format_timestamp(last)
                ));
            }
            if ui
                .add_enabled(
                    self.pending_composite_security_scan.is_none()
                        && self.pending_launch_item_audit.is_none()
                        && self.pending_machunt_audit.is_none()
                        && self.pending_permission_audit.is_none()
                        && self.pending_network_process_scan.is_none()
                        && self.pending_process_visibility_scan.is_none()
                        && self.pending_malware_marker_scan.is_none()
                        && self.pending_security_scan.is_none()
                        && !self.defender_operations.is_running()
                        && !self.yara_operations.is_running()
                        && self.pending_signature_update.is_none()
                        && self.pending_community_signature_update.is_none()
                        && self.pending_quarantine.is_none()
                        && self.confirm_quarantine.is_none(),
                    egui::Button::new("Run BeagleX comprehensive audit"),
                )
                .clicked()
            {
                self.start_composite_security_scan(false);
            }
            if self.pending_composite_security_scan.is_some() {
                loading(
                    ui,
                    if self.composite_security_scheduled {
                        "Running the scheduled BeagleX comprehensive audit..."
                    } else {
                        "Running BeagleX local security checks..."
                    },
                );
            }
            if let Some(error) = &self.composite_security_error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some(report) = &self.composite_security_report {
                material_card(ui, self.theme, |ui| {
                    ui.label(format!(
                        "{} check section(s) · {} review finding(s){}",
                        report.sections.len(),
                        report.findings.len(),
                        if report.truncated {
                            " · results limited"
                        } else {
                            ""
                        }
                    ));
                    for section in &report.sections {
                        let color = match section.status {
                            "complete" => app_material::success(),
                            "partial" | "unavailable" | "skipped" => app_material::warning(),
                            _ => app_material::error(),
                        };
                        ui.colored_label(color, format!("{} · {}", section.name, section.status));
                        ui.small(&section.detail);
                    }
                    if report.findings.is_empty()
                        && !report.truncated
                        && report
                            .sections
                            .iter()
                            .all(|section| section.status == "complete")
                    {
                        ui.colored_label(
                            app_material::success(),
                            "All checks completed without review findings.",
                        );
                    }
                    let displayed_findings = report.findings.iter().take(300);
                    if report.findings.is_empty() {
                        if report
                            .sections
                            .iter()
                            .all(|section| section.status == "complete")
                            && !report.truncated
                        {
                            ui.small("No mapped findings were returned by the completed checks.");
                        } else {
                            ui.small("No mapped findings were returned; incomplete checks may not have produced results.");
                        }
                    } else {
                        egui::ScrollArea::vertical()
                            .max_height(300.0)
                            .show(ui, |ui| {
                                for finding in displayed_findings {
                                    let color = match finding.severity {
                                        "critical" => app_material::error(),
                                        "warning" => app_material::warning(),
                                        _ => app_material::text_secondary(),
                                    };
                                    ui.colored_label(
                                        color,
                                        format!("{} · {}", finding.category, finding.title),
                                    );
                                    ui.small(&finding.detail);
                                    if let Some(path) = &finding.path {
                                        ui.small(path);
                                    }
                                }
                            });
                        if report.findings.len() > 300 {
                            ui.small(format!(
                                "Showing 300 of {} findings.",
                                report.findings.len()
                            ));
                        }
                    }
                });
            }
            ui.add_space(16.0);
            ui.heading("BeagleX process visibility cross-check");
            ui.label("Compares macOS libproc with /bin/ps across three snapshots. Persistent differences are review signals, not proof of a hidden process.");
            if ui
                .add_enabled(
                    self.pending_process_visibility_scan.is_none()
                        && self.pending_network_process_scan.is_none()
                        && self.pending_permission_audit.is_none()
                        && self.pending_machunt_audit.is_none()
                        && self.pending_launch_item_audit.is_none()
                        && self.pending_composite_security_scan.is_none()
                        && self.pending_malware_marker_scan.is_none()
                        && self.pending_security_scan.is_none()
                        && self.pending_signature_update.is_none()
                        && self.pending_community_signature_update.is_none()
                        && self.pending_quarantine.is_none()
                        && self.confirm_quarantine.is_none(),
                    egui::Button::new("Check process visibility"),
                )
                .clicked()
            {
                self.start_process_visibility_scan();
            }
            if self.pending_process_visibility_scan.is_some() {
                loading(ui, "Comparing macOS process lists...");
            }
            if let Some(error) = &self.process_visibility_error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some(report) = &self.process_visibility_report {
                material_card(ui, self.theme, |ui| {
                    ui.label(format!(
                        "/bin/ps: {} PIDs · proc_listallpids: {} PIDs · {} persistent difference(s)",
                        report.ps_process_count,
                        report.libproc_process_count,
                        report.findings.len()
                    ));
                    if report.findings.is_empty() {
                        ui.colored_label(
                            app_material::success(),
                            "No persistent process-list differences were found.",
                        );
                    } else {
                        ui.colored_label(
                            app_material::warning(),
                            "Review these process-list differences with another scanner.",
                        );
                        egui::ScrollArea::vertical()
                            .max_height(220.0)
                            .show(ui, |ui| {
                                for finding in &report.findings {
                                    ui.colored_label(
                                        app_material::warning(),
                                        format!(
                                            "PID {} appeared only in {}",
                                            finding.pid, finding.source
                                        ),
                                    );
                                    if let Some(path) = &finding.path {
                                        ui.small(path);
                                    }
                                }
                            });
                    }
                    if report.truncated {
                        ui.colored_label(
                            app_material::warning(),
                            "Only the first 200 persistent differences are shown.",
                        );
                    }
                });
            }
            ui.add_space(12.0);
            ui.heading("BeagleX unsigned network-process review");
            ui.label("Checks established TCP connections and verifies executable signatures. Findings are review signals; unsigned or unverifiable does not by itself prove malicious activity.");
            if ui
                .add_enabled(
                    self.pending_network_process_scan.is_none()
                        && self.pending_permission_audit.is_none()
                        && self.pending_machunt_audit.is_none()
                        && self.pending_launch_item_audit.is_none()
                        && self.pending_composite_security_scan.is_none()
                        && self.pending_process_visibility_scan.is_none()
                        && self.pending_malware_marker_scan.is_none()
                        && self.pending_security_scan.is_none()
                        && self.pending_signature_update.is_none()
                        && self.pending_community_signature_update.is_none()
                        && self.pending_quarantine.is_none()
                        && self.confirm_quarantine.is_none(),
                    egui::Button::new("Check unsigned network processes"),
                )
                .clicked()
            {
                self.start_network_process_scan();
            }
            if self.pending_network_process_scan.is_some() {
                loading(ui, "Checking established TCP processes and signatures...");
            }
            if let Some(error) = &self.network_process_error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some(report) = &self.network_process_report {
                material_card(ui, self.theme, |ui| {
                    ui.label(format!(
                        "{} established TCP process(es) · {} signatures checked · {} review finding(s)",
                        report.active_tcp_processes,
                        report.signatures_checked,
                        report.findings.len()
                    ));
                    if report.skipped_processes > 0 {
                        ui.small(format!(
                            "{} process(es) could not be fully checked.",
                            report.skipped_processes
                        ));
                    }
                    if report.truncated {
                        ui.colored_label(
                            app_material::warning(),
                            "A safety limit was reached; some processes may not be listed.",
                        );
                    }
                    if report.findings.is_empty() && !report.truncated {
                        ui.colored_label(
                            app_material::success(),
                            "No unsigned or unverifiable executable was reported among checked processes.",
                        );
                    } else if report.findings.is_empty() {
                        ui.colored_label(
                            app_material::warning(),
                            "No review findings appeared before a safety limit stopped the scan.",
                        );
                    } else {
                        egui::ScrollArea::vertical()
                            .max_height(240.0)
                            .show(ui, |ui| {
                                for finding in &report.findings {
                                    ui.colored_label(
                                        app_material::warning(),
                                        format!("PID {} · {}", finding.pid, finding.detail),
                                    );
                                    ui.small(&finding.path);
                                }
                            });
                    }
                });
            }
            ui.add_space(12.0);
            ui.heading("BeagleX sensitive permission audit");
            ui.label("Reads the current user's TCC database and checks apps holding at least two sensitive permissions. It flags unsigned, unverifiable, or unlocated apps for review; permission access alone does not prove malicious activity.");
            ui.small(
                "Missing Full Disk Access or an unsupported TCC schema is reported as an error.",
            );
            if ui
                .add_enabled(
                    self.pending_permission_audit.is_none()
                        && self.pending_machunt_audit.is_none()
                        && self.pending_launch_item_audit.is_none()
                        && self.pending_composite_security_scan.is_none()
                        && self.pending_network_process_scan.is_none()
                        && self.pending_process_visibility_scan.is_none()
                        && self.pending_malware_marker_scan.is_none()
                        && self.pending_security_scan.is_none()
                        && self.pending_signature_update.is_none()
                        && self.pending_community_signature_update.is_none()
                        && self.pending_quarantine.is_none()
                        && self.confirm_quarantine.is_none(),
                    egui::Button::new("Review sensitive app permissions"),
                )
                .clicked()
            {
                self.start_permission_audit();
            }
            if self.pending_permission_audit.is_some() {
                loading(
                    ui,
                    "Reading sensitive permissions and checking app signatures...",
                );
            }
            if let Some(error) = &self.permission_audit_error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some(report) = &self.permission_audit_report {
                material_card(ui, self.theme, |ui| {
                    ui.label(format!(
                        "{} sensitive permission grant(s) · {} app(s) reviewed · {} item(s) need review",
                        report.permission_records,
                        report.applications_reviewed,
                        report.findings.len()
                    ));
                    if report.truncated {
                        ui.colored_label(
                            app_material::warning(),
                            "A safety limit was reached; some apps may not be listed.",
                        );
                    }
                    if report.findings.is_empty() && !report.truncated {
                        ui.colored_label(
                            app_material::success(),
                            "No unsigned or unidentified app with multiple sensitive permissions was found.",
                        );
                    } else if report.findings.is_empty() {
                        ui.colored_label(
                            app_material::warning(),
                            "No review findings appeared before a safety limit stopped the audit.",
                        );
                    } else {
                        egui::ScrollArea::vertical()
                            .max_height(260.0)
                            .show(ui, |ui| {
                                for finding in &report.findings {
                                    let color = if finding.application_path.is_some() {
                                        app_material::error()
                                    } else {
                                        app_material::warning()
                                    };
                                    ui.colored_label(
                                        color,
                                        format!(
                                            "{} · {}",
                                            finding.bundle_identifier,
                                            finding.services.join(", ")
                                        ),
                                    );
                                    ui.small(&finding.detail);
                                    if let Some(path) = &finding.application_path {
                                        ui.small(path);
                                    }
                                }
                            });
                    }
                });
            }
            ui.add_space(12.0);
            ui.heading("BeagleX launch-item signature audit");
            ui.label("Reviews macOS LaunchAgents and LaunchDaemons for missing executable entries, missing binaries, and unsigned or unverifiable signatures. Results are review signals; no startup item is changed.");
            if ui
                .add_enabled(
                    self.pending_launch_item_audit.is_none()
                        && self.pending_composite_security_scan.is_none()
                        && self.pending_machunt_audit.is_none()
                        && self.pending_permission_audit.is_none()
                        && self.pending_network_process_scan.is_none()
                        && self.pending_process_visibility_scan.is_none()
                        && self.pending_malware_marker_scan.is_none()
                        && self.pending_security_scan.is_none()
                        && self.pending_signature_update.is_none()
                        && self.pending_community_signature_update.is_none()
                        && self.pending_quarantine.is_none()
                        && self.confirm_quarantine.is_none(),
                    egui::Button::new("Review launch-item signatures"),
                )
                .clicked()
            {
                self.start_launch_item_audit();
            }
            if self.pending_launch_item_audit.is_some() {
                loading(ui, "Reviewing launch items and executable signatures...");
            }
            if let Some(error) = &self.launch_item_audit_error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some(report) = &self.launch_item_report {
                material_card(ui, self.theme, |ui| {
                    ui.label(format!(
                        "{} launch item(s) reviewed · {} signature(s) checked · {} finding(s) · {} skipped",
                        report.launch_items_reviewed,
                        report.signatures_checked,
                        report.findings.len(),
                        report.skipped_items
                    ));
                    if report.truncated {
                        ui.colored_label(
                            app_material::warning(),
                            "A safety limit was reached; some launch items may not be listed.",
                        );
                    }
                    for warning in &report.warnings {
                        ui.small(warning);
                    }
                    if report.findings.is_empty()
                        && !report.truncated
                        && report.skipped_items == 0
                        && report.warnings.is_empty()
                    {
                        ui.colored_label(
                            app_material::success(),
                            "No missing executable entries, missing binaries, or unsigned/unverifiable signatures were reported.",
                        );
                    } else if report.findings.is_empty() {
                        ui.colored_label(
                            app_material::warning(),
                            "No findings appeared among items completed before a safety limit or skipped check.",
                        );
                    }
                    if !report.findings.is_empty() {
                        egui::ScrollArea::vertical()
                            .max_height(240.0)
                            .show(ui, |ui| {
                                for finding in &report.findings {
                                    ui.colored_label(
                                        app_material::warning(),
                                        format!("{} · {}", finding.category, finding.title),
                                    );
                                    ui.small(&finding.detail);
                                    ui.small(&finding.launch_item_path);
                                }
                            });
                    }
                });
            }
            ui.add_space(12.0);
            ui.heading("Machunt open-source system audit");
            ui.label("Runs the bundled MIT-licensed Machunt v2.0.0 read-only scanner in an isolated temporary directory. This integration does not request administrator privileges.");
            if ui
                .add_enabled(
                    self.pending_machunt_audit.is_none()
                        && self.pending_launch_item_audit.is_none()
                        && self.pending_composite_security_scan.is_none()
                        && self.pending_permission_audit.is_none()
                        && self.pending_network_process_scan.is_none()
                        && self.pending_process_visibility_scan.is_none()
                        && self.pending_malware_marker_scan.is_none()
                        && self.pending_security_scan.is_none()
                        && self.pending_signature_update.is_none()
                        && self.pending_community_signature_update.is_none()
                        && self.pending_quarantine.is_none()
                        && self.confirm_quarantine.is_none(),
                    egui::Button::new("Run Machunt audit"),
                )
                .clicked()
            {
                self.start_machunt_audit();
            }
            if self.pending_machunt_audit.is_some() {
                loading(ui, "Running the read-only Machunt system audit...");
            }
            if let Some(error) = &self.machunt_audit_error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some(report) = &self.machunt_audit_report {
                material_card(ui, self.theme, |ui| {
                    ui.label(format!(
                        "Machunt score: {} · grade {} · {} mapped finding(s)",
                        report
                            .score
                            .map(|score| score.to_string())
                            .unwrap_or_else(|| "unknown".to_owned()),
                        report.grade.as_deref().unwrap_or("unknown"),
                        report.findings.len()
                    ));
                    for note in &report.notes {
                        ui.small(note);
                    }
                    if report.other_findings > 0 {
                        ui.small(format!(
                            "{} findings from other Machunt modules are not shown in this section.",
                            report.other_findings
                        ));
                    }
                    if report.truncated {
                        ui.colored_label(
                            app_material::warning(),
                            "Only the first 300 mapped findings are shown.",
                        );
                    }
                    if report.findings.is_empty() && !report.truncated {
                        ui.colored_label(
                            app_material::success(),
                            "No findings were reported in the integrated Machunt categories.",
                        );
                    } else if report.findings.is_empty() {
                        ui.colored_label(
                            app_material::warning(),
                            "No integrated-category findings appeared before the safety limit.",
                        );
                    } else {
                        egui::ScrollArea::vertical()
                            .max_height(300.0)
                            .show(ui, |ui| {
                                for finding in &report.findings {
                                    let color = match finding.severity {
                                        "critical" => app_material::error(),
                                        "warning" => app_material::warning(),
                                        _ => app_material::text_secondary(),
                                    };
                                    ui.colored_label(
                                        color,
                                        format!("{} · {}", finding.category, finding.title),
                                    );
                                    ui.small(&finding.detail);
                                    if let Some(path) = &finding.path {
                                        ui.small(path);
                                    }
                                }
                            });
                    }
                    ui.small("Machunt findings are review signals, not proof of compromise.");
                });
            }
            ui.add_space(12.0);
            ui.heading("BeagleX known malware path markers");
            ui.label("Checks common launch, temporary, and Downloads locations for known family path markers. Matches are review signals, not proof of infection.");
            if ui
                .add_enabled(
                    self.pending_malware_marker_scan.is_none()
                        && self.pending_process_visibility_scan.is_none()
                        && self.pending_network_process_scan.is_none()
                        && self.pending_permission_audit.is_none()
                        && self.pending_machunt_audit.is_none()
                        && self.pending_launch_item_audit.is_none()
                        && self.pending_composite_security_scan.is_none()
                        && self.pending_security_scan.is_none()
                        && self.pending_signature_update.is_none()
                        && self.pending_community_signature_update.is_none()
                        && self.pending_quarantine.is_none()
                        && self.confirm_quarantine.is_none(),
                    egui::Button::new("Scan known malware markers"),
                )
                .clicked()
            {
                self.start_malware_marker_scan();
            }
            if self.pending_malware_marker_scan.is_some() {
                loading(ui, "Checking known malware path markers...");
            }
            if let Some(error) = &self.malware_marker_error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some(report) = &self.malware_marker_report {
                material_card(ui, self.theme, |ui| {
                    ui.label(format!(
                        "Visited {} entries · {} possible matches",
                        report.scanned_entries,
                        report.findings.len()
                    ));
                    if report.skipped_entries > 0 {
                        ui.small(format!(
                            "{} entries could not be checked.",
                            report.skipped_entries
                        ));
                    }
                    if report.truncated {
                        ui.colored_label(
                            app_material::warning(),
                            "The scan reached a safety limit; some entries may not be listed.",
                        );
                    }
                    if report.findings.is_empty() {
                        ui.colored_label(app_material::success(), "No known path markers matched.");
                    } else {
                        egui::ScrollArea::vertical()
                            .max_height(260.0)
                            .show(ui, |ui| {
                                for finding in &report.findings {
                                    ui.colored_label(
                                        app_material::warning(),
                                        format!("Possible {} artifact", finding.family),
                                    );
                                    ui.small(finding.path.display().to_string());
                                }
                            });
                    }
                });
            }
            ui.add_space(12.0);
        }
        ui.heading(text("clamav_security_title"));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    platform::freshclam_executable().is_some()
                        && !self.windows_software_operations_busy()
                        && self.pending_malware_marker_scan.is_none()
                        && self.pending_process_visibility_scan.is_none()
                        && self.pending_network_process_scan.is_none()
                        && self.pending_permission_audit.is_none()
                        && self.pending_machunt_audit.is_none()
                        && self.pending_launch_item_audit.is_none()
                        && self.pending_composite_security_scan.is_none()
                        && self.pending_signature_update.is_none()
                        && self.pending_community_signature_update.is_none()
                        && self.pending_security_scan.is_none()
                        && self.pending_quarantine.is_none()
                        && self.confirm_quarantine.is_none(),
                    egui::Button::new(text("clamav_update_official_signatures")),
                )
                .clicked()
            {
                self.start_signature_update();
            }
            if platform::freshclam_executable().is_none() {
                ui.small(text("clamav_install_freshclam"));
            }
        });
        if self.pending_signature_update.is_some() {
            loading(ui, text("clamav_updating_signatures"));
        }
        if let Some(error) = &self.signature_update_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(report) = &self.signature_update {
            ui.colored_label(
                app_material::success(),
                text("clamav_official_signatures_available")
                    .replace("{path}", &report.database.display().to_string()),
            );
            if report.truncated {
                ui.colored_label(
                    app_material::warning(),
                    text("clamav_freshclam_output_truncated"),
                );
            }
            egui::ScrollArea::vertical()
                .max_height(120.0)
                .show(ui, |ui| ui.monospace(&report.output));
        }
        ui.add_space(12.0);
        ui.heading(text("clamav_scheduled_scan_title"));
        ui.label(text("clamav_scheduled_scan_description"));
        let mut schedule_changed = false;
        egui::ComboBox::from_id_salt("security_scan_schedule")
            .selected_text(security_scan_schedule_label(
                self.automation.security_scan_schedule,
                language,
            ))
            .show_ui(ui, |ui| {
                for schedule in [
                    memory_automation::SecurityScanSchedule::Off,
                    memory_automation::SecurityScanSchedule::Daily,
                    memory_automation::SecurityScanSchedule::Weekly,
                ] {
                    schedule_changed |= ui
                        .selectable_value(
                            &mut self.automation.security_scan_schedule,
                            schedule,
                            security_scan_schedule_label(schedule, language),
                        )
                        .changed();
                }
            });
        if schedule_changed {
            self.persist_automation();
        }
        ui.horizontal(|ui| {
            ui.label(text("clamav_scheduled_target"));
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.automation.security_scan_target)
                    .hint_text(text("clamav_path_hint"))
                    .desired_width(360.0),
            );
            if response.changed() && response.lost_focus() {
                self.automation.normalise();
                self.persist_automation();
            }
        });
        if self.automation.security_scan_schedule != memory_automation::SecurityScanSchedule::Off
            && self.automation.security_scan_target.trim().is_empty()
        {
            ui.colored_label(
                app_material::warning(),
                text("clamav_scheduled_target_required"),
            );
        }
        if let Some(last) = self.automation.last_security_scan_at_millis {
            ui.small(
                text("clamav_last_scheduled_scan")
                    .replace("{time}", &memory_automation::format_timestamp(last)),
            );
        }
        ui.add_space(12.0);
        ui.heading(text("clamav_community_signatures_title"));
        ui.label(text("clamav_community_signatures_description"));
        ui.hyperlink_to(
            text("clamav_twinclams_source"),
            "https://github.com/splunk/twinclams",
        );
        if let Some(database) = community_signatures::active_database_directory() {
            ui.small(
                text("clamav_active_community_database")
                    .replace("{path}", &database.display().to_string()),
            );
        } else {
            ui.small(text("clamav_no_community_database"));
        }
        if ui
            .add_enabled(
                platform::clamav_executable().is_some()
                    && platform::curl_executable().is_some()
                    && !self.windows_software_operations_busy()
                    && self.pending_malware_marker_scan.is_none()
                    && self.pending_process_visibility_scan.is_none()
                    && self.pending_network_process_scan.is_none()
                    && self.pending_permission_audit.is_none()
                    && self.pending_machunt_audit.is_none()
                    && self.pending_launch_item_audit.is_none()
                    && self.pending_composite_security_scan.is_none()
                    && self.pending_signature_update.is_none()
                    && self.pending_community_signature_update.is_none()
                    && self.pending_security_scan.is_none()
                    && self.pending_quarantine.is_none()
                    && self.confirm_quarantine.is_none(),
                egui::Button::new(text("clamav_update_twinclams")),
            )
            .clicked()
        {
            self.start_community_signature_update();
        }
        if platform::curl_executable().is_none() {
            ui.small(
                text("clamav_curl_unavailable"),
            );
        } else if platform::clamav_executable().is_none() {
            ui.small(text("clamav_install_clamscan_community"));
        }
        if self.pending_community_signature_update.is_some() {
            loading(ui, text("clamav_downloading_twinclams"));
        }
        if let Some(report) = &self.community_signature_update {
            ui.colored_label(
                app_material::success(),
                text("clamav_twinclams_activated")
                    .replace("{files}", &report.files.to_string())
                    .replace("{bytes}", &report.total_bytes.to_string())
                    .replace("{path}", &report.database.display().to_string()),
            );
        }
        if let Some(error) = &self.community_signature_update_error {
            ui.colored_label(app_material::error(), error);
        }
        ui.add_space(12.0);
        ui.heading(text("clamav_scan_target_title"));
        ui.label(text("clamav_scan_target_description"));
        material_card(ui, self.theme, |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.scan_path)
                    .hint_text(text("clamav_path_hint")),
            );
            let ready = self.pending_security_scan.is_none()
                && !self.windows_software_operations_busy()
                && self.pending_malware_marker_scan.is_none()
                && self.pending_process_visibility_scan.is_none()
                && self.pending_network_process_scan.is_none()
                && self.pending_permission_audit.is_none()
                && self.pending_machunt_audit.is_none()
                && self.pending_launch_item_audit.is_none()
                && self.pending_composite_security_scan.is_none()
                && self.pending_signature_update.is_none()
                && self.pending_community_signature_update.is_none()
                && self.pending_quarantine.is_none()
                && self.confirm_quarantine.is_none()
                && platform::clamav_executable().is_some()
                && !self.scan_path.trim().is_empty();
            if ui
                .add_enabled(ready, egui::Button::new(text("clamav_scan_target")))
                .clicked()
            {
                self.start_security_scan(self.scan_path.clone(), false);
            }
        });
        if platform::clamav_executable().is_none() {
            ui.label(text("clamav_install_clamscan_scan"));
        } else {
            if let Some(database) = platform::clamav_database_directory() {
                ui.small(
                    text("clamav_official_signatures_path")
                        .replace("{path}", &database.display().to_string()),
                );
            }
            if let Some(database) = community_signatures::active_database_directory() {
                ui.small(
                    text("clamav_community_signatures_path")
                        .replace("{path}", &database.display().to_string()),
                );
            }
            if platform::clamav_database_directory().is_none()
                && community_signatures::active_database_directory().is_none()
            {
                ui.colored_label(
                    app_material::warning(),
                    text("clamav_no_signature_databases"),
                );
            }
        }
        if self.pending_security_scan.is_some() {
            loading(
                ui,
                if self.security_scan_scheduled {
                    text("clamav_running_scheduled_scan")
                } else {
                    text("clamav_scanning")
                },
            );
        }
        if self.pending_quarantine.is_some() {
            loading(ui, text("clamav_quarantine_loading"));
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
                    text("clamav_status_time_limit")
                } else if report.exit_code == Some(0) {
                    if report.signatures_outdated {
                        text("clamav_status_clean_outdated")
                    } else {
                        text("clamav_status_clean")
                    }
                } else if report.exit_code == Some(1) {
                    text("clamav_status_detections")
                } else {
                    text("clamav_status_incomplete")
                };
                ui.colored_label(color, status);
                ui.small(&report.target);
                ui.label(
                    text("clamav_scan_summary")
                        .replace("{scanned}", &report.summary.scanned_files.to_string())
                        .replace("{infected}", &report.summary.infected_files.to_string())
                        .replace("{directories}", &report.summary.scanned_directories.to_string()),
                );
                if report.truncated {
                    ui.colored_label(
                        app_material::warning(),
                        text("clamav_scan_output_truncated"),
                    );
                }
                if !report.summary.threats.is_empty() {
                    ui.separator();
                    ui.strong(text("clamav_detected_threats"));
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
                                        egui::Button::new(text("clamav_move_to_trash")),
                                    )
                                    .clicked()
                                {
                                    selected_candidate = Some(candidate.clone());
                                }
                            } else {
                                ui.small(text("clamav_cannot_quarantine_safely"));
                            }
                        });
                    }
                    if report.summary.threats.len() > 50 {
                        ui.small(
                            text("clamav_threats_limit")
                                .replace("{total}", &report.summary.threats.len().to_string()),
                        );
                    }
                }
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(240.0)
                    .show(ui, |ui| {
                        ui.monospace(&report.output);
                    });
                if report.quarantine_unavailable_count > 0 {
                    ui.small(text("clamav_quarantine_unavailable").replace(
                        "{count}",
                        &report.quarantine_unavailable_count.to_string(),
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
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        egui::Window::new(text("clamav_quarantine_title"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                ui.strong(&candidate.virus);
                ui.monospace(&candidate.path);
                ui.label(text("clamav_quarantine_explanation"));
                ui.horizontal(|ui| {
                    cancel = ui.button(text("cancel")).clicked();
                    confirm = ui
                        .add_enabled(
                            self.pending_quarantine.is_none()
                                && !self.windows_software_operations_busy()
                                && self.pending_malware_marker_scan.is_none()
                                && self.pending_process_visibility_scan.is_none()
                                && self.pending_network_process_scan.is_none()
                                && self.pending_permission_audit.is_none()
                                && self.pending_machunt_audit.is_none()
                                && self.pending_launch_item_audit.is_none() && self.pending_composite_security_scan.is_none()
                                && self.pending_security_scan.is_none()
                                && !self.defender_operations.is_running()
                                && !self.yara_operations.is_running()
                                && !self.definition_update_operations.is_running()
                                && self.pending_signature_update.is_none()
                                && self.pending_community_signature_update.is_none(),
                            // Do not launch a second ClamAV process if another operation
                            // became active while the confirmation window was open.
                            // The window is modal in normal use, but keep the action guarded.
                            egui::Button::new(text("clamav_move_to_trash_confirm")),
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
        let language = self.preferences.language;
        let text = |key| crate::language::text(language, key);
        ui.heading("Microsoft Defender");
        if !self.defender_loaded {
            self.refresh_defender_status();
        }
        if ui
            .add_enabled(
                self.pending_defender_status.is_none(),
                egui::Button::new(text("defender_status_refresh")),
            )
            .clicked()
        {
            self.refresh_defender_status();
        }
        if self.pending_defender_status.is_some() {
            loading(ui, text("defender_status_loading"));
        }
        match &self.defender_status {
            Some(DefenderStatus::Available(status)) => {
                material_card(ui, self.theme, |ui| {
                    ui.label(
                        text("defender_status_service")
                            .replace("{status}", enabled(status.service_enabled, language)),
                    );
                    ui.label(
                        text("defender_status_antivirus")
                            .replace("{status}", enabled(status.antivirus_enabled, language)),
                    );
                    ui.label(
                        text("defender_status_realtime")
                            .replace(
                                "{status}",
                                enabled(status.real_time_protection_enabled, language),
                            ),
                    );
                    ui.small(
                        text("defender_status_signature_version").replace(
                            "{version}",
                            status.signature_version.as_deref().unwrap_or(text("yara_unknown")),
                        ),
                    );
                    if let Some(days) = status.quick_scan_age_days {
                        ui.small(text("defender_status_last_quick_scan").replace(
                            "{days}",
                            &days.to_string(),
                        ));
                    }
                    if let Some(days) = status.full_scan_age_days {
                        ui.small(text("defender_status_last_full_scan").replace(
                            "{days}",
                            &days.to_string(),
                        ));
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

fn security_scan_schedule_label(
    schedule: memory_automation::SecurityScanSchedule,
    language: crate::language::Language,
) -> &'static str {
    let key = match schedule {
        memory_automation::SecurityScanSchedule::Off => "clamav_schedule_off",
        memory_automation::SecurityScanSchedule::Daily => "clamav_schedule_daily",
        memory_automation::SecurityScanSchedule::Weekly => "clamav_schedule_weekly",
    };
    crate::language::text(language, key)
}

fn enabled(value: bool, language: crate::language::Language) -> &'static str {
    if value {
        crate::language::text(language, "enabled")
    } else {
        crate::language::text(language, "disabled")
    }
}
