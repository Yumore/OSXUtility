use crate::language::{self, Language};
use app_agent::extensions::{
    ExtensionPanel, PanelAnchor, PanelHighlight, PanelHighlightColor, PanelLayout,
};
use eframe::egui::{self, Align2, Color32, Frame, Id, Order, Pos2, Rect, Stroke, TextFormat};
use egui::text::LayoutJob;

const CHARACTER_WIDTH: f32 = 8.0;
const CHARACTER_HEIGHT: f32 = 20.0;

pub(super) fn render_footer_panels(
    ui: &mut egui::Ui,
    panels: &[(String, ExtensionPanel)],
    omitted: usize,
    language: Language,
) {
    let available_width = ui.available_width();
    let footer = panels
        .iter()
        .filter(|(_, panel)| {
            panel.layout == PanelLayout::Footer
                && available_width >= panel.min_screen_width as f32 * CHARACTER_WIDTH
        })
        .collect::<Vec<_>>();
    if !footer.is_empty() {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            for (_, panel) in footer {
                render_panel_card(ui, panel);
            }
        });
    }
    if omitted > 0 {
        ui.weak(language::text(
            language,
            "agent_chat_extension_panels_limited",
        ));
    }
}

pub(super) fn render_anchored_panels(
    ctx: &egui::Context,
    content_rect: Rect,
    panels: &[(String, ExtensionPanel)],
) {
    for (key, panel) in panels {
        if panel.layout != PanelLayout::Overlay
            || content_rect.width() < panel.min_screen_width as f32 * CHARACTER_WIDTH
        {
            continue;
        }
        let anchor = area_anchor(panel.anchor);
        let offset = egui::vec2(
            panel.offset_x as f32 * CHARACTER_WIDTH,
            panel.offset_y as f32 * CHARACTER_HEIGHT,
        );
        egui::Area::new(Id::new(("pi-rust-extension-panel", key)))
            .order(Order::Foreground)
            .pivot(anchor)
            .fixed_pos(anchor_position(content_rect, panel.anchor) + offset)
            .constrain_to(content_rect)
            .constrain(true)
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_width(panel.width as f32 * CHARACTER_WIDTH);
                render_panel_card(ui, panel);
            });
    }
}

pub(super) fn show_sidebar_panels(ui: &mut egui::Ui, panels: &[(String, ExtensionPanel)]) {
    let available_width = ui.available_width();
    let left = sidebar_panels(panels, true, available_width);
    let right = sidebar_panels(panels, false, available_width);
    if left.is_empty() && right.is_empty() {
        return;
    }
    let left_width = sidebar_width(&left);
    let right_width = sidebar_width(&right);
    if available_width - left_width - right_width < 48.0 * CHARACTER_WIDTH {
        return;
    }
    let height = ui.available_height();
    if !left.is_empty() {
        egui::SidePanel::left(Id::new("pi-rust-extension-sidebar-left"))
            .resizable(false)
            .show_separator_line(true)
            .exact_width(left_width)
            .frame(Frame::NONE)
            .show_inside(ui, |ui| render_sidebar_rail(ui, &left, height));
    }
    if !right.is_empty() {
        egui::SidePanel::right(Id::new("pi-rust-extension-sidebar-right"))
            .resizable(false)
            .show_separator_line(true)
            .exact_width(right_width)
            .frame(Frame::NONE)
            .show_inside(ui, |ui| render_sidebar_rail(ui, &right, height));
    }
}

fn sidebar_panels<'a>(
    panels: &'a [(String, ExtensionPanel)],
    left: bool,
    available_width: f32,
) -> Vec<&'a ExtensionPanel> {
    panels
        .iter()
        .filter(|(_, panel)| {
            panel.layout == PanelLayout::Sidebar
                && is_left_anchor(panel.anchor) == left
                && available_width >= panel.min_screen_width as f32 * CHARACTER_WIDTH
        })
        .map(|(_, panel)| panel)
        .collect()
}

fn sidebar_width(panels: &[&ExtensionPanel]) -> f32 {
    panels
        .iter()
        .map(|panel| panel.width as f32 * CHARACTER_WIDTH)
        .fold(0.0, f32::max)
        + 12.0
}

fn render_sidebar_rail(ui: &mut egui::Ui, panels: &[&ExtensionPanel], available_height: f32) {
    let content_height = panels.iter().map(|panel| panel_height(panel)).sum::<f32>()
        + panels.len().saturating_sub(1) as f32 * 8.0;
    if panels.len() == 1 {
        let panel = panels[0];
        let free_height = (available_height - content_height).max(0.0);
        let anchor_offset = match panel.anchor {
            PanelAnchor::BottomLeft | PanelAnchor::BottomCenter | PanelAnchor::BottomRight => {
                free_height
            }
            PanelAnchor::LeftCenter | PanelAnchor::Center | PanelAnchor::RightCenter => {
                free_height / 2.0
            }
            _ => 0.0,
        };
        let start =
            (anchor_offset + panel.offset_y as f32 * CHARACTER_HEIGHT).clamp(0.0, free_height);
        ui.add_space(start);
    }
    for (index, panel) in panels.iter().enumerate() {
        if index > 0 {
            ui.add_space(8.0);
        }
        render_panel_card(ui, panel);
    }
}

