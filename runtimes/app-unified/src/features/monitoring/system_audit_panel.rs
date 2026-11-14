use crate::activity_task_handle::ActivityTaskHandle;
use crate::language::{self, Language};
use app_core::audit_report::{AuditReportPaths, AuditReportWriter};
use app_core::cleanup_audit::{summarize_candidates, CleanupAuditProvider};
use app_core::defender_status::{DefenderStatus, DefenderStatusProvider};
use app_core::installed_applications::{
    ApplicationClassification, InstalledApplicationsProvider, MigrationSpaceStatus,
};
use app_core::platform::PlatformInfo;
use app_core::status::OperationStatus;
use app_core::system_audit::{
    redact_user_profile_path, run_system_audit, SystemAuditResult, SystemMetricsProvider,
};
use app_core::windows_version::{WindowsVersionProvider, WindowsVersionStatus};
use eframe::egui::{self, Context, Ui};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

pub(crate) struct SystemAuditPanel {
    platform: Arc<dyn PlatformInfo>,
    metrics: Arc<dyn SystemMetricsProvider>,
    defender: Arc<dyn DefenderStatusProvider>,
    windows_version: Arc<dyn WindowsVersionProvider>,
    applications: Arc<dyn InstalledApplicationsProvider>,
    cleanup: Arc<dyn CleanupAuditProvider>,
    report_writer: Arc<dyn AuditReportWriter>,
    activity: ActivityTaskHandle,
    pending: Option<Receiver<Result<(SystemAuditResult, Option<AuditReportPaths>), String>>>,
    result: Option<SystemAuditResult>,
    report_paths: Option<AuditReportPaths>,
    error: Option<String>,
}

impl SystemAuditPanel {
    pub(crate) fn new(
        platform: Arc<dyn PlatformInfo>,
        metrics: Arc<dyn SystemMetricsProvider>,
        defender: Arc<dyn DefenderStatusProvider>,
        windows_version: Arc<dyn WindowsVersionProvider>,
        applications: Arc<dyn InstalledApplicationsProvider>,
        cleanup: Arc<dyn CleanupAuditProvider>,
        report_writer: Arc<dyn AuditReportWriter>,
        activity: ActivityTaskHandle,
    ) -> Self {
        Self {
            platform,
            metrics,
            defender,
            windows_version,
            applications,
            cleanup,
            report_writer,
            activity,
            pending: None,
            result: None,
            report_paths: None,
            error: None,
        }
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        context: &Context,
        language_id: Language,
        theme: crate::ThemeMode,
    ) {
        let text = |key| language::text(language_id, key);
        ui.add_space(12.0);
        ui.heading(text("system_audit_title"));
        ui.label(text("system_audit_description"));
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    self.pending.is_none(),
                    egui::Button::new(text("system_audit_scan")),
                )
                .clicked()
            {
                self.start(context, language_id, false);
            }
            if ui
                .add_enabled(
                    self.pending.is_none(),
                    egui::Button::new(text("system_audit_scan_and_report")),
                )
                .clicked()
            {
                self.start(context, language_id, true);
            }
        });

        self.poll(language_id);
        if self.pending.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(text("system_audit_running"));
            });
            context.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(result) = &self.result {
            show_result(ui, result, self.report_paths.as_ref(), language_id, theme);
        }
    }

    fn start(&mut self, context: &Context, language_id: Language, write_report: bool) {
        self.error = None;
        self.result = None;
        self.report_paths = None;
        let platform = Arc::clone(&self.platform);
        let metrics = Arc::clone(&self.metrics);
        let defender = Arc::clone(&self.defender);
        let windows_version = Arc::clone(&self.windows_version);
        let applications = Arc::clone(&self.applications);
        let cleanup = Arc::clone(&self.cleanup);
        let report_writer = Arc::clone(&self.report_writer);
        let mut activity = self.activity.begin(
            language::text(language_id, "activity_task_system_audit"),
            language::text(language_id, "nav_overview"),
        );
        activity.progress(
            language::text(language_id, "activity_task_system_audit_stage"),
            None,
            None,
            language::text(language_id, "activity_task_system_audit_running"),
        );

        let (sender, receiver) = mpsc::channel();
        let context = context.clone();
        std::thread::spawn(move || {
            let result = run_system_audit(
                platform.as_ref(),
                metrics.as_ref(),
                defender.as_ref(),
                windows_version.as_ref(),
                applications.as_ref(),
                cleanup.as_ref(),
            )
            .map_err(|error| error.to_string())
            .and_then(|audit| {
                let paths = if write_report {
                    Some(
                        report_writer
                            .write(&audit)
                            .map_err(|error| error.to_string())?,
                    )
                } else {
                    None
                };
                Ok((audit, paths))
            });

            match &result {
                Ok((audit, Some(_))) => activity.finish(
                    audit.status,
                    language::text(language_id, "activity_task_system_audit_report_saved"),
                ),
                Ok((audit, None)) => activity.finish(
                    audit.status,
                    language::text(language_id, "activity_task_system_audit_complete"),
                ),
                Err(_) => activity.finish(
                    OperationStatus::Failure,
                    language::text(language_id, "activity_task_system_audit_failed"),
                ),
            }
            let _ = sender.send(result);
            context.request_repaint();
        });
        self.pending = Some(receiver);
    }

    fn poll(&mut self, language_id: Language) {
        let received = self.pending.as_ref().map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(Ok((audit, paths)))) => {
                self.pending = None;
                self.result = Some(audit);
                self.report_paths = paths;
                self.error = None;
            }
            Some(Ok(Err(error))) => {
                self.pending = None;
                self.error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.pending = None;
                self.error =
                    Some(language::text(language_id, "system_audit_worker_stopped").to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
    }
}

