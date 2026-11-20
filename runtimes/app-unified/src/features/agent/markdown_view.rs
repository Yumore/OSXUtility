use crate::language::{self, Language};
use app_agent::tui::{Component, Markdown, Theme, ThemeColors};
use app_material::{palette, ThemeMode};
use eframe::egui::{self, text::LayoutJob, Color32, FontId, Stroke, TextFormat, TextStyle};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::collections::HashSet;

const MAX_LINK_SCAN_BYTES: usize = 2 * 1024 * 1024;
const MAX_LINKS_PER_MESSAGE: usize = 32;
const MAX_LINK_URL_CHARS: usize = 2_048;
const MAX_LINK_LABEL_CHARS: usize = 120;

pub(crate) struct MarkdownMessage {
    source: String,
    renderer: Markdown,
    links: Vec<MarkdownLink>,
    links_scanned: bool,
}

struct MarkdownLink {
    label: String,
    url: String,
}

impl MarkdownMessage {
    pub(crate) fn new() -> Self {
        Self {
            source: String::new(),
            renderer: Markdown::new(String::new(), 0, 0),
            links: Vec::new(),
            links_scanned: false,
        }
    }

    pub(crate) fn set_content(&mut self, content: &str) {
        self.set_content_with_link_scan(content, true);
    }

    pub(crate) fn set_content_with_link_scan(&mut self, content: &str, scan_links: bool) {
        if self.source != content {
            self.source.clear();
            self.source.push_str(content);
            self.renderer.set_content(content.to_owned());
            self.links.clear();
            self.links_scanned = false;
        }
        if scan_links && !self.links_scanned {
            self.links = extract_links(content);
            self.links_scanned = true;
        }
    }

    pub(crate) fn scan_links_if_needed(&mut self) {
        if !self.links_scanned {
            self.links = extract_links(&self.source);
            self.links_scanned = true;
        }
    }

    pub(crate) fn show(&self, ui: &mut egui::Ui, language: Language) {
        self.show_with_selection(ui, language, None);
    }

    pub(crate) fn show_selectable(&self, ui: &mut egui::Ui, language: Language) {
        self.show_with_selection(ui, language, Some(true));
    }

    fn show_with_selection(&self, ui: &mut egui::Ui, language: Language, selectable: Option<bool>) {
        let width_columns = (ui.available_width() / 8.0).floor().max(1.0) as usize;
        let document = self.renderer.render_document(width_columns);
        for index in 0..document.len() {
            let Some(line) = document.line(index) else {
                continue;
            };
            if line.is_empty() {
                ui.add_space(6.0);
                continue;
            }
            let job = ansi_layout_job(ui, &line);
            if !job.text.is_empty() {
                let label = egui::Label::new(job);
                if let Some(selectable) = selectable {
                    ui.add(label.selectable(selectable));
                } else {
                    ui.add(label);
                }
            }
        }
        if !self.links.is_empty() {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.weak(language::text(language, "agent_chat_markdown_links"));
                for link in &self.links {
                    ui.hyperlink_to(format!("↗ {}", link.label), &link.url)
                        .on_hover_text(&link.url);
                }
            });
        }
    }
}

