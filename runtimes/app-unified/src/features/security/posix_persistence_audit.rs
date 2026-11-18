use crate::language::Language;
use crate::posix_persistence_audit_scan::{scan, Report};
use eframe::egui;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

#[derive(Default)]
pub struct PosixPersistenceAuditPanel {
    pending: Option<Receiver<Result<Report, String>>>,
    report: Option<Report>,
    error: Option<String>,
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
                        .replace("{findings}", &report.findings.len().to_string()),
                );
                if report.truncated {
                    ui.colored_label(app_material::warning(), text("posix_persistence_truncated"));
                }
                for warning in &report.warnings {
                    ui.small(text(warning));
                }
                if report.findings.is_empty() && !report.truncated && report.warnings.is_empty() {
                    ui.colored_label(
                        app_material::success(),
                        text("posix_persistence_no_findings"),
                    );
                }
                egui::ScrollArea::vertical()
                    .max_height(240.0)
                    .show(ui, |ui| {
                        for (source, entry, reason_key) in &report.findings {
                            ui.colored_label(
                                app_material::warning(),
                                format!("{} · {}", source, text(reason_key)),
                            );
                            ui.small(entry);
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
        thread::spawn(move || {
            let _ = sender.send(scan());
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
