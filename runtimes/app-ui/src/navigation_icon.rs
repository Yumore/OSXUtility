use eframe::egui::{self, Color32, Painter, Rect, Rounding, Stroke};

#[derive(Clone, Copy)]
pub(crate) enum NavigationIcon {
    Overview,
    Security,
    Cleanup,
    Storage,
    Software,
    System,
    Migration,
    Engine,
}

pub(crate) fn paint_navigation_icon(
    painter: &Painter,
    rect: Rect,
    icon: NavigationIcon,
    color: Color32,
) {
    let unit = rect.width().min(rect.height());
    let stroke = Stroke::new((unit * 0.075).max(1.2), color);
    let center = rect.center();
    let left = rect.left() + rect.width() * 0.16;
    let right = rect.right() - rect.width() * 0.16;
    let top = rect.top() + rect.height() * 0.12;
    let bottom = rect.bottom() - rect.height() * 0.12;
    let point = |x, y| egui::pos2(x, y);

    match icon {
        NavigationIcon::Overview => {
            let gap = unit * 0.08;
            let cell = (unit - gap) * 0.36;
            for (x, y) in [
                (center.x - gap * 0.5 - cell, center.y - gap * 0.5 - cell),
                (center.x + gap * 0.5, center.y - gap * 0.5 - cell),
                (center.x - gap * 0.5 - cell, center.y + gap * 0.5),
                (center.x + gap * 0.5, center.y + gap * 0.5),
            ] {
                painter.rect_stroke(
                    Rect::from_min_size(point(x, y), egui::vec2(cell, cell)),
                    Rounding::same(2.0),
                    stroke,
                );
            }
        }
        NavigationIcon::Security => {
            let crown = point(center.x, top);
            let upper_left = point(left, top + rect.height() * 0.14);
            let upper_right = point(right, top + rect.height() * 0.14);
            let tip = point(center.x, bottom);
            painter.line_segment([crown, upper_right], stroke);
            painter.line_segment([upper_right, tip], stroke);
            painter.line_segment([tip, upper_left], stroke);
            painter.line_segment([upper_left, crown], stroke);
            painter.line_segment(
                [
                    point(center.x - unit * 0.14, center.y),
                    point(center.x - unit * 0.02, center.y + unit * 0.12),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    point(center.x - unit * 0.02, center.y + unit * 0.12),
                    point(center.x + unit * 0.18, center.y - unit * 0.12),
                ],
                stroke,
            );
        }
        NavigationIcon::Cleanup => {
            painter.line_segment(
                [point(right, top), point(center.x - unit * 0.02, center.y + unit * 0.08)],
                stroke,
            );
            painter.line_segment(
                [
                    point(left + unit * 0.10, center.y - unit * 0.05),
                    point(center.x + unit * 0.12, bottom),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    point(left + unit * 0.02, center.y + unit * 0.02),
                    point(center.x + unit * 0.12, bottom),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    point(left + unit * 0.18, center.y + unit * 0.08),
                    point(center.x + unit * 0.12, bottom),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    point(left, center.y + unit * 0.06),
                    point(left + unit * 0.20, center.y - unit * 0.12),
                ],
                stroke,
            );
        }
        NavigationIcon::Storage => {
            let drive = Rect::from_min_max(point(left, top + unit * 0.12), point(right, bottom));
            painter.rect_stroke(drive, Rounding::same(3.0), stroke);
            painter.line_segment(
                [
                    point(left, center.y + unit * 0.10),
                    point(right, center.y + unit * 0.10),
                ],
                stroke,
            );
            painter.circle_filled(
                point(right - unit * 0.16, bottom - unit * 0.12),
                stroke.width * 1.5,
                color,
            );
        }
        NavigationIcon::Software => {
            let window = Rect::from_min_max(point(left, top), point(right, bottom));
            painter.rect_stroke(window, Rounding::same(3.0), stroke);
            painter.line_segment(
                [point(left, top + unit * 0.18), point(right, top + unit * 0.18)],
                stroke,
            );
            painter.circle_filled(
                point(left + unit * 0.12, top + unit * 0.09),
                stroke.width * 0.75,
                color,
            );
            painter.circle_filled(
                point(left + unit * 0.23, top + unit * 0.09),
                stroke.width * 0.75,
                color,
            );
        }
        NavigationIcon::System => {
            for (index, y) in [top + unit * 0.18, center.y, bottom - unit * 0.18]
                .into_iter()
                .enumerate()
            {
                painter.line_segment([point(left, y), point(right, y)], stroke);
                let offset = [0.18, -0.13, 0.10][index] * unit;
                painter.circle_filled(point(center.x + offset, y), stroke.width * 1.8, color);
            }
        }
        NavigationIcon::Migration => {
            let upper = center.y - unit * 0.14;
            let lower = center.y + unit * 0.14;
            painter.line_segment([point(left, upper), point(right, upper)], stroke);
            painter.line_segment(
                [point(right - unit * 0.16, upper - unit * 0.16), point(right, upper)],
                stroke,
            );
            painter.line_segment(
                [point(right - unit * 0.16, upper + unit * 0.16), point(right, upper)],
                stroke,
            );
            painter.line_segment([point(right, lower), point(left, lower)], stroke);
            painter.line_segment(
                [point(left + unit * 0.16, lower - unit * 0.16), point(left, lower)],
                stroke,
            );
            painter.line_segment(
                [point(left + unit * 0.16, lower + unit * 0.16), point(left, lower)],
                stroke,
            );
        }
        NavigationIcon::Engine => {
            let radius = unit * 0.30;
            painter.circle_stroke(center, radius, stroke);
            painter.circle_stroke(center, radius * 0.34, stroke);
            for angle in [0.0_f32, 45.0, 90.0, 135.0, 180.0, 225.0, 270.0, 315.0] {
                let radians = angle.to_radians();
                let inner = radius * 1.12;
                let outer = radius * 1.52;
                painter.line_segment(
                    [
                        point(center.x + radians.cos() * inner, center.y + radians.sin() * inner),
                        point(center.x + radians.cos() * outer, center.y + radians.sin() * outer),
                    ],
                    stroke,
                );
            }
        }
    }
}
