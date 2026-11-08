use crate::{loading, material_card, platform, security, UnifiedApp};
use eframe::egui;
use std::sync::mpsc;

impl UnifiedApp {
    pub(super) fn show_security(&mut self, ui: &mut egui::Ui) {
        ui.heading("File scan");
        ui.label("Scan one file with an installed ClamAV engine.");
        material_card(ui, self.theme, |ui| {
            ui.add(egui::TextEdit::singleline(&mut self.scan_path).hint_text("Absolute file path"));
            let ready = self.pending_security_scan.is_none()
                && platform::clamav_executable().is_some()
                && !self.scan_path.trim().is_empty();
            if ui
                .add_enabled(ready, egui::Button::new("Scan file"))
                .clicked()
            {
                let path = self.scan_path.clone();
                let (sender, receiver) = mpsc::channel();
                std::thread::spawn(move || {
                    let _ = sender.send(security::scan_file(&path));
                });
                self.pending_security_scan = Some(receiver);
                self.scan_result.clear();
            }
        });
        if platform::clamav_executable().is_none() {
            ui.label("Install clamscan to enable this feature.");
        }
        if self.pending_security_scan.is_some() {
            loading(ui, "Scanning...");
        }
        if !self.scan_result.is_empty() {
            ui.add_space(12.0);
            material_card(ui, self.theme, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| ui.monospace(&self.scan_result));
            });
        }
    }
}
