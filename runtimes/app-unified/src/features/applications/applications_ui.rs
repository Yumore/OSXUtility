use crate::{loading, material_card, UnifiedApp};
use eframe::egui;

impl UnifiedApp {
    pub(super) fn show_applications(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Installed applications");
            if ui
                .add_enabled(self.pending_scan.is_none(), egui::Button::new("Refresh"))
                .clicked()
            {
                self.refresh_applications();
            }
        });
        ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Filter applications"));
        if self.pending_scan.is_some() && self.applications.is_empty() {
            loading(ui, "Scanning applications...");
            return;
        }
        if self.pending_scan.is_some() {
            loading(ui, "Refreshing applications...");
        }
        let query = self.search.to_lowercase();
        ui.add_space(8.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            for app in self
                .applications
                .iter()
                .filter(|app| app.name.to_lowercase().contains(&query))
            {
                material_card(ui, self.theme, |ui| {
                    ui.strong(&app.name);
                    if !app.version.is_empty() {
                        ui.label(format!("Version {}", app.version));
                    }
                    ui.small(format!("{} · {}", app.source, app.location));
                });
                ui.add_space(8.0);
            }
        });
    }
}
