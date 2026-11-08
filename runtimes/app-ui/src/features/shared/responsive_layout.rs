use eframe::egui;

pub(crate) fn field_row(ui: &mut egui::Ui, add_fields: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal_wrapped(add_fields);
}

pub(crate) fn field_group(
    ui: &mut egui::Ui,
    label: &str,
    preferred_control_width: f32,
    add_control: impl FnOnce(&mut egui::Ui, f32),
) {
    let font_id = ui.style().text_styles[&egui::TextStyle::Body].clone();
    let text_color = ui.visuals().text_color();
    let label_width = ui.fonts(|fonts| {
        fonts
            .layout_no_wrap(label.to_owned(), font_id, text_color)
            .size()
            .x
    });
    let spacing = ui.spacing().item_spacing.x;
    let row_width = ui.max_rect().width();
    let required_width = label_width + spacing + preferred_control_width;

    if row_width < required_width {
        ui.vertical(|ui| {
            ui.label(label);
            add_control(ui, row_width);
        });
    } else {
        ui.horizontal(|ui| {
            ui.label(label);
            add_control(ui, preferred_control_width);
        });
    }
}
