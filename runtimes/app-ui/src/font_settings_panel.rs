use crate::cjk_font::{self, FontSelection, RuntimeFont};
use eframe::egui::{self, ComboBox, RichText};

pub(crate) struct FontSettingsPanel {
    fonts: Vec<RuntimeFont>,
    selected: FontSelection,
    error: Option<String>,
}

impl Default for FontSettingsPanel {
    fn default() -> Self {
        let (fonts, mut error) = match cjk_font::scan_runtime_fonts() {
            Ok(fonts) => (fonts, None),
            Err(error) => (Vec::new(), Some(error)),
        };
        let selected = match cjk_font::load_selection() {
            Ok(Some(selection)) => selection,
            Ok(None) => cjk_font::configured_default_selection()
                .unwrap_or(FontSelection::System),
            Err(selection_error) => {
                error.get_or_insert(selection_error);
                FontSelection::System
            }
        };
        let selected = match selected {
            FontSelection::Runtime(path) => {
                let exists = fonts.iter().any(|font| font.relative_path == path);
                let selection = FontSelection::Runtime(path);
                if exists {
                    match cjk_font::validate_selection(&selection) {
                        Ok(()) => selection,
                        Err(font_error) => {
                            error = Some(format!("上次选择的字体不可用，已回退系统默认：{font_error}"));
                            FontSelection::System
                        }
                    }
                } else {
                    error = Some("上次选择的字体已不在字体库中，已回退系统默认。".to_owned());
                    FontSelection::System
                }
            }
            FontSelection::System => FontSelection::System,
        };
        Self {
            fonts,
            selected,
            error,
        }
    }
}

impl FontSettingsPanel {
    pub(crate) fn show(&mut self, ui: &mut egui::Ui) {
        ui.group(|ui| {
            ui.label(RichText::new("界面显示").strong());
            ui.label("默认使用 Windows 系统界面字体，并使用系统中文字形回退。可选字体从 runtimes/myFonts 扫描。");
            ui.horizontal_wrapped(|ui| {
                let mut candidate = self.selected.clone();
                ComboBox::from_id_source("anti_defender_ui_font")
                    .width(320.0)
                    .selected_text(selection_label(&self.selected))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut candidate,
                            FontSelection::System,
                            "系统默认（Windows）",
                        );
                        for font in &self.fonts {
                            ui.selectable_value(
                                &mut candidate,
                                FontSelection::Runtime(font.relative_path.clone()),
                                &font.relative_path,
                            );
                        }
                    });
                if candidate != self.selected {
                    self.apply_selection(candidate, ui.ctx());
                }
                if ui.button("重新扫描字体").clicked() {
                    self.refresh_fonts(ui.ctx());
                }
            });
            ui.small(format!("字体库：{} 个字体文件", self.fonts.len()));
            if let Some(error) = &self.error {
                ui.colored_label(crate::material::warning(), error);
            }
        });
    }

    fn apply_selection(&mut self, selection: FontSelection, context: &egui::Context) {
        if let Err(error) = cjk_font::apply_selection(context, &selection) {
            self.error = Some(format!("字体切换失败，继续使用当前字体：{error}"));
            return;
        }
        self.selected = selection.clone();
        self.error = cjk_font::save_selection(&selection)
            .err()
            .map(|error| format!("字体已切换，但无法保存选择：{error}"));
    }

    fn refresh_fonts(&mut self, context: &egui::Context) {
        match cjk_font::scan_runtime_fonts() {
            Ok(fonts) => {
                self.fonts = fonts;
                if let FontSelection::Runtime(path) = &self.selected {
                    if !self.fonts.iter().any(|font| &font.relative_path == path) {
                        match cjk_font::apply_selection(context, &FontSelection::System) {
                            Ok(()) => {
                                self.selected = FontSelection::System;
                                self.error = cjk_font::save_selection(&FontSelection::System)
                                    .err()
                                    .map(|error| {
                                        format!("字体已移除，已回退系统默认，但设置保存失败：{error}")
                                    })
                                    .or_else(|| {
                                        Some("已选字体已从字体库移除，当前已回退系统默认。".to_owned())
                                    });
                            }
                            Err(error) => {
                                self.error = Some(format!(
                                    "字体已移除，无法应用系统默认字体：{error}"
                                ));
                            }
                        }
                    } else {
                        self.error = None;
                    }
                } else {
                    self.error = None;
                }
            }
            Err(error) => self.error = Some(error),
        }
    }
}

fn selection_label(selection: &FontSelection) -> &str {
    match selection {
        FontSelection::System => "系统默认（Windows）",
        FontSelection::Runtime(path) => path,
    }
}