fn show_result(
    ui: &mut Ui,
    audit: &SystemAuditResult,
    report_paths: Option<&AuditReportPaths>,
    language_id: Language,
    theme: crate::ThemeMode,
) {
    let text = |key| language::text(language_id, key);
    ui.add_space(8.0);
    ui.colored_label(
        app_material::warning(),
        text("system_audit_read_only_partial"),
    );

    crate::material_card(ui, theme, |ui| {
        ui.strong(text("system_audit_resources"));
        egui::Grid::new("unified_system_audit_resources")
            .num_columns(2)
            .show(ui, |ui| {
                audit_row(ui, text("system_audit_platform"), &audit.platform.name);
                audit_row(
                    ui,
                    text("system_audit_elevated"),
                    bool_label(audit.platform.elevated, language_id),
                );
                audit_row(
                    ui,
                    text("system_audit_architecture"),
                    &audit.metrics.architecture,
                );
                audit_row(
                    ui,
                    text("system_audit_processors"),
                    &audit.metrics.logical_processors.to_string(),
                );
                audit_row(
                    ui,
                    text("system_audit_memory_total"),
                    &format_bytes(audit.metrics.total_memory_bytes),
                );
                audit_row(
                    ui,
                    text("system_audit_memory_available"),
                    &format_bytes(audit.metrics.available_memory_bytes),
                );
                audit_row(
                    ui,
                    text("system_audit_system_drive"),
                    &format!(
                        "{} · {} / {}",
                        audit.metrics.system_drive.root,
                        format_bytes(audit.metrics.system_drive.available_bytes),
                        format_bytes(audit.metrics.system_drive.total_bytes)
                    ),
                );
                if let Some(drive) = &audit.metrics.destination_drive {
                    audit_row(
                        ui,
                        text("system_audit_destination_drive"),
                        &format!(
                            "{} · {} / {}",
                            drive.root,
                            format_bytes(drive.available_bytes),
                            format_bytes(drive.total_bytes)
                        ),
                    );
                } else {
                    audit_row(
                        ui,
                        text("system_audit_destination_drive"),
                        text("system_audit_no_destination_drive"),
                    );
                }
            });
    });

    ui.add_space(8.0);
    crate::material_card(ui, theme, |ui| {
        ui.strong(text("system_audit_protection_and_os"));
        egui::Grid::new("unified_system_audit_protection")
            .num_columns(2)
            .show(ui, |ui| {
                match &audit.defender {
                    DefenderStatus::Available(status) => {
                        audit_row(
                            ui,
                            text("system_audit_defender_service"),
                            bool_label(status.service_enabled, language_id),
                        );
                        audit_row(
                            ui,
                            text("system_audit_defender_antivirus"),
                            bool_label(status.antivirus_enabled, language_id),
                        );
                        audit_row(
                            ui,
                            text("system_audit_defender_realtime"),
                            bool_label(status.real_time_protection_enabled, language_id),
                        );
                        audit_row(
                            ui,
                            text("system_audit_quick_scan_age"),
                            &optional_days(status.quick_scan_age_days, language_id),
                        );
                        audit_row(
                            ui,
                            text("system_audit_full_scan_age"),
                            &optional_days(status.full_scan_age_days, language_id),
                        );
                        audit_row(
                            ui,
                            text("system_audit_defender_signature"),
                            status
                                .signature_version
                                .as_deref()
                                .unwrap_or(text("unavailable")),
                        );
                    }
                    DefenderStatus::Unavailable { reason } => {
                        audit_row(ui, text("system_audit_defender"), reason);
                    }
                }
                match &audit.windows_version {
                    WindowsVersionStatus::Available(version) => {
                        let update_revision = version
                            .update_build_revision
                            .map(|revision| revision.to_string())
                            .unwrap_or_else(|| "?".to_owned());
                        audit_row(
                            ui,
                            text("system_audit_windows_version"),
                            &format!("{} ({})", version.product_name, version.version_label),
                        );
                        audit_row(
                            ui,
                            text("system_audit_display_version"),
                            version
                                .display_version
                                .as_deref()
                                .or(version.release_id.as_deref())
                                .unwrap_or(text("unavailable")),
                        );
                        audit_row(
                            ui,
                            text("system_audit_build"),
                            &format!("{}.{}", version.build_number, update_revision),
                        );
                        audit_row(
                            ui,
                            text("system_audit_windows_server"),
                            bool_label(version.is_server, language_id),
                        );
                        audit_row(
                            ui,
                            text("system_audit_windows_10_plus"),
                            bool_label(version.is_windows_10_or_later, language_id),
                        );
                        audit_row(
                            ui,
                            text("system_audit_windows_11_plus"),
                            bool_label(version.is_windows_11_or_later, language_id),
                        );
                    }
                    WindowsVersionStatus::Unavailable { reason } => {
                        audit_row(ui, text("system_audit_windows_version"), reason);
                    }
                }
            });
    });

    ui.add_space(8.0);
    crate::material_card(ui, theme, |ui| {
        ui.strong(text("system_audit_app_inventory"));
        egui::Grid::new("unified_system_audit_inventory")
            .num_columns(2)
            .show(ui, |ui| {
                audit_row(
                    ui,
                    text("system_audit_installed_count"),
                    &audit.installed_applications.applications.len().to_string(),
                );
                audit_row(
                    ui,
                    text("system_audit_reinstall_required"),
                    &audit
                        .installed_applications
                        .manual_reinstall_required_count
                        .to_string(),
                );
                audit_row(
                    ui,
                    text("system_audit_unacknowledged"),
                    &audit
                        .installed_applications
                        .unacknowledged_installed_count
                        .to_string(),
                );
                audit_row(
                    ui,
                    text("system_audit_portable_candidates"),
                    &audit
                        .installed_applications
                        .pending_portable_candidates_count
                        .to_string(),
                );
                audit_row(
                    ui,
                    text("system_audit_migration_ready"),
                    bool_label(audit.installed_applications.ready_for_cleanup, language_id),
                );
                audit_row(
                    ui,
                    text("system_audit_cleanup_candidates"),
                    &audit.cleanup_audit.candidates.len().to_string(),
                );
                let cleanup_bytes = audit
                    .cleanup_audit
                    .candidates
                    .iter()
                    .fold(0_u64, |sum, item| sum.saturating_add(item.byte_count));
                audit_row(
                    ui,
                    text("system_audit_cleanup_bytes"),
                    &format_bytes(cleanup_bytes),
                );
                audit_row(
                    ui,
                    text("system_audit_scan_errors"),
                    &audit.cleanup_audit.scan_errors.len().to_string(),
                );
            });
    });

    ui.collapsing(text("system_audit_application_details"), |ui| {
        for application in audit.installed_applications.applications.iter().take(500) {
            ui.horizontal_wrapped(|ui| {
                ui.strong(&application.name);
                if !application.publisher.is_empty() {
                    ui.label(format!("· {}", application.publisher));
                }
                if !application.version.is_empty() {
                    ui.label(format!("· {}", application.version));
                }
            });
            ui.small(format!(
                "{} · {}: {}",
                application_classification_label(&application.classification, language_id),
                text("system_audit_acknowledged"),
                bool_label(application.acknowledged, language_id)
            ));
            ui.small(format!(
                "{}: {}",
                text("system_audit_install_location"),
                if application.install_location.is_empty() {
                    text("unavailable").to_owned()
                } else {
                    redact_user_profile_path(&application.install_location)
                }
            ));
        }
        if audit.installed_applications.applications.len() > 500 {
            ui.label(text("system_audit_application_details_limited").replace(
                "{count}",
                &audit.installed_applications.applications.len().to_string(),
            ));
        }
    });

    ui.collapsing(text("system_audit_portable_details"), |ui| {
        for (candidate, preflight) in audit
            .installed_applications
            .portable_candidates
            .iter()
            .zip(&audit.migration_preflight)
            .take(200)
        {
            ui.horizontal_wrapped(|ui| {
                ui.strong(&candidate.name);
                ui.label(if candidate.eligible {
                    text("system_audit_candidate_eligible")
                } else {
                    text("system_audit_candidate_excluded")
                });
                ui.label(format!(
                    "{}: {}",
                    text("system_audit_candidate_size"),
                    format_bytes(candidate.byte_count)
                ));
            });
            ui.small(format!(
                "{}: {} · {}: {} · {}: {}",
                text("system_audit_space_preflight"),
                space_status_label(&preflight.space_status, language_id),
                text("system_audit_space_available"),
                preflight
                    .available_bytes
                    .map(format_bytes)
                    .unwrap_or_else(|| text("unavailable").to_owned()),
                text("system_audit_space_required"),
                preflight
                    .required_bytes
                    .map(format_bytes)
                    .unwrap_or_else(|| text("unavailable").to_owned())
            ));
            ui.small(format!(
                "{}: {}",
                text("system_audit_candidate_reason"),
                candidate.reason
            ));
            ui.small(format!(
                "{}: {}",
                text("system_audit_source_path"),
                redact_user_profile_path(&candidate.source_path)
            ));
            ui.small(format!(
                "{}: {}",
                text("system_audit_target_path"),
                redact_user_profile_path(&candidate.target_path)
            ));
        }
        if audit.installed_applications.portable_candidates.len() > 200 {
            ui.label(
                text("system_audit_migration_candidates_limited").replace(
                    "{count}",
                    &audit
                        .installed_applications
                        .portable_candidates
                        .len()
                        .to_string(),
                ),
            );
        }
    });

    ui.collapsing(text("system_audit_cleanup_preview"), |ui| {
        for summary in summarize_candidates(&audit.cleanup_audit.candidates) {
            ui.label(format!(
                "{} · {} · {}",
                summary.category,
                summary.file_count,
                format_bytes(summary.byte_count)
            ));
        }
        if let Some(error) = &audit.cleanup_audit.configuration_error {
            ui.colored_label(app_material::warning(), error);
        }
        for error in audit.cleanup_audit.scan_errors.iter().take(20) {
            ui.colored_label(app_material::warning(), error);
        }
        for candidate in audit.cleanup_audit.candidates.iter().take(200) {
            ui.monospace(format!(
                "{} · {}",
                candidate.relative_path,
                format_bytes(candidate.byte_count)
            ));
        }
        if audit.cleanup_audit.candidates.len() > 200 {
            ui.label(text("system_audit_candidates_limited"));
        }
    });

    if let Some(error) = &audit.installed_applications.configuration_error {
        ui.colored_label(app_material::warning(), error);
    }
    if let Some(paths) = report_paths {
        ui.add_space(8.0);
        crate::material_card(ui, theme, |ui| {
            ui.strong(text("system_audit_reports_saved"));
            egui::Grid::new("unified_system_audit_reports")
                .num_columns(2)
                .show(ui, |ui| {
                    audit_row(ui, "JSON", &paths.json_path);
                    audit_row(ui, "Markdown", &paths.markdown_path);
                    audit_row(ui, "CSV", &paths.applications_csv_path);
                });
        });
    }
}

