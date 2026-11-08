use crate::{loading, material_card, UnifiedApp};
#[cfg(windows)]
use app_core::rootkit_detect::run_rootkit_detection;
use app_core::rootkit_detect::{RootkitDetectionResult, RootkitStatus};
use eframe::egui;
#[cfg(windows)]
use std::sync::mpsc;
use std::sync::mpsc::{Receiver, TryRecvError};

pub struct Operations {
    result: Option<RootkitDetectionResult>,
    error: Option<String>,
    pending_scan: Option<Receiver<Result<RootkitDetectionResult, String>>>,
    #[cfg(windows)]
    provider: app_platform_windows::WindowsRootkitAudit,
}

impl Default for Operations {
    fn default() -> Self {
        Self {
            result: None,
            error: None,
            pending_scan: None,
            #[cfg(windows)]
            provider: app_platform_windows::WindowsRootkitAudit,
        }
    }
}

impl Operations {
    pub(super) fn is_running(&self) -> bool {
        self.pending_scan.is_some()
    }

    fn start(&mut self) {
        if self.is_running() {
            return;
        }
        #[cfg(windows)]
        {
            let provider = self.provider;
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let result = run_rootkit_detection(&provider);
                let _ = sender.send(Ok(result));
            });
            self.result = None;
            self.error = None;
            self.pending_scan = Some(receiver);
        }
        #[cfg(not(windows))]
        {
            self.error = Some("The Windows rootkit audit is available only on Windows.".to_owned());
        }
    }
}

pub(super) fn show(app: &mut UnifiedApp, ui: &mut egui::Ui) {
    let can_start = !app.security_operation_running();
    let operations = &mut app.rootkit_operations;
    ui.heading("Windows rootkit heuristic audit");
    ui.label("Compares process enumeration, reviews service and startup paths, checks Hosts mappings, and inspects running driver names. Findings are heuristic review signals, not proof of infection; this read-only audit does not change system state.");
    ui.small("The Windows provider does not expose progress or cancellation. WMI queries may take time; the audit runs in a background thread.");
    material_card(ui, app.theme, |ui| {
        if ui
            .add_enabled(
                can_start && !operations.is_running(),
                egui::Button::new("Start read-only rootkit audit"),
            )
            .clicked()
        {
            operations.start();
        }
        if operations.is_running() {
            loading(
                ui,
                "Checking Windows processes, services, startup items, Hosts, and drivers...",
            );
        }
        if let Some(error) = &operations.error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(result) = &operations.result {
            let color = match result.status {
                RootkitStatus::Success => app_material::success(),
                RootkitStatus::Partial => app_material::warning(),
                RootkitStatus::Failure => app_material::error(),
            };
            ui.colored_label(color, &result.message);
            ui.small(format!(
                "{} · {} check(s) · {} review finding(s)",
                result.status.as_str(),
                result.checks.len(),
                result.total_findings
            ));
            let mut remaining = 500usize;
            for check in &result.checks {
                let shown = check.findings.len().min(remaining);
                remaining = remaining.saturating_sub(shown);
                ui.collapsing(
                    format!(
                        "{} · {} item(s) · {} finding(s)",
                        check.check,
                        check.scanned_count,
                        check.findings.len()
                    ),
                    |ui| {
                        if let Some(error) = &check.error {
                            ui.colored_label(app_material::warning(), error);
                        }
                        if check.findings.is_empty() {
                            ui.label(if check.available {
                                "No heuristic findings were returned."
                            } else {
                                "This check was unavailable."
                            });
                        }
                        for finding in check.findings.iter().take(shown) {
                            let color = if finding.risk_level >= 3 {
                                app_material::error()
                            } else {
                                app_material::warning()
                            };
                            ui.colored_label(
                                color,
                                format!(
                                    "[{}] {} · {}",
                                    finding.risk_level, finding.kind, finding.name
                                ),
                            );
                            ui.small(&finding.description);
                        }
                        if shown < check.findings.len() {
                            ui.small(format!(
                                "Showing {shown} of {} findings in this check.",
                                check.findings.len()
                            ));
                        }
                    },
                );
            }
            if result.total_findings > 500 {
                ui.colored_label(
                    app_material::warning(),
                    format!(
                        "Showing at most 500 of {} total findings.",
                        result.total_findings
                    ),
                );
            }
        }
    });
}

pub(super) fn poll(app: &mut UnifiedApp, context: &egui::Context) {
    let received = app
        .rootkit_operations
        .pending_scan
        .as_ref()
        .map(Receiver::try_recv);
    match received {
        Some(Ok(result)) => {
            let detail = match result {
                Ok(result) => {
                    let detail = format!("{} · {}", result.status.as_str(), result.message);
                    app.rootkit_operations.result = Some(result);
                    detail
                }
                Err(error) => {
                    app.rootkit_operations.error = Some(error.clone());
                    error
                }
            };
            app.rootkit_operations.pending_scan = None;
            app.record_automation_action("Windows Rootkit Heuristic Audit", "Windows", &detail);
        }
        Some(Err(TryRecvError::Disconnected)) => {
            app.rootkit_operations.pending_scan = None;
            app.rootkit_operations.error =
                Some("Windows rootkit audit task stopped unexpectedly.".to_owned());
            app.record_automation_action(
                "Windows Rootkit Heuristic Audit",
                "Windows",
                "Audit task stopped unexpectedly.",
            );
        }
        Some(Err(TryRecvError::Empty)) => {
            context.request_repaint_after(std::time::Duration::from_millis(100));
        }
        None => {}
    }
}
