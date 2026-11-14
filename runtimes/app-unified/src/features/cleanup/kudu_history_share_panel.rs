use crate::kudu_history_share_card::{
    render_cleanup_share_card, RenderedShareCard, ShareCardFormat, ShareCardTheme,
};
use crate::language::Language;
use app_core::kudu_history_share::CleanupShareData;
use eframe::egui::{self, Context, TextureHandle, TextureOptions};
use std::borrow::Cow;
use url::Url;

#[derive(Default)]
pub(super) struct KuduHistorySharePanel {
    open: bool,
    data: Option<CleanupShareData>,
    theme: ShareCardTheme,
    format: ShareCardFormat,
    breakdown: bool,
    rendered: Option<RenderedShareCard>,
    texture: Option<TextureHandle>,
    message: Option<(bool, String)>,
}

impl KuduHistorySharePanel {
    pub(super) fn open_history(&mut self, data: CleanupShareData, context: &Context) {
        self.open = true;
        self.data = Some(data);
        self.theme = ShareCardTheme::Dark;
        self.format = ShareCardFormat::Landscape;
        self.breakdown = true;
        self.message = None;
        self.rebuild_preview(context);
    }

    pub(super) fn show(&mut self, context: &Context, language: Language) {
        if !self.open {
            return;
        }
        let mut open = self.open;
        egui::Window::new(crate::language::text(
            language,
            "cleanup_share_dialog_title",
        ))
        .collapsible(false)
        .resizable(true)
        .default_width(760.0)
        .open(&mut open)
        .show(context, |ui| self.draw(ui, context, language));
        self.open = open;
        if !self.open {
            self.data = None;
            self.rendered = None;
            self.texture = None;
            self.message = None;
        }
    }

    fn draw(&mut self, ui: &mut egui::Ui, context: &Context, language: Language) {
        let text = |key| crate::language::text(language, key);
        let Some(data) = self.data.clone() else {
            ui.label(text("cleanup_share_empty"));
            return;
        };
        ui.label(text("cleanup_share_intro"));
        ui.colored_label(
            app_material::text_secondary(),
            text("cleanup_share_privacy"),
        );

        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(text("cleanup_share_theme"));
            egui::ComboBox::from_id_salt("unified_kudu_history_share_theme")
                .selected_text(match self.theme {
                    ShareCardTheme::Dark => text("cleanup_share_theme_dark"),
                    ShareCardTheme::Light => text("cleanup_share_theme_light"),
                })
                .show_ui(ui, |ui| {
                    changed |= ui
                        .selectable_value(
                            &mut self.theme,
                            ShareCardTheme::Dark,
                            text("cleanup_share_theme_dark"),
                        )
                        .changed();
                    changed |= ui
                        .selectable_value(
                            &mut self.theme,
                            ShareCardTheme::Light,
                            text("cleanup_share_theme_light"),
                        )
                        .changed();
                });
            ui.label(text("cleanup_share_layout"));
            egui::ComboBox::from_id_salt("unified_kudu_history_share_format")
                .selected_text(match self.format {
                    ShareCardFormat::Landscape => text("cleanup_share_layout_landscape"),
                    ShareCardFormat::Square => text("cleanup_share_layout_square"),
                })
                .show_ui(ui, |ui| {
                    changed |= ui
                        .selectable_value(
                            &mut self.format,
                            ShareCardFormat::Landscape,
                            text("cleanup_share_layout_landscape"),
                        )
                        .changed();
                    changed |= ui
                        .selectable_value(
                            &mut self.format,
                            ShareCardFormat::Square,
                            text("cleanup_share_layout_square"),
                        )
                        .changed();
                });
            if !data.categories.is_empty() {
                changed |= ui
                    .checkbox(&mut self.breakdown, text("cleanup_share_breakdown"))
                    .changed();
            }
        });
        if changed {
            self.rebuild_preview(context);
        }

        if let (Some(texture), Some(card)) = (&self.texture, &self.rendered) {
            let width = ui
                .available_width()
                .clamp(300.0, 660.0)
                .min(card.width as f32);
            let height = width * card.height as f32 / card.width as f32;
            ui.add_space(8.0);
            ui.add(egui::Image::from_texture(texture).fit_to_exact_size(egui::vec2(width, height)));
        } else {
            ui.label(text("cleanup_share_preview_unavailable"));
        }

        let caption = text("cleanup_share_caption")
            .replace("{bytes}", &format_bytes(data.bytes))
            .replace("{items}", &format_number(data.items))
            .replace("{cleanups}", &format_number(data.cleanups));
        let title =
            text("cleanup_share_external_title").replace("{size}", &format_bytes(data.bytes));
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.button(text("cleanup_share_save_png")).clicked() {
                self.save_png(language);
            }
            if ui.button(text("cleanup_share_copy_image")).clicked() {
                self.copy_image();
            }
            if ui.button(text("cleanup_share_copy_caption")).clicked() {
                self.copy_caption(&caption);
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (label, link) in cleanup_share_links(&caption, &title) {
                if ui.button(label).clicked() {
                    context.open_url(egui::OpenUrl::new_tab(link));
                    self.message = Some((false, format!("Opening the {label} sharing page.")));
                }
            }
        });
        if let Some((is_error, message)) = &self.message {
            ui.colored_label(
                if *is_error {
                    app_material::error()
                } else {
                    app_material::success()
                },
                localized_share_message(language, message),
            );
        }
    }

    fn rebuild_preview(&mut self, context: &Context) {
        let Some(data) = &self.data else {
            return;
        };
        match render_cleanup_share_card(data, self.theme, self.format, self.breakdown) {
            Ok(card) => {
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [card.width as usize, card.height as usize],
                    &card.rgba,
                );
                if let Some(texture) = &mut self.texture {
                    texture.set(image, TextureOptions::LINEAR);
                } else {
                    self.texture = Some(context.load_texture(
                        "unified-kudu-history-share-card",
                        image,
                        TextureOptions::LINEAR,
                    ));
                }
                self.rendered = Some(card);
                self.message = None;
            }
            Err(error) => {
                self.rendered = None;
                self.texture = None;
                self.message = Some((true, error));
            }
        }
    }

    fn save_png(&mut self, language: Language) {
        let Some(card) = &self.rendered else {
            return;
        };
        let Some(path) = rfd::FileDialog::new()
            .add_filter(
                crate::language::text(language, "cleanup_share_png_file_type"),
                &["png"],
            )
            .set_file_name("kudu-cleanup.png")
            .save_file()
        else {
            return;
        };
        match std::fs::write(path, &card.png) {
            Ok(()) => self.message = Some((false, "Saved the share card as PNG.".to_owned())),
            Err(error) => self.message = Some((true, format!("Could not save PNG: {error}"))),
        }
    }

    fn copy_image(&mut self) {
        let Some(card) = &self.rendered else {
            return;
        };
        let image = arboard::ImageData {
            width: card.width as usize,
            height: card.height as usize,
            bytes: Cow::Borrowed(&card.rgba),
        };
        match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_image(image)) {
            Ok(()) => self.message = Some((false, "Copied the share-card image.".to_owned())),
            Err(error) => self.message = Some((true, format!("Could not copy image: {error}"))),
        }
    }

    fn copy_caption(&mut self, caption: &str) {
        match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_text(caption)) {
            Ok(()) => self.message = Some((false, "Copied the share caption.".to_owned())),
            Err(error) => self.message = Some((true, format!("Could not copy caption: {error}"))),
        }
    }
}