fn audit_row(ui: &mut Ui, label: &str, value: &str) {
    ui.label(label);
    ui.label(value);
    ui.end_row();
}

fn application_classification_label(
    classification: &ApplicationClassification,
    language_id: Language,
) -> &'static str {
    language::text(
        language_id,
        match classification {
            ApplicationClassification::ManualReinstallRequired => {
                "system_audit_app_class_manual_reinstall"
            }
            ApplicationClassification::UnknownInstallLocation => {
                "system_audit_app_class_unknown_location"
            }
            ApplicationClassification::InstalledOutsideSystemDrive => {
                "system_audit_app_class_outside_system_drive"
            }
        },
    )
}

fn space_status_label(status: &MigrationSpaceStatus, language_id: Language) -> &'static str {
    language::text(
        language_id,
        match status {
            MigrationSpaceStatus::NotChecked => "system_audit_space_not_checked",
            MigrationSpaceStatus::EnoughSpace => "system_audit_space_sufficient",
            MigrationSpaceStatus::InsufficientSpace => "system_audit_space_insufficient",
        },
    )
}

fn optional_days(days: Option<u32>, language_id: Language) -> String {
    days.map(|days| {
        language::text(language_id, "system_audit_days_value").replace("{days}", &days.to_string())
    })
    .unwrap_or_else(|| language::text(language_id, "unavailable").to_owned())
}

fn bool_label(value: bool, language_id: Language) -> &'static str {
    language::text(
        language_id,
        if value {
            "system_audit_yes"
        } else {
            "system_audit_no"
        },
    )
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} {}", UNITS[unit])
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}
