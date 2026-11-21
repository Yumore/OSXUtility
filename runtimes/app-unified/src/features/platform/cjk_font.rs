//! Installs a CJK-capable fallback font for egui's default font families.
//!
//! egui's bundled default fonts cover Latin, emoji and icons but contain no
//! CJK glyphs, so every Chinese label renders as tofu without a fallback.
//! System fonts are discovered at runtime (never bundled), validated with the
//! same parser egui uses, and appended *after* the defaults so Latin text and
//! emoji keep their original faces. If none is usable, egui defaults remain.

use ab_glyph::Font;
use eframe::egui::{Context, FontData, FontDefinitions};
use std::path::{Path, PathBuf};

const CJK_FONT_ID: &str = "osxutility_system_cjk_fallback";
const MAX_FONT_BYTES: u64 = 128 * 1024 * 1024;

/// Appends a validated system CJK font as the last fallback of every family.
pub(crate) fn install_cjk_fallback(context: &Context) {
    let Some(bytes) = candidate_paths()
        .iter()
        .find_map(|path| load_verified_font(path))
    else {
        // Keep egui's defaults rather than failing startup on a font-less host.
        return;
    };
    context.set_fonts(definitions_with_fallback(bytes));
}

fn definitions_with_fallback(bytes: Vec<u8>) -> FontDefinitions {
    let mut definitions = FontDefinitions::default();
    definitions
        .font_data
        .insert(CJK_FONT_ID.to_owned(), FontData::from_owned(bytes).into());
    // The bundled faces stay first: they render Latin text and take precedence
    // for every glyph they contain. The CJK face only fills in missing ones.
    for family in definitions.families.values_mut() {
        family.push(CJK_FONT_ID.to_owned());
    }
    definitions
}

fn load_verified_font(path: &Path) -> Option<Vec<u8>> {
    let metadata = std::fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_FONT_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if !supports_cjk(&bytes) {
        return None;
    }
    Some(bytes)
}

/// egui parses font data through `ab_glyph::FontArc`; validate with the same
/// parser first so an unusable file cannot panic inside `set_fonts()`.
fn supports_cjk(bytes: &[u8]) -> bool {
    let Ok(font) = ab_glyph::FontArc::try_from_vec(bytes.to_vec()) else {
        return false;
    };
    font.glyph_id('中').0 != 0 && font.glyph_id('文').0 != 0
}

fn candidate_paths() -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        [
            "/System/Library/Fonts/PingFang.ttc",
            "/Library/Fonts/PingFang Regular.ttf",
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
            "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
            "/System/Library/Fonts/STHeiti Light.ttc",
            "/System/Library/Fonts/Supplemental/Songti.ttc",
            "/System/Library/Fonts/AppleSDGothicNeo.ttc",
        ]
        .iter()
        .map(PathBuf::from)
        .collect()
    }
    #[cfg(target_os = "windows")]
    {
        let root = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let fonts = root.join("Fonts");
        [
            "msyh.ttc",
            "msyhl.ttc",
            "simhei.ttf",
            "Deng.ttf",
            "simsun.ttc",
            "msyhbd.ttc",
        ]
        .iter()
        .map(|name| fonts.join(name))
        .collect()
    }
    #[cfg(target_os = "linux")]
    {
        [
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJKsc-Regular.otf",
            "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
            "/usr/share/fonts/truetype/arphic/uming.ttc",
        ]
        .iter()
        .map(PathBuf::from)
        .collect()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_font_data() {
        assert!(!supports_cjk(&[]));
        assert!(!supports_cjk(
            b"version https://git-lfs.github.com/spec/v1\noid sha256:deadbeef\nsize 20649812\n"
        ));
    }

    #[test]
    fn fallback_is_last_in_every_family() {
        let definitions = definitions_with_fallback(Vec::new());
        assert!(definitions.font_data.contains_key(CJK_FONT_ID));
        assert!(!definitions.families.is_empty());
        for family in definitions.families.values() {
            assert_eq!(family.last().map(String::as_str), Some(CJK_FONT_ID));
            assert!(family.len() > 1, "bundled default faces must be kept first");
        }
    }

    #[test]
    fn install_survives_a_real_frame() {
        let context = Context::default();
        install_cjk_fallback(&context);
        // epaint parses font data only when the first frame starts; a bad font
        // would panic here, not in set_fonts().
        let _ = context.run(eframe::egui::RawInput::default(), |_| {});
    }

    #[test]
    fn fallback_renders_distinct_cjk_glyphs_when_a_system_font_exists() {
        if candidate_paths()
            .iter()
            .all(|path| load_verified_font(path).is_none())
        {
            return;
        }
        let context = Context::default();
        install_cjk_fallback(&context);
        let text = "中文";
        let mut galley = None;
        let _ = context.run(eframe::egui::RawInput::default(), |ctx| {
            galley = Some(ctx.fonts_mut(|fonts| {
                fonts.layout_no_wrap(
                    text.to_owned(),
                    eframe::egui::FontId::proportional(14.0),
                    eframe::egui::Color32::WHITE,
                )
            }));
        });
        let galley = galley.expect("a frame must produce a galley");
        let glyphs: Vec<_> = galley
            .rows
            .iter()
            .flat_map(|row| row.row.glyphs.iter())
            .collect();
        assert_eq!(glyphs.len(), text.chars().count());
        let distinct: std::collections::BTreeSet<String> = glyphs
            .iter()
            .map(|glyph| format!("{:?}", glyph.uv_rect))
            .collect();
        assert_eq!(
            distinct.len(),
            text.chars().count(),
            "without a CJK fallback every Chinese character shares one tofu glyph"
        );
    }

    #[test]
    fn system_cjk_font_is_supported_when_present() {
        let Some(path) = candidate_paths().into_iter().find(|path| path.exists()) else {
            return;
        };
        let Ok(bytes) = std::fs::read(&path) else {
            return;
        };
        assert!(supports_cjk(&bytes), "{}", path.display());
    }
}