fn panel_height(panel: &ExtensionPanel) -> f32 {
    panel.max_height as f32 * CHARACTER_HEIGHT + 12.0
}

fn area_anchor(anchor: PanelAnchor) -> Align2 {
    match anchor {
        PanelAnchor::TopLeft => Align2::LEFT_TOP,
        PanelAnchor::TopCenter => Align2::CENTER_TOP,
        PanelAnchor::TopRight => Align2::RIGHT_TOP,
        PanelAnchor::LeftCenter => Align2::LEFT_CENTER,
        PanelAnchor::Center => Align2::CENTER_CENTER,
        PanelAnchor::RightCenter => Align2::RIGHT_CENTER,
        PanelAnchor::BottomLeft => Align2::LEFT_BOTTOM,
        PanelAnchor::BottomCenter => Align2::CENTER_BOTTOM,
        PanelAnchor::BottomRight => Align2::RIGHT_BOTTOM,
    }
}

fn anchor_position(rect: Rect, anchor: PanelAnchor) -> Pos2 {
    let x = match anchor {
        PanelAnchor::TopLeft | PanelAnchor::LeftCenter | PanelAnchor::BottomLeft => rect.left(),
        PanelAnchor::TopCenter | PanelAnchor::Center | PanelAnchor::BottomCenter => rect.center().x,
        PanelAnchor::TopRight | PanelAnchor::RightCenter | PanelAnchor::BottomRight => rect.right(),
    };
    let y = match anchor {
        PanelAnchor::TopLeft | PanelAnchor::TopCenter | PanelAnchor::TopRight => rect.top(),
        PanelAnchor::LeftCenter | PanelAnchor::Center | PanelAnchor::RightCenter => rect.center().y,
        PanelAnchor::BottomLeft | PanelAnchor::BottomCenter | PanelAnchor::BottomRight => {
            rect.bottom()
        }
    };
    Pos2::new(x, y)
}

fn is_left_anchor(anchor: PanelAnchor) -> bool {
    matches!(
        anchor,
        PanelAnchor::TopLeft | PanelAnchor::LeftCenter | PanelAnchor::BottomLeft
    )
}

fn render_panel_card(ui: &mut egui::Ui, panel: &ExtensionPanel) {
    let available_width = ui.available_width().max(1.0);
    let width = (panel.width as f32 * CHARACTER_WIDTH - 12.0)
        .max(1.0)
        .min(available_width);
    let border = panel.border && panel.max_height >= 2;
    let reserved_height = panel.max_height as f32 * CHARACTER_HEIGHT
        - if border { 12.0 } else { 0.0 }
        - if panel.title.is_empty() {
            0.0
        } else {
            CHARACTER_HEIGHT
        };
    let mut frame = Frame::group(ui.style());
    if !border {
        frame.stroke = Stroke::NONE;
        frame.inner_margin = egui::Margin::ZERO;
    }
    frame.show(ui, |ui| {
        ui.set_min_width(width);
        ui.set_max_width(width);
        if !panel.title.is_empty() {
            ui.strong(&panel.title);
        }
        egui::ScrollArea::vertical()
            .max_height(reserved_height.max(0.0))
            .show(ui, |ui| {
                for line in &panel.lines {
                    let job =
                        highlighted_line(line, &panel.highlights, ui.visuals().weak_text_color());
                    ui.add(egui::Label::new(job).wrap());
                }
            });
    });
}

fn highlighted_line(line: &str, highlights: &[PanelHighlight], normal_color: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut rest = line;
    while !rest.is_empty() {
        let next = highlights
            .iter()
            .filter(|highlight| !highlight.text.is_empty())
            .filter_map(|highlight| rest.find(&highlight.text).map(|offset| (offset, highlight)))
            .min_by_key(|(offset, _)| *offset);
        let Some((offset, highlight)) = next else {
            job.append(rest, 0.0, text_format(normal_color));
            break;
        };
        if offset > 0 {
            job.append(&rest[..offset], 0.0, text_format(normal_color));
        }
        let color = match highlight.color {
            PanelHighlightColor::Warning => app_material::warning(),
            PanelHighlightColor::Error => app_material::error(),
        };
        job.append(&highlight.text, 0.0, text_format(color));
        rest = &rest[offset + highlight.text.len()..];
    }
    job
}

fn text_format(color: Color32) -> TextFormat {
    TextFormat {
        color,
        ..TextFormat::default()
    }
}
