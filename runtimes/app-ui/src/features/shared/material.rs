use eframe::egui::{self, Color32, Rounding, Stroke, Visuals};

pub(crate) fn primary() -> Color32 {
    Color32::from_rgb(2, 119, 189)
}

pub(crate) fn primary_container() -> Color32 {
    Color32::from_rgb(225, 245, 254)
}

pub(crate) fn surface() -> Color32 {
    Color32::from_rgb(250, 252, 253)
}

pub(crate) fn surface_variant() -> Color32 {
    Color32::from_rgb(241, 247, 250)
}

pub(crate) fn outline_variant() -> Color32 {
    Color32::from_rgb(219, 230, 236)
}

pub(crate) const fn text_secondary() -> Color32 {
    Color32::from_rgb(92, 108, 139)
}

pub(crate) fn table_header(ui: &mut egui::Ui, label: &str) {
    ui.label(
        egui::RichText::new(label)
            .strong()
            .color(text_secondary()),
    );
}

pub(crate) fn apply_content_spacing(ui: &mut egui::Ui) {
    let spacing = ui.spacing_mut();
    spacing.item_spacing = egui::vec2(10.0, 7.0);
    spacing.button_padding = egui::vec2(12.0, 6.0);
}

pub(crate) fn success() -> Color32 {
    Color32::from_rgb(46, 125, 50)
}

pub(crate) fn warning() -> Color32 {
    Color32::from_rgb(155, 100, 0)
}

pub(crate) fn error() -> Color32 {
    Color32::from_rgb(179, 38, 30)
}

pub fn apply_material_theme(context: &egui::Context) {
    let mut visuals = Visuals::light();
    visuals.panel_fill = surface();
    visuals.window_fill = Color32::WHITE;
    visuals.extreme_bg_color = Color32::WHITE;
    visuals.faint_bg_color = surface_variant();
    visuals.hyperlink_color = primary();
    visuals.widgets.noninteractive.bg_fill = surface();
    visuals.widgets.noninteractive.rounding = Rounding::same(4.0);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(0.0_f32, outline_variant());
    visuals.widgets.inactive.bg_fill = surface_variant();
    visuals.widgets.inactive.rounding = Rounding::same(6.0);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, outline_variant());
    visuals.widgets.hovered.bg_fill = primary_container();
    visuals.widgets.hovered.rounding = Rounding::same(6.0);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, outline_variant());
    visuals.widgets.active.bg_fill = primary_container();
    visuals.widgets.active.rounding = Rounding::same(6.0);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, primary());
    visuals.selection.bg_fill = primary_container();
    visuals.selection.stroke = Stroke::new(1.0_f32, primary());
    context.set_visuals(visuals);

    let mut style = (*context.style()).clone();
    style.spacing.item_spacing = egui::vec2(10.0, 7.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.window_margin = egui::Margin::same(14.0);
    context.set_style(style);
}
