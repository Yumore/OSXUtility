use crate::{UnifiedApp, language, material_card};
use eframe::egui::{self, RichText};

impl UnifiedApp {
    pub(super) fn show_activity(&self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        ui.heading(language::text(language, "activity_title"));
        ui.label(language::text(language, "activity_description"));
        ui.add_space(12.0);
        if let Some(error) = &self.automation_notice {
            ui.colored_label(app_material::error(), error);
        }

        material_card(ui, self.theme, |ui| {
            if self.automation.actions.is_empty() {
                ui.label(language::text(language, "activity_empty"));
                return;
            }

            egui::ScrollArea::vertical()
                .id_salt("activity_recent_operations")
                .max_height(620.0)
                .show(ui, |ui| {
                    for event in self.automation.actions.iter().take(40) {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(RichText::new(&event.action));
                            if !event.target.is_empty() {
                                ui.label(&event.target);
                            }
                        });
                        if !event.detail.is_empty() {
                            ui.label(&event.detail);
                        }
                        ui.small(crate::memory_automation::format_timestamp(
                            event.captured_at_millis,
                        ));
                        ui.separator();
                    }
                });
        });
    }
}
