use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Visuals};

mod theme_preference;
pub use theme_preference::ThemePreference;

/// Shared minimum height for buttons, single-line text fields, and other primary controls.
pub const CONTROL_HEIGHT: f32 = 40.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ThemeMode {
    Light,
    Dark,
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub primary: Color32,
    pub on_primary: Color32,
    pub primary_container: Color32,
    pub surface: Color32,
    pub surface_container: Color32,
    pub outline_variant: Color32,
    pub text: Color32,
    pub text_secondary: Color32,
}

pub fn palette(mode: ThemeMode) -> Palette {
    match mode {
        ThemeMode::Light => Palette {
            primary: Color32::from_rgb(103, 80, 164),
            on_primary: Color32::WHITE,
            primary_container: Color32::from_rgb(234, 221, 255),
            surface: Color32::from_rgb(255, 251, 254),
            surface_container: Color32::from_rgb(247, 242, 250),
            outline_variant: Color32::from_rgb(202, 196, 208),
            text: Color32::from_rgb(28, 27, 31),
            text_secondary: Color32::from_rgb(73, 69, 79),
        },
        ThemeMode::Dark => Palette {
            primary: Color32::from_rgb(208, 188, 255),
            on_primary: Color32::from_rgb(56, 30, 114),
            primary_container: Color32::from_rgb(79, 55, 139),
            surface: Color32::from_rgb(20, 18, 24),
            surface_container: Color32::from_rgb(33, 31, 38),
            outline_variant: Color32::from_rgb(73, 69, 79),
            text: Color32::from_rgb(230, 225, 229),
            text_secondary: Color32::from_rgb(202, 196, 208),
        },
    }
}

pub fn apply_material_theme(context: &egui::Context) {
    apply_theme_preference(context, ThemePreference::System);
}

pub fn apply_theme(context: &egui::Context, mode: ThemeMode) {
    let preference = match mode {
        ThemeMode::Light => ThemePreference::Light,
        ThemeMode::Dark => ThemePreference::Dark,
    };
    apply_theme_preference(context, preference);
}

pub fn apply_theme_preference(context: &egui::Context, preference: ThemePreference) {
    apply_theme_mode(context, ThemeMode::Light);
    apply_theme_mode(context, ThemeMode::Dark);
    let preference = match preference {
        ThemePreference::System => egui::ThemePreference::System,
        ThemePreference::Light => egui::ThemePreference::Light,
        ThemePreference::Dark => egui::ThemePreference::Dark,
    };
    context.set_theme(preference);
}

fn apply_theme_mode(context: &egui::Context, mode: ThemeMode) {
    let colors = palette(mode);
    let mut visuals = if mode == ThemeMode::Dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.panel_fill = colors.surface;
    visuals.window_fill = colors.surface_container;
    visuals.extreme_bg_color = colors.surface_container;
    visuals.faint_bg_color = colors.surface_container;
    visuals.hyperlink_color = colors.primary;
    visuals.override_text_color = Some(colors.text);
    visuals.widgets.noninteractive.bg_fill = colors.surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, colors.outline_variant);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(12);
    visuals.widgets.inactive.bg_fill = colors.surface_container;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, colors.outline_variant);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(12);
    visuals.widgets.hovered.bg_fill = colors.primary_container;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, colors.primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(12);
    visuals.widgets.active.bg_fill = colors.primary_container;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, colors.primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(12);
    visuals.selection.bg_fill = colors.primary_container;
    visuals.selection.stroke = Stroke::new(1.0_f32, colors.primary);
    let theme = match mode {
        ThemeMode::Light => egui::Theme::Light,
        ThemeMode::Dark => egui::Theme::Dark,
    };
    context.set_visuals_of(theme, visuals);

    context.style_mut_of(theme, |style| {
        style.spacing.item_spacing = egui::vec2(12.0, 10.0);
        style.spacing.button_padding = egui::vec2(14.0, 8.0);
        style.spacing.interact_size.y = CONTROL_HEIGHT;
        style.spacing.window_margin = egui::Margin::same(20);
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(24.0, FontFamily::Proportional),
        );
    });
}

// Compatibility helpers for the existing Windows panels.
pub fn primary() -> Color32 {
    palette(ThemeMode::Light).primary
}

pub fn primary_container() -> Color32 {
    palette(ThemeMode::Light).primary_container
}

pub fn surface() -> Color32 {
    palette(ThemeMode::Light).surface
}

pub fn surface_variant() -> Color32 {
    palette(ThemeMode::Light).surface_container
}

pub fn outline_variant() -> Color32 {
    palette(ThemeMode::Light).outline_variant
}

pub const fn text_secondary() -> Color32 {
    Color32::from_rgb(73, 69, 79)
}

pub fn table_header(ui: &mut egui::Ui, label: &str) {
    ui.label(egui::RichText::new(label).strong().color(text_secondary()));
}

pub fn apply_content_spacing(ui: &mut egui::Ui) {
    let spacing = ui.spacing_mut();
    spacing.item_spacing = egui::vec2(12.0, 10.0);
    spacing.button_padding = egui::vec2(14.0, 8.0);
    spacing.interact_size.y = CONTROL_HEIGHT;
}

pub fn success() -> Color32 {
    Color32::from_rgb(46, 125, 50)
}

pub fn warning() -> Color32 {
    Color32::from_rgb(155, 100, 0)
}

pub fn error() -> Color32 {
    Color32::from_rgb(179, 38, 30)
}

pub fn diff_added(mode: ThemeMode) -> Color32 {
    match mode {
        ThemeMode::Light => Color32::from_rgb(46, 125, 50),
        ThemeMode::Dark => Color32::from_rgb(129, 199, 132),
    }
}

pub fn diff_removed(mode: ThemeMode) -> Color32 {
    match mode {
        ThemeMode::Light => Color32::from_rgb(179, 38, 30),
        ThemeMode::Dark => Color32::from_rgb(242, 184, 181),
    }
}
