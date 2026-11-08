use eframe::egui::{self, Color32, RichText};

pub(crate) enum FeatureCardAction {
    RunCheck,
    OpenDetails,
}

pub(crate) fn show_card(
    ui: &mut egui::Ui,
    title: &str,
    description: &str,
    status: &str,
    status_color: Color32,
    recommendation: &str,
    summary: Option<&str>,
    freshness: Option<&str>,
    action_label: &str,
    action_enabled: bool,
    can_check: bool,
) -> Option<FeatureCardAction> {
    let mut action = None;
    egui::Frame::group(ui.style())
        .fill(crate::material::surface())
        .stroke(egui::Stroke::new(
            1.0_f32,
            crate::material::outline_variant(),
        ))
        .inner_margin(egui::Margin::same(12.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(title).strong().size(16.0));
                ui.label(RichText::new(status).small().strong().color(status_color));
            });
            ui.add_space(4.0);
            ui.label(description);
            ui.add_space(5.0);
            ui.label(RichText::new(recommendation).small());

            if let Some(summary) = summary {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(compact_card_text(summary, 180))
                        .small()
                        .color(crate::material::text_secondary()),
                )
                .on_hover_text(summary);
            }
            if let Some(freshness) = freshness {
                ui.small(freshness);
            }

            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(action_enabled, egui::Button::new(action_label))
                    .clicked()
                {
                    action = Some(if can_check {
                        FeatureCardAction::RunCheck
                    } else {
                        FeatureCardAction::OpenDetails
                    });
                }
                if can_check && ui.button("查看详情").clicked() {
                    action = Some(FeatureCardAction::OpenDetails);
                }
            });
        });
    action
}

fn compact_card_text(value: &str, max_characters: usize) -> String {
    let mut characters = value.chars();
    let compact = characters.by_ref().take(max_characters).collect::<String>();
    if characters.next().is_some() {
        format!("{compact}…")
    } else {
        compact
    }
}
