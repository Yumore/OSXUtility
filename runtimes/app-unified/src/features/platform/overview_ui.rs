use crate::{material_card, UnifiedApp};
use app_material::palette;
use eframe::egui::{self, RichText};

impl UnifiedApp {
    pub(super) fn show_overview(&self, ui: &mut egui::Ui) {
        ui.heading("System overview");
        ui.label(format!(
            "{} · {} installed applications",
            self.platform.snapshot.name,
            self.applications.len()
        ));
        ui.add_space(16.0);
        ui.heading("Available integrations");
        ui.add_space(8.0);
        for capability in &self.platform.capabilities {
            material_card(ui, self.theme, |ui| {
                ui.horizontal(|ui| {
                    let color = if capability.available {
                        app_material::success()
                    } else {
                        app_material::warning()
                    };
                    ui.label(RichText::new("●").color(color));
                    ui.strong(capability.name);
                    ui.label(
                        RichText::new(capability.detail).color(palette(self.theme).text_secondary),
                    );
                });
            });
            ui.add_space(8.0);
        }
    }
}
