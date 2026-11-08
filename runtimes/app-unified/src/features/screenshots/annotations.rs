#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Select,
    Pen,
    Rectangle,
    Ellipse,
    Line,
    Arrow,
}

impl Tool {
    pub const ALL: [Self; 6] = [
        Self::Select,
        Self::Pen,
        Self::Rectangle,
        Self::Ellipse,
        Self::Line,
        Self::Arrow,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Pen => "Pen",
            Self::Rectangle => "Rectangle",
            Self::Ellipse => "Ellipse",
            Self::Line => "Line",
            Self::Arrow => "Arrow",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Annotation {
    pub tool: Tool,
    pub points: Vec<[f32; 2]>,
    pub color: [u8; 4],
    pub width: f32,
}

pub fn paint_annotations(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    image_width: u32,
    image_height: u32,
    offset: [u32; 2],
    annotations: &[Annotation],
) {
    for annotation in annotations {
        if annotation.points.len() < 2 || annotation.tool == Tool::Select {
            continue;
        }
        let points: Vec<[f32; 2]> = annotation
            .points
            .iter()
            .filter(|point| point.iter().all(|value| value.is_finite()))
            .map(|point| {
                [
                    point[0] * image_width as f32 - offset[0] as f32,
                    point[1] * image_height as f32 - offset[1] as f32,
                ]
            })
            .collect();
        if points.len() < 2 {
            continue;
        }
        let start = points[0];
        let end = *points.last().unwrap();
        let stroke = annotation.width.clamp(1.0, 100.0);
        let mut segment =
            |from, to| draw_segment(pixels, width, height, from, to, stroke, annotation.color);
        match annotation.tool {
            Tool::Select => {}
            Tool::Pen => {
                for pair in points.windows(2) {
                    segment(pair[0], pair[1]);
                }
            }
            Tool::Line => segment(start, end),
            Tool::Arrow => {
                segment(start, end);
                let angle = (end[1] - start[1]).atan2(end[0] - start[0]);
                let length = 14.0_f32.max(stroke * 4.0);
                for direction in [-1.0_f32, 1.0] {
                    let branch = angle + direction * std::f32::consts::PI / 6.0;
                    segment(
                        [
                            end[0] - length * branch.cos(),
                            end[1] - length * branch.sin(),
                        ],
                        end,
                    );
                }
            }
            Tool::Rectangle => {
                let [x0, y0] = start;
                let [x1, y1] = end;
                for (from, to) in [
                    ([x0, y0], [x1, y0]),
                    ([x1, y0], [x1, y1]),
                    ([x1, y1], [x0, y1]),
                    ([x0, y1], [x0, y0]),
                ] {
                    segment(from, to);
                }
            }
            Tool::Ellipse => {
                let center = [(start[0] + end[0]) / 2.0, (start[1] + end[1]) / 2.0];
                let radii = [
                    (end[0] - start[0]).abs() / 2.0,
                    (end[1] - start[1]).abs() / 2.0,
                ];
                let steps = (std::f32::consts::TAU * radii[0].max(radii[1]))
                    .ceil()
                    .clamp(24.0, 4096.0) as usize;
                let mut previous = [center[0] + radii[0], center[1]];
                for step in 1..=steps {
                    let angle = std::f32::consts::TAU * step as f32 / steps as f32;
                    let next = [
                        center[0] + radii[0] * angle.cos(),
                        center[1] + radii[1] * angle.sin(),
                    ];
                    segment(previous, next);
                    previous = next;
                }
            }
        }
    }
}

fn draw_segment(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    from: [f32; 2],
    to: [f32; 2],
    stroke: f32,
    color: [u8; 4],
) {
    let steps = (to[0] - from[0])
        .abs()
        .max((to[1] - from[1]).abs())
        .ceil()
        .clamp(1.0, 100_000.0) as usize;
    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        let x = from[0] + (to[0] - from[0]) * t;
        let y = from[1] + (to[1] - from[1]) * t;
        stamp(pixels, width, height, x, y, stroke / 2.0, color);
    }
}

fn stamp(pixels: &mut [u8], width: u32, height: u32, x: f32, y: f32, radius: f32, color: [u8; 4]) {
    if !x.is_finite() || !y.is_finite() {
        return;
    }
    let left = ((x - radius).floor() as i64).max(0);
    let top = ((y - radius).floor() as i64).max(0);
    let right = ((x + radius).ceil() as i64).min(i64::from(width) - 1);
    let bottom = ((y + radius).ceil() as i64).min(i64::from(height) - 1);
    for py in top..=bottom {
        for px in left..=right {
            let dx = px as f32 - x;
            let dy = py as f32 - y;
            if dx * dx + dy * dy <= radius.max(0.75).powi(2) {
                let index = (py as usize * width as usize + px as usize) * 4;
                pixels[index..index + 4].copy_from_slice(&color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{paint_annotations, Annotation, Tool};

    #[test]
    fn annotation_offsets_with_crop_and_keeps_outside_pixels_untouched() {
        let mut pixels = vec![0_u8; 4 * 4 * 4];
        let annotation = Annotation {
            tool: Tool::Line,
            points: vec![[0.25, 0.25], [0.75, 0.25]],
            color: [255, 10, 20, 255],
            width: 1.0,
        };
        paint_annotations(&mut pixels, 4, 4, 8, 8, [2, 2], &[annotation]);
        assert_eq!(&pixels[0..4], &[255, 10, 20, 255]);
        assert_eq!(&pixels[4 * 4 * 3..4 * 4 * 3 + 4], &[0, 0, 0, 0]);
    }
}
