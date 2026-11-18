use crate::language::Language;
use crate::posix_kudu_malware_scanner::PosixKuduMalwareScanner;
use app_core::cancellation::CancellationToken;
use app_core::malware_scan_core::{KuduMalwareScanProvider, MalwareScanResult};
use app_platform_posix::PosixMalwareActionProvider;
use eframe::egui;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

pub struct PosixPersistenceAuditPanel {
    pending: Option<Receiver<Result<MalwareScanResult, String>>>,
    report: Option<MalwareScanResult>,
    error: Option<String>,
    scan_roots: Vec<PathBuf>,
    registrar: Arc<PosixMalwareActionProvider>,
}

impl Default for PosixPersistenceAuditPanel {
    fn default() -> Self {
        let scan_roots = crate::posix_kudu_malware_scanner::default_posix_malware_scan_roots();
        Self {
            pending: None,
            report: None,
            error: None,
            registrar: Arc::new(PosixMalwareActionProvider::new(scan_roots.clone())),
            scan_roots,
        }
    }
}

impl PosixPersistenceAuditPanel {
    pub fn is_busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        language: Language,
        other_operations_busy: bool,
    ) {
        self.poll(ui.ctx(), language);
        let text = |key| crate::language::text(language, key);
        crate::material_card(ui, theme, |ui| {
            ui.heading(text("posix_persistence_title"));
            ui.label(text("posix_persistence_description"));
            if ui
                .add_enabled(
                    !self.is_busy() && !other_operations_busy,
                    egui::Button::new(text("posix_persistence_scan")),
                )
                .clicked()
            {
                self.start_scan();
            }
            if self.is_busy() {
                crate::loading(ui, text("posix_persistence_running"));
            }
            if let Some(error) = &self.error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some(report) = &self.report {
                ui.label(
                    text("posix_persistence_summary")
                        .replace("{items}", &report.items_reviewed.to_string())
                        .replace("{findings}", &report.advisories.len().to_string())
                        .replace("{files}", &report.files_scanned.to_string())
                        .replace("{threats}", &report.threats.len().to_string()),
                );
                if report.warnings.iter().any(|warning| {
                    matches!(
                        warning.as_str(),
                        "posix_persistence_truncated"
                            | "posix_persistence_output_limited"
                            | "posix_persistence_files_limited"
                    )
                }) {
                    ui.colored_label(app_material::warning(), text("posix_persistence_truncated"));
                }
                for warning in &report.warnings {
                    ui.small(text(warning));
                }
                if report.advisories.is_empty()
                    && report.threats.is_empty()
                    && !report.partial
                    && report.warnings.is_empty()
                {
                    ui.colored_label(
                        app_material::success(),
                        text("posix_persistence_no_findings"),
                    );
                }
                if !report.threats.is_empty() {
                    ui.separator();
                    ui.strong(text("posix_file_scan_findings"));
                    for threat in report.threats.iter().take(50) {
                        ui.colored_label(
                            app_material::error(),
                            format!(
                                "{} · {}",
                                safe_display(&threat.detection_name, 256),
                                safe_display(&threat.path, 768),
                            ),
                        );
                    }
                    if report.threats.len() > 50 {
                        ui.small(
                            text("posix_file_scan_findings_limited")
                                .replace("{count}", &report.threats.len().to_string()),
                        );
                    }
                }
                egui::ScrollArea::vertical()
                    .max_height(240.0)
                    .show(ui, |ui| {
                        for advisory in &report.advisories {
                            ui.colored_label(
                                app_material::warning(),
                                format!(
                                    "{} · {}",
                                    advisory.location,
                                    text(&advisory.detection_name)
                                ),
                            );
                            ui.small(&advisory.details);
                        }
                    });
            }
        });
    }

    fn start_scan(&mut self) {
        if self.is_busy() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let scan_roots = self.scan_roots.clone();
        let registrar = Arc::clone(&self.registrar);
        thread::spawn(move || {
            let scanner = PosixKuduMalwareScanner::new(scan_roots, registrar);
            let cancellation = CancellationToken::default();
            let result = scanner.scan(&cancellation, &mut |_| {});
            let _ = sender.send(result);
        });
        self.report = None;
        self.error = None;
        self.pending = Some(receiver);
    }

    fn poll(&mut self, context: &egui::Context, language: Language) {
        let Some(receiver) = &self.pending else {
            return;
        };
        match receiver.try_recv() {
            Ok(result) => {
                self.pending = None;
                match result {
                    Ok(report) => self.report = Some(report),
                    Err(error) => self.error = Some(error),
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.pending = None;
                self.error = Some(
                    crate::language::text(language, "posix_persistence_unexpected").to_owned(),
                );
            }
            Err(mpsc::TryRecvError::Empty) => {
                context.request_repaint_after(Duration::from_millis(100));
            }
        }
    }
}

fn safe_display(value: &str, max_chars: usize) -> String {
    value
        .chars()
        .filter(|character| !character.is_control())
        .take(max_chars)
        .collect()
}