fn localized_share_message(language: Language, message: &str) -> String {
    let text = |key| crate::language::text(language, key);
    match message {
        "Saved the share card as PNG." => text("cleanup_share_saved_png").to_owned(),
        "Copied the share-card image." => text("cleanup_share_copied_image").to_owned(),
        "Copied the share caption." => text("cleanup_share_copied_caption").to_owned(),
        "内置分享卡字体不可用。" => {
            text("cleanup_share_error_font_unavailable").to_owned()
        }
        "内置分享卡字体无法读取。" => text("cleanup_share_error_font_read").to_owned(),
        _ => {
            if let Some(service) = message
                .strip_prefix("Opening the ")
                .and_then(|message| message.strip_suffix(" sharing page."))
            {
                return text("cleanup_share_opening_link").replace("{service}", service);
            }
            for (prefix, key) in [
                ("Could not save PNG: ", "cleanup_share_error_save_png"),
                ("Could not copy image: ", "cleanup_share_error_copy_image"),
                (
                    "Could not copy caption: ",
                    "cleanup_share_error_copy_caption",
                ),
                ("PNG 编码失败：", "cleanup_share_error_encode_png"),
            ] {
                if let Some(detail) = message.strip_prefix(prefix) {
                    return text(key).replace("{detail}", detail);
                }
            }
            message.to_owned()
        }
    }
}

fn cleanup_share_links(caption: &str, title: &str) -> Vec<(&'static str, String)> {
    let mut links = Vec::new();
    if let Ok(mut url) = Url::parse("https://x.com/intent/tweet") {
        url.query_pairs_mut().append_pair("text", caption);
        links.push(("X", url.to_string()));
    }
    if let Ok(mut url) = Url::parse("https://www.reddit.com/submit") {
        url.query_pairs_mut()
            .append_pair("url", "https://usekudu.com")
            .append_pair("title", title);
        links.push(("Reddit", url.to_string()));
    }
    if let Ok(mut url) = Url::parse("https://bsky.app/intent/compose") {
        url.query_pairs_mut().append_pair("text", caption);
        links.push(("Bluesky", url.to_string()));
    }
    if let Ok(mut url) = Url::parse("https://wa.me/") {
        url.query_pairs_mut().append_pair("text", caption);
        links.push(("WhatsApp", url.to_string()));
    }
    if let Ok(mut url) = Url::parse("https://t.me/share/url") {
        let telegram_caption = caption.replace("https://usekudu.com", "");
        url.query_pairs_mut()
            .append_pair("url", "https://usekudu.com")
            .append_pair("text", telegram_caption.trim());
        links.push(("Telegram", url.to_string()));
    }
    links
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
