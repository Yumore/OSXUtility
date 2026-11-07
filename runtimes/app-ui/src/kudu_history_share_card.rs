use ab_glyph::{point, Font, FontArc, PxScale, ScaleFont};
use app_core::kudu_history_share::CleanupShareData;
use eframe::egui;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use std::io::Cursor;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ShareCardFormat {
    #[default]
    Landscape,
    Square,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ShareCardTheme {
    #[default]
    Dark,
    Light,
}

#[derive(Clone, Debug)]
pub struct RenderedShareCard {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub png: Vec<u8>,
}

pub fn render_cleanup_share_card(
    data: &CleanupShareData,
    theme: ShareCardTheme,
    format: ShareCardFormat,
    breakdown: bool,
) -> Result<RenderedShareCard, String> {
    let height = match format {
        ShareCardFormat::Landscape => 675,
        ShareCardFormat::Square => 1080,
    };
    let mut canvas = RgbaImage::from_pixel(1080, height, background(theme));
    draw_glow(&mut canvas, theme);
    let font = load_share_font()?;
    let ink = match theme {
        ShareCardTheme::Dark => [244, 244, 245, 255],
        ShareCardTheme::Light => [24, 24, 27, 255],
    };
    let muted = match theme {
        ShareCardTheme::Dark => [161, 161, 170, 255],
        ShareCardTheme::Light => [98, 98, 108, 255],
    };
    let panel = match theme {
        ShareCardTheme::Dark => [32, 33, 37, 255],
        ShareCardTheme::Light => [242, 242, 238, 255],
    };
    let accent = match theme {
        ShareCardTheme::Dark => [251, 191, 36, 255],
        ShareCardTheme::Light => [166, 93, 0, 255],
    };
    let hero_y = if format == ShareCardFormat::Square {
        300
    } else {
        240
    };
    let bars_y = if format == ShareCardFormat::Square {
        580
    } else {
        410
    };

    fill_rounded_rect(&mut canvas, 56, 52, 48, 48, 14, Rgba([245, 158, 11, 255]));
    draw_text(&mut canvas, &font, "k", 67.0, 88.0, 32.0, [24, 24, 27, 255]);
    draw_text(&mut canvas, &font, "kudu", 119.0, 88.0, 32.0, ink);
    draw_text(
        &mut canvas,
        &font,
        if data.cleanups > 1 {
            "CLEANUP HISTORY"
        } else {
            "CLEANUP COMPLETE"
        },
        56.0,
        150.0,
        18.0,
        muted,
    );
    draw_text(
        &mut canvas,
        &font,
        &format_bytes(data.bytes),
        56.0,
        hero_y as f32,
        76.0,
        accent,
    );
    draw_text(
        &mut canvas,
        &font,
        "recovered",
        59.0,
        hero_y as f32 + 43.0,
        22.0,
        muted,
    );

    fill_rounded_rect(&mut canvas, 56, hero_y + 80, 968, 90, 20, Rgba(panel));
    draw_text(
        &mut canvas,
        &font,
        &format_number(data.items),
        82.0,
        hero_y as f32 + 118.0,
        28.0,
        ink,
    );
    draw_text(
        &mut canvas,
        &font,
        "items cleaned",
        82.0,
        hero_y as f32 + 147.0,
        17.0,
        muted,
    );
    draw_text(
        &mut canvas,
        &font,
        &format_number(data.cleanups),
        574.0,
        hero_y as f32 + 118.0,
        28.0,
        ink,
    );
    draw_text(
        &mut canvas,
        &font,
        "cleanups",
        574.0,
        hero_y as f32 + 147.0,
        17.0,
        muted,
    );

    let rows = share_category_rows(data, breakdown);
    if rows.is_empty() {
        draw_text(
            &mut canvas,
            &font,
            "Less clutter. More room to work.",
            56.0,
            bars_y as f32 + 38.0,
            26.0,
            ink,
        );
    } else {
        let max_bytes = rows.iter().map(|row| row.bytes).max().unwrap_or(1).max(1);
        for (index, row) in rows.iter().enumerate() {
            let y = bars_y + index as u32 * 35;
            draw_text(
                &mut canvas,
                &font,
                share_category_label(&row.category_type),
                56.0,
                y as f32 + 18.0,
                16.0,
                muted,
            );
            fill_rounded_rect(&mut canvas, 300, y + 6, 530, 10, 5, Rgba(panel));
            let bar_width = ((row.bytes as f64 / max_bytes as f64) * 530.0)
                .round()
                .clamp(3.0, 530.0) as u32;
            fill_rounded_rect(
                &mut canvas,
                300,
                y + 6,
                bar_width,
                10,
                5,
                Rgba([245, 158, 11, 255]),
            );
            draw_text(
                &mut canvas,
                &font,
                &format_bytes(row.bytes),
                858.0,
                y as f32 + 18.0,
                16.0,
                muted,
            );
        }
    }

    let footer_y = height - 100;
    fill_rect(&mut canvas, 56, footer_y, 968, 1, Rgba([128, 128, 128, 96]));
    draw_text(
        &mut canvas,
        &font,
        "A cleaner PC, one cleanup at a time.",
        56.0,
        height as f32 - 52.0,
        17.0,
        muted,
    );
    draw_text(
        &mut canvas,
        &font,
        "usekudu.com",
        850.0,
        height as f32 - 52.0,
        22.0,
        accent,
    );

    let mut png = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(canvas.clone())
        .write_to(&mut png, ImageFormat::Png)
        .map_err(|error| format!("PNG 编码失败：{error}"))?;
    Ok(RenderedShareCard {
        width: canvas.width(),
        height: canvas.height(),
        rgba: canvas.into_raw(),
        png: png.into_inner(),
    })
}

fn load_share_font() -> Result<FontArc, String> {
    let definitions = egui::FontDefinitions::default();
    let data = definitions
        .font_data
        .get("Ubuntu-Light")
        .ok_or_else(|| "内置分享卡字体不可用。".to_owned())?;
    FontArc::try_from_vec(data.font.to_vec()).map_err(|_| "内置分享卡字体无法读取。".to_owned())
}

fn background(theme: ShareCardTheme) -> Rgba<u8> {
    match theme {
        ShareCardTheme::Dark => Rgba([20, 21, 24, 255]),
        ShareCardTheme::Light => Rgba([250, 250, 247, 255]),
    }
}

fn draw_glow(canvas: &mut RgbaImage, theme: ShareCardTheme) {
    let center_x = 970.0_f32;
    let center_y = 100.0_f32;
    let radius = 390.0_f32;
    let color = match theme {
        ShareCardTheme::Dark => [245, 158, 11, 45],
        ShareCardTheme::Light => [245, 158, 11, 24],
    };
    let left = (center_x - radius).max(0.0) as u32;
    let top = (center_y - radius).max(0.0) as u32;
    let right = (center_x + radius).min(canvas.width() as f32) as u32;
    let bottom = (center_y + radius).min(canvas.height() as f32) as u32;
    for y in top..bottom {
        for x in left..right {
            let dx = x as f32 - center_x;
            let dy = y as f32 - center_y;
            let distance = (dx * dx + dy * dy).sqrt();
            if distance < radius {
                let coverage = 1.0 - distance / radius;
                blend_pixel(canvas, x as i32, y as i32, color, coverage);
            }
        }
    }
}

fn fill_rect(canvas: &mut RgbaImage, x: u32, y: u32, width: u32, height: u32, color: Rgba<u8>) {
    for py in y..y.saturating_add(height).min(canvas.height()) {
        for px in x..x.saturating_add(width).min(canvas.width()) {
            canvas.put_pixel(px, py, color);
        }
    }
}

fn fill_rounded_rect(
    canvas: &mut RgbaImage,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    radius: u32,
    color: Rgba<u8>,
) {
    let right = x.saturating_add(width).min(canvas.width());
    let bottom = y.saturating_add(height).min(canvas.height());
    let radius = radius.min(width / 2).min(height / 2) as i64;
    for py in y..bottom {
        for px in x..right {
            let px = px as i64;
            let py = py as i64;
            let left_center = x as i64 + radius;
            let right_center = right as i64 - radius - 1;
            let top_center = y as i64 + radius;
            let bottom_center = bottom as i64 - radius - 1;
            let nearest_x = px.clamp(left_center, right_center);
            let nearest_y = py.clamp(top_center, bottom_center);
            let dx = px - nearest_x;
            let dy = py - nearest_y;
            if dx * dx + dy * dy <= radius * radius {
                canvas.put_pixel(px as u32, py as u32, color);
            }
        }
    }
}

fn draw_text(
    canvas: &mut RgbaImage,
    font: &FontArc,
    value: &str,
    x: f32,
    baseline: f32,
    size: f32,
    color: [u8; 4],
) {
    let scaled = font.as_scaled(PxScale::from(size));
    let mut cursor_x = x;
    for character in value.chars() {
        let glyph_id = font.glyph_id(character);
        let glyph = glyph_id.with_scale_and_position(size, point(cursor_x, baseline));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            let left = bounds.min.x.floor() as i32;
            let top = bounds.min.y.floor() as i32;
            outlined.draw(|glyph_x, glyph_y, coverage| {
                blend_pixel(
                    canvas,
                    left + glyph_x as i32,
                    top + glyph_y as i32,
                    color,
                    coverage,
                );
            });
        }
        cursor_x += scaled.h_advance(glyph_id);
    }
}