fn extract_links(source: &str) -> Vec<MarkdownLink> {
    if source.len() > MAX_LINK_SCAN_BYTES {
        return Vec::new();
    }

    let mut links = Vec::new();
    let mut seen_urls = HashSet::new();
    let mut stack: Vec<(String, String)> = Vec::new();
    let mut options = Options::empty();
    options.insert(Options::ENABLE_STRIKETHROUGH);
    for event in Parser::new_ext(source, options) {
        match event {
            Event::Start(Tag::Link { dest_url, .. }) => {
                stack.push((dest_url.to_string(), String::new()));
            }
            Event::Text(text) | Event::Code(text) => {
                if let Some((_, label)) = stack.last_mut() {
                    append_link_label(label, &text);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some((_, label)) = stack.last_mut() {
                    append_link_label(label, " ");
                }
            }
            Event::End(TagEnd::Link) => {
                let Some((raw_url, label)) = stack.pop() else {
                    continue;
                };
                if links.len() >= MAX_LINKS_PER_MESSAGE {
                    continue;
                }
                let Some(url) = safe_web_url(&raw_url) else {
                    continue;
                };
                if !seen_urls.insert(url.clone()) {
                    continue;
                }
                let label = label.trim();
                let label = if label.is_empty() {
                    truncate_chars(&url, MAX_LINK_LABEL_CHARS)
                } else {
                    label.to_owned()
                };
                links.push(MarkdownLink { label, url });
            }
            _ => {}
        }
    }
    links
}

fn append_link_label(label: &mut String, text: &str) {
    let remaining = MAX_LINK_LABEL_CHARS.saturating_sub(label.chars().count());
    let mut filtered = text.chars().filter(|character| !character.is_control());
    for _ in 0..remaining {
        let Some(character) = filtered.next() else {
            return;
        };
        label.push(character);
    }
    if filtered.next().is_some() {
        label.pop();
        label.push('…');
    }
}

fn truncate_chars(value: &str, limit: usize) -> String {
    let mut characters = value.chars();
    let mut truncated = characters.by_ref().take(limit).collect::<String>();
    if characters.next().is_some() {
        truncated.pop();
        truncated.push('…');
    }
    truncated
}

fn safe_web_url(raw_url: &str) -> Option<String> {
    if raw_url.chars().count() > MAX_LINK_URL_CHARS || raw_url.chars().any(char::is_control) {
        return None;
    }
    let parsed = url::Url::parse(raw_url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https")
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed
            .as_str()
            .split_once("://")
            .and_then(|(_, rest)| rest.split(['/', '?', '#']).next())
            .is_some_and(|authority| authority.contains('@'))
    {
        return None;
    }
    Some(parsed.to_string())
}

pub(crate) fn apply_material_theme(mode: ThemeMode) {
    let material = palette(mode);
    let mut colors = ThemeColors::default();
    colors.text = to_tui_color(material.text);
    colors.muted = to_tui_color(material.text_secondary);
    colors.dim = to_tui_color(material.text_secondary);
    colors.accent = to_tui_color(material.primary);
    colors.info = to_tui_color(material.primary);
    colors.background = to_tui_color(material.surface);
    colors.surface = to_tui_color(material.surface_container);
    colors.border = to_tui_color(material.outline_variant);
    colors.border_accent = to_tui_color(material.primary);
    colors.border_muted = to_tui_color(material.outline_variant);
    colors.selection = to_tui_color(material.primary_container);
    colors.cursor = to_tui_color(material.primary);
    colors.thinking_text = to_tui_color(material.text_secondary);
    colors.md_heading = to_tui_color(material.primary);
    colors.md_link = to_tui_color(material.primary);
    colors.md_link_url = to_tui_color(material.text_secondary);
    colors.md_code = to_tui_color(material.primary);
    colors.md_code_bg = to_tui_color(material.surface);
    colors.md_code_block = to_tui_color(material.text);
    colors.md_code_block_bg = to_tui_color(material.surface);
    colors.md_code_block_border = to_tui_color(material.outline_variant);
    colors.md_quote = to_tui_color(material.text_secondary);
    colors.md_quote_border = to_tui_color(material.outline_variant);
    colors.md_hr = to_tui_color(material.outline_variant);
    colors.md_list_bullet = to_tui_color(material.primary);

    app_agent::tui::global_theme_manager().set(Theme {
        colors,
        ..Theme::default()
    });
}

pub(crate) fn apply_pi_theme_json(json: &str) -> Result<(), String> {
    let theme_json = app_agent::tui::theme_json::ThemeJson::parse(json)
        .map_err(|error| bounded_theme_error(error.to_string()))?;
    let theme = theme_json
        .to_theme()
        .map_err(|error| bounded_theme_error(error.to_string()))?;
    app_agent::tui::global_theme_manager().set(theme);
    Ok(())
}

fn bounded_theme_error(value: String) -> String {
    const MAX_CHARS: usize = 512;
    let mut chars = value.chars().filter(|character| !character.is_control());
    let mut message: String = chars.by_ref().take(MAX_CHARS - 1).collect();
    if chars.next().is_some() {
        message.push('…');
    }
    message
}

fn ansi_layout_job(ui: &egui::Ui, text: &str) -> LayoutJob {
    let palette = app_material::palette(if ui.visuals().dark_mode {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    });
    let body_font = ui
        .style()
        .text_styles
        .get(&TextStyle::Body)
        .cloned()
        .unwrap_or_else(|| FontId::default());
    let mut job = LayoutJob::default();
    job.wrap.max_width = ui.available_width().max(1.0);

    let mut style = initial_style(palette.text);
    let mut remainder = text;
    while let Some(start) = remainder.find("\x1b[") {
        append_styled(&mut job, &remainder[..start], &style, &body_font);
        remainder = &remainder[start + 2..];
        let Some(end) = remainder.find('m') else {
            append_styled(&mut job, "\x1b[", &style, &body_font);
            append_styled(&mut job, remainder, &style, &body_font);
            return job;
        };
        apply_sgr(remainder[..end].split(';'), &mut style, palette.text);
        remainder = &remainder[end + 1..];
    }
    append_styled(&mut job, remainder, &style, &body_font);
    job
}

fn append_styled(job: &mut LayoutJob, text: &str, style: &AnsiStyle, body_font: &FontId) {
    if text.is_empty() {
        return;
    }
    let mut format = TextFormat {
        font_id: FontId::new(
            body_font.size + if style.2 { 0.35 } else { 0.0 },
            body_font.family.clone(),
        ),
        extra_letter_spacing: if style.2 { 0.12 } else { 0.0 },
        color: style.0,
        background: style.1.unwrap_or(Color32::TRANSPARENT),
        italics: style.3,
        underline: if style.4 {
            Stroke::new(1.0_f32, style.0)
        } else {
            Stroke::NONE
        },
        strikethrough: if style.5 {
            Stroke::new(1.0_f32, style.0)
        } else {
            Stroke::NONE
        },
        ..TextFormat::default()
    };
    format.valign = egui::Align::Center;
    job.append(text, 0.0, format);
}

type AnsiStyle = (Color32, Option<Color32>, bool, bool, bool, bool);

fn initial_style(foreground: Color32) -> AnsiStyle {
    (foreground, None, false, false, false, false)
}

fn apply_sgr<'a>(
    parameters: impl Iterator<Item = &'a str>,
    style: &mut AnsiStyle,
    default: Color32,
) {
    let values = parameters
        .map(|value| value.parse::<u16>().unwrap_or(0))
        .collect::<Vec<_>>();
    let mut index = 0;
    while index < values.len() {
        match values[index] {
            0 => *style = initial_style(default),
            1 => style.2 = true,
            3 => style.3 = true,
            4 => style.4 = true,
            9 => style.5 = true,
            22 => style.2 = false,
            23 => style.3 = false,
            24 => style.4 = false,
            29 => style.5 = false,
            30..=37 => style.0 = ansi_color(values[index] - 30),
            39 => style.0 = default,
            40..=47 => style.1 = Some(ansi_color(values[index] - 40)),
            49 => style.1 = None,
            90..=97 => style.0 = ansi_color(values[index] - 90 + 8),
            100..=107 => style.1 = Some(ansi_color(values[index] - 100 + 8)),
            38 | 48 if index + 1 < values.len() => {
                let foreground = values[index] == 38;
                let (color, consumed) = parse_extended_color(&values, index + 1);
                if let Some(color) = color {
                    if foreground {
                        style.0 = color;
                    } else {
                        style.1 = Some(color);
                    }
                }
                index += consumed;
            }
            _ => {}
        }
        index += 1;
    }
}

fn parse_extended_color(values: &[u16], mode_index: usize) -> (Option<Color32>, usize) {
    match values.get(mode_index).copied() {
        Some(5) => values
            .get(mode_index + 1)
            .map(|index| (Some(ansi_color(*index)), 2))
            .unwrap_or((None, 1)),
        Some(2) if mode_index + 3 < values.len() => (
            Some(Color32::from_rgb(
                values[mode_index + 1].min(255) as u8,
                values[mode_index + 2].min(255) as u8,
                values[mode_index + 3].min(255) as u8,
            )),
            4,
        ),
        _ => (None, 1),
    }
}

fn ansi_color(index: u16) -> Color32 {
    const BASIC: [[u8; 3]; 16] = [
        [0, 0, 0],
        [205, 49, 49],
        [13, 188, 121],
        [229, 229, 16],
        [36, 114, 200],
        [188, 63, 188],
        [17, 168, 205],
        [229, 229, 229],
        [102, 102, 102],
        [241, 76, 76],
        [35, 209, 139],
        [245, 245, 67],
        [59, 142, 234],
        [214, 112, 214],
        [41, 184, 219],
        [255, 255, 255],
    ];
    if index < 16 {
        let [red, green, blue] = BASIC[index as usize];
        return Color32::from_rgb(red, green, blue);
    }
    if index < 232 {
        let cube = [0, 95, 135, 175, 215, 255];
        let value = index - 16;
        return Color32::from_rgb(
            cube[(value / 36) as usize],
            cube[((value / 6) % 6) as usize],
            cube[(value % 6) as usize],
        );
    }
    let gray = 8 + (index.min(255) - 232) as u8 * 10;
    Color32::from_gray(gray)
}

fn to_tui_color(color: Color32) -> app_agent::tui::Color {
    app_agent::tui::Color::Rgb(color.r(), color.g(), color.b())
}
