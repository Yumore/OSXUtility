use crate::monitoring::Snapshot;
use eframe::egui;

const VIEWPORT_ID: &str = "desktop-performance-overlay";
pub(super) const VIEWPORT_TITLE: &str = "OSXUtility · Desktop performance";
const WINDOW_SIZE: [f32; 2] = [300.0, 78.0];

pub(super) fn show(context: &egui::Context, snapshot: Option<&Snapshot>, enabled: bool) -> bool {
    if !enabled {
        return false;
    }

    let builder = egui::ViewportBuilder::default()
        .with_title(VIEWPORT_TITLE)
        .with_inner_size(WINDOW_SIZE)
        .with_min_inner_size(WINDOW_SIZE)
        .with_max_inner_size(WINDOW_SIZE)
        .with_resizable(false)
        .with_decorations(false)
        .with_transparent(true)
        .with_has_shadow(false)
        .with_always_on_top()
        .with_mouse_passthrough(true)
        .with_active(false)
        .with_taskbar(false);
    #[cfg(not(target_os = "macos"))]
    let builder = {
        let root_window_position = context.input(|input| {
            input.viewport().outer_rect.map(|rect| {
                egui::pos2(
                    (rect.max.x - WINDOW_SIZE[0] - 24.0).max(rect.min.x + 8.0),
                    rect.min.y + 24.0,
                )
            })
        });
        if let Some(position) = root_window_position {
            builder.with_position(position)
        } else {
            builder
        }
    };

    let mut close_requested = false;
    context.show_viewport_immediate(
        egui::ViewportId::from_hash_of(VIEWPORT_ID),
        builder,
        |viewport_context, class| {
            close_requested = class == egui::ViewportClass::Immediate
                && viewport_context.input(|input| input.viewport().close_requested());
            if close_requested {
                return;
            }
            if class == egui::ViewportClass::Embedded {
                egui::Window::new(VIEWPORT_TITLE)
                    .fixed_size(WINDOW_SIZE)
                    .resizable(false)
                    .title_bar(false)
                    .collapsible(false)
                    .frame(egui::Frame::NONE)
                    .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-24.0, 24.0))
                    .show(viewport_context, |ui| draw_overlay(ui, snapshot));
            } else {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(viewport_context, |ui| draw_overlay(ui, snapshot));
            }
        },
    );
    close_requested
}

fn draw_overlay(ui: &mut egui::Ui, snapshot: Option<&Snapshot>) {
    let rect = ui.max_rect();
    let painter = ui.painter();
    painter.rect_filled(
        rect.translate(egui::vec2(0.0, 3.0)).shrink(1.0),
        egui::CornerRadius::same(18),
        egui::Color32::from_black_alpha(56),
    );
    painter.rect_filled(
        rect.shrink(1.0),
        egui::CornerRadius::same(18),
        egui::Color32::from_rgba_unmultiplied(17, 24, 39, 240),
    );
    painter.rect_stroke(
        rect.shrink(1.0),
        egui::CornerRadius::same(18),
        egui::Stroke::new(1.0_f32, egui::Color32::from_white_alpha(36)),
        egui::StrokeKind::Inside,
    );

    let content = rect.shrink2(egui::vec2(18.0, 13.0));
    let label_color = egui::Color32::from_white_alpha(160);
    let value_color = egui::Color32::WHITE;
    let cpu = snapshot.map(|value| format!("{:.0}%", value.cpu_percent));
    let memory = snapshot
        .map(memory_percent)
        .unwrap_or_else(|| "--".to_owned());
    let download = snapshot
        .and_then(|value| total_rate(value.networks.iter().map(|network| network.receive_rate)));
    let upload = snapshot
        .and_then(|value| total_rate(value.networks.iter().map(|network| network.transmit_rate)));

    draw_metric(
        painter,
        egui::pos2(content.left(), content.top()),
        "CPU",
        cpu.as_deref().unwrap_or("--"),
        label_color,
        value_color,
    );
    draw_separator(painter, content.left() + 64.0, content.center().y);
    draw_metric(
        painter,
        egui::pos2(content.left() + 77.0, content.top()),
        "RAM",
        &memory,
        label_color,
        value_color,
    );
    draw_separator(painter, content.left() + 141.0, content.center().y);
    draw_rate(
        painter,
        egui::pos2(content.left() + 154.0, content.top() + 3.0),
        "↓",
        rate_text(download),
        egui::Color32::from_rgb(255, 91, 88),
    );
    draw_rate(
        painter,
        egui::pos2(content.left() + 154.0, content.top() + 24.0),
        "↑",
        rate_text(upload),
        egui::Color32::from_rgb(98, 169, 255),
    );
}

fn draw_metric(
    painter: &egui::Painter,
    position: egui::Pos2,
    title: &str,
    value: &str,
    label_color: egui::Color32,
    value_color: egui::Color32,
) {
    painter.text(
        position,
        egui::Align2::LEFT_TOP,
        title,
        egui::FontId::proportional(12.0),
        label_color,
    );
    painter.text(
        position + egui::vec2(0.0, 20.0),
        egui::Align2::LEFT_TOP,
        value,
        egui::FontId::new(20.0, egui::FontFamily::Monospace),
        value_color,
    );
}

fn draw_separator(painter: &egui::Painter, x: f32, center_y: f32) {
    painter.line_segment(
        [
            egui::pos2(x, center_y - 18.0),
            egui::pos2(x, center_y + 18.0),
        ],
        egui::Stroke::new(1.0_f32, egui::Color32::from_white_alpha(72)),
    );
}

fn draw_rate(
    painter: &egui::Painter,
    position: egui::Pos2,
    symbol: &str,
    rate: String,
    color: egui::Color32,
) {
    painter.text(
        position,
        egui::Align2::LEFT_TOP,
        symbol,
        egui::FontId::proportional(12.0),
        color,
    );
    painter.text(
        position + egui::vec2(15.0, 0.0),
        egui::Align2::LEFT_TOP,
        rate,
        egui::FontId::new(12.0, egui::FontFamily::Monospace),
        egui::Color32::WHITE,
    );
}

fn memory_percent(snapshot: &Snapshot) -> String {
    if snapshot.total_memory == 0 {
        return "--".to_owned();
    }
    format!(
        "{:.0}%",
        snapshot.used_memory.min(snapshot.total_memory) as f64 / snapshot.total_memory as f64
            * 100.0
    )
}

fn total_rate(rates: impl Iterator<Item = Option<f64>>) -> Option<f64> {
    let mut observed = false;
    let total = rates
        .flatten()
        .filter(|rate| rate.is_finite() && *rate >= 0.0)
        .inspect(|_| observed = true)
        .sum::<f64>();
    observed.then_some(total)
}

fn rate_text(bytes_per_second: Option<f64>) -> String {
    bytes_per_second.map_or_else(
        || "-- K/s".to_owned(),
        |rate| format!("{:.1} K/s", rate / 1_024.0),
    )
}