fn blend_pixel(canvas: &mut RgbaImage, x: i32, y: i32, source: [u8; 4], coverage: f32) {
    if x < 0 || y < 0 || x >= canvas.width() as i32 || y >= canvas.height() as i32 {
        return;
    }
    let destination = canvas.get_pixel_mut(x as u32, y as u32);
    let alpha = (source[3] as f32 / 255.0 * coverage.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    for (channel, source_value) in source[..3].iter().enumerate() {
        destination[channel] = (destination[channel] as f32 * (1.0 - alpha)
            + *source_value as f32 * alpha)
            .round() as u8;
    }
    destination[3] = 255;
}

struct ShareCategoryRow {
    category_type: String,
    bytes: u64,
}

fn share_category_rows(data: &CleanupShareData, breakdown: bool) -> Vec<ShareCategoryRow> {
    if !breakdown {
        return Vec::new();
    }
    let mut categories = data.categories.clone();
    categories.sort_by(|left, right| {
        right
            .bytes
            .cmp(&left.bytes)
            .then_with(|| left.category_type.cmp(&right.category_type))
    });
    let mut remaining = categories
        .iter()
        .skip(4)
        .fold(0_u64, |total, item| total.saturating_add(item.bytes));
    categories.truncate(4);
    categories
        .into_iter()
        .map(|category| ShareCategoryRow {
            category_type: category.category_type,
            bytes: category.bytes,
        })
        .chain((remaining > 0).then(|| ShareCategoryRow {
            category_type: "other".to_owned(),
            bytes: std::mem::take(&mut remaining),
        }))
        .collect()
}

fn share_category_label(category_type: &str) -> &'static str {
    match category_type {
        "system" => "System",
        "browser" => "Browser",
        "app" => "Apps",
        "gaming" => "Gaming",
        "recycleBin" => "Recycle bin",
        "uninstallLeftovers" => "Uninstall leftovers",
        "shortcut" => "Shortcuts",
        "database" => "Databases",
        "environment" => "Environment",
        "privacyTraces" => "Privacy traces",
        "other" => "Other",
        _ => "Other",
    }
}

