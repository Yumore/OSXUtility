use crate::kudu_history_share_card::{
    render_cleanup_share_card, RenderedShareCard, ShareCardFormat, ShareCardTheme,
};
use app_core::kudu_history_share::CleanupShareData;
use eframe::egui::{self, Context, TextureHandle, TextureOptions};
use std::borrow::Cow;
use url::Url;

#[derive(Default)]
pub struct KuduHistorySharePanel {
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
    pub fn open_history(&mut self, data: CleanupShareData, context: &Context) {
        self.open = true;
        self.data = Some(data);
        self.theme = ShareCardTheme::Dark;
        self.format = ShareCardFormat::Landscape;
        self.breakdown = true;
        self.message = None;
        self.rebuild_preview(context);
    }

    pub fn show(&mut self, context: &Context) {
        if !self.open {
            return;
        }
        let mut open = self.open;
        egui::Window::new("分享清理成果")
            .collapsible(false)
            .resizable(true)
            .default_width(760.0)
            .open(&mut open)
            .show(context, |ui| self.draw(ui, context));
        self.open = open;
        if !self.open {
            self.data = None;
            self.rendered = None;
            self.texture = None;
            self.message = None;
        }
    }

    fn draw(&mut self, ui: &mut egui::Ui, context: &Context) {
        let Some(data) = self.data.clone() else {
            ui.label("没有可分享的清理记录。");
            return;
        };
        ui.label("生成可保存或复制的清理分享卡片。");
        ui.colored_label(
            crate::material::text_secondary(),
            "卡片只包含清理总量、清理项和固定类别；不会包含路径、错误、计划任务或设备信息。平台链接仅在点击后打开。",
        );

        let mut changed = false;
        crate::responsive_layout::field_row(ui, |ui| {
            crate::responsive_layout::field_group(ui, "卡片主题", 120.0, |ui, width| {
                egui::ComboBox::from_id_source("kudu_history_share_theme")
                    .width(width.min(120.0))
                    .selected_text(match self.theme {
                        ShareCardTheme::Dark => "深色",
                        ShareCardTheme::Light => "浅色",
                    })
                    .show_ui(ui, |ui| {
                        changed |= ui
                            .selectable_value(&mut self.theme, ShareCardTheme::Dark, "深色")
                            .changed();
                        changed |= ui
                            .selectable_value(&mut self.theme, ShareCardTheme::Light, "浅色")
                            .changed();
                    });
            });
            crate::responsive_layout::field_group(ui, "卡片布局", 120.0, |ui, width| {
                egui::ComboBox::from_id_source("kudu_history_share_format")
                    .width(width.min(120.0))
                    .selected_text(match self.format {
                        ShareCardFormat::Landscape => "横版",
                        ShareCardFormat::Square => "方形",
                    })
                    .show_ui(ui, |ui| {
                        changed |= ui
                            .selectable_value(&mut self.format, ShareCardFormat::Landscape, "横版")
                            .changed();
                        changed |= ui
                            .selectable_value(&mut self.format, ShareCardFormat::Square, "方形")
                            .changed();
                    });
            });
            if !data.categories.is_empty() {
                crate::responsive_layout::field_group(ui, "内容", 120.0, |ui, _| {
                    changed |= ui.checkbox(&mut self.breakdown, "显示类别明细").changed();
                });
            }
        });
        if changed {
            self.rebuild_preview(context);
        }

        if let (Some(texture), Some(card)) = (&self.texture, &self.rendered) {
            let max_width = ui.available_width().clamp(300.0, 660.0);
            let width = max_width.min(card.width as f32);
            let height = width * card.height as f32 / card.width as f32;
            ui.add_space(8.0);
            ui.add(egui::Image::from_texture(texture).fit_to_exact_size(egui::vec2(width, height)));
        } else {
            ui.label("分享卡片预览不可用。");
        }

        let caption = share_caption(&data);
        let title = format!("Kudu cleanup · {}", format_bytes(data.bytes));
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.button("保存 PNG").clicked() {
                self.save_png();
            }
            if ui.button("复制图像").clicked() {
                self.copy_image();
            }
            if ui.button("复制说明").clicked() {
                ui.output_mut(|output| output.copied_text = caption.clone());
                self.message = Some((false, "分享说明已复制。".to_owned()));
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (label, link) in cleanup_share_links(&caption, &title) {
                if ui.button(label).clicked() {
                    match webbrowser::open(&link) {
                        Ok(()) => self.message = Some((false, format!("已打开 {label} 分享页。"))),
                        Err(error) => {
                            self.message = Some((true, format!("无法打开 {label} 分享页：{error}")))
                        }
                    }
                }
            }
        });
        if let Some((is_error, message)) = &self.message {
            ui.colored_label(
                if *is_error {
                    crate::material::error()
                } else {
                    crate::material::success()
                },
                message,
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
                        "kudu-history-share-card",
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

    fn save_png(&mut self) {
        let Some(card) = &self.rendered else {
            return;
        };
        let Some(path) = rfd::FileDialog::new()
            .add_filter("PNG 图像", &["png"])
            .set_file_name("kudu-cleanup.png")
            .save_file()
        else {
            return;
        };
        match std::fs::write(path, &card.png) {
            Ok(()) => self.message = Some((false, "分享卡已保存为 PNG。".to_owned())),
            Err(error) => self.message = Some((true, format!("保存 PNG 失败：{error}"))),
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
            Ok(()) => self.message = Some((false, "分享卡图像已复制。".to_owned())),
            Err(error) => self.message = Some((true, format!("复制图像失败：{error}"))),
        }
    }
}

fn share_caption(data: &CleanupShareData) -> String {
    format!(
        "Freed {} across {} items in {} cleanups with Kudu. https://usekudu.com",
        format_bytes(data.bytes),
        format_number(data.items),
        format_number(data.cleanups)
    )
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

#[cfg(test)]
mod tests {
    use super::{cleanup_share_links, share_caption};
    use app_core::kudu_history_share::CleanupShareData;
    use url::Url;

    #[test]
    fn generated_platform_links_encode_caption_without_extra_parameters() {
        let data = CleanupShareData {
            bytes: 2_048,
            items: 1_204,
            cleanups: 3,
            categories: Vec::new(),
        };
        let caption = share_caption(&data);
        let links = cleanup_share_links(&caption, "Kudu & friends");
        assert_eq!(links.len(), 5);
        for (name, link) in links {
            let url = Url::parse(&link).unwrap();
            assert_eq!(url.scheme(), "https");
            if name == "Reddit" {
                assert_eq!(
                    url.query_pairs().find(|(key, _)| key == "title").unwrap().1,
                    "Kudu & friends"
                );
                assert_eq!(
                    url.query_pairs().find(|(key, _)| key == "url").unwrap().1,
                    "https://usekudu.com"
                );
            } else if name == "Telegram" {
                assert_eq!(
                    url.query_pairs().find(|(key, _)| key == "url").unwrap().1,
                    "https://usekudu.com"
                );
                assert!(!url
                    .query_pairs()
                    .find(|(key, _)| key == "text")
                    .unwrap()
                    .1
                    .contains("https://usekudu.com"));
            } else {
                assert_eq!(url.query_pairs().count(), 1);
                assert_eq!(url.query_pairs().next().unwrap().1, caption);
            }
        }
    }
}