fn format_number(value: u64) -> String {
    let digits = value.to_string();
    let mut formatted = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            formatted.push(',');
        }
        formatted.push(digit);
    }
    formatted
}

fn format_bytes(bytes: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < units.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", bytes, units[unit])
    } else {
        format!("{size:.1} {}", units[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::{render_cleanup_share_card, ShareCardFormat, ShareCardTheme};
    use app_core::kudu_history_share::CleanupShareData;
    use image::GenericImageView;

    #[test]
    fn share_cards_export_both_png_dimensions_without_private_entry_fields() {
        let data = CleanupShareData {
            bytes: 2_097_152,
            items: 42,
            cleanups: 3,
            categories: Vec::new(),
        };
        for (format, expected_height) in [
            (ShareCardFormat::Landscape, 675),
            (ShareCardFormat::Square, 1080),
        ] {
            let card =
                render_cleanup_share_card(&data, ShareCardTheme::Dark, format, true).unwrap();
            let decoded = image::load_from_memory(&card.png).unwrap();
            assert_eq!(card.width, 1080);
            assert_eq!(card.height, expected_height);
            assert_eq!(decoded.dimensions(), (1080, expected_height));
            assert_eq!(card.rgba.len(), 1080 * expected_height as usize * 4);
        }
    }

    #[test]
    fn share_card_category_breakdown_can_be_omitted() {
        let data = CleanupShareData {
            bytes: 512,
            items: 1,
            cleanups: 1,
            categories: vec![app_core::kudu_history_share::CleanupShareCategory {
                category_type: "app".to_owned(),
                bytes: 512,
            }],
        };
        let card = render_cleanup_share_card(
            &data,
            ShareCardTheme::Light,
            ShareCardFormat::Landscape,
            false,
        )
        .unwrap();
        assert!(!card.png.is_empty());
    }
}
