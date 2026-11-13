use crate::{material_card, UnifiedApp};
use eframe::egui;

const HELP_TEXT_SIMPLIFIED_CHINESE: &str =
    include_str!("../../../../../configs/android-cleanad/help.md");
const HELP_TEXT_TRADITIONAL_CHINESE: &str =
    include_str!("../../../../../configs/android-cleanad/help.zh-TW.md");
const HELP_TEXT_ENGLISH: &str = include_str!("../../../../../configs/android-cleanad/help.en.md");
const PROMPT_TEXT_SIMPLIFIED_CHINESE: &str =
    include_str!("../../../../../configs/android-cleanad/prompts/android-settings-guide.zh-CN.md");
const PROMPT_TEXT_TRADITIONAL_CHINESE: &str =
    include_str!("../../../../../configs/android-cleanad/prompts/android-settings-guide.zh-TW.md");
const PROMPT_TEXT_ENGLISH: &str =
    include_str!("../../../../../configs/android-cleanad/prompts/android-settings-guide.en.md");
const ANDROID_ISSUE_TEMPLATE_URL: &str =
    "https://github.com/rddmwmddr/android-ad-cleaner/issues/new/choose";

impl UnifiedApp {
    pub(super) fn show_android_help(&self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        egui::ScrollArea::vertical()
            .id_salt("android_help_page")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.heading(crate::language::text(language, "android_help_title"));
                ui.label(crate::language::text(language, "android_help_disclaimer"));
                ui.add_space(8.0);

                material_card(ui, self.theme, |ui| {
                    render_help_markdown(ui, localized_help_text(language))
                });
                ui.add_space(8.0);
                material_card(ui, self.theme, |ui| show_connection_guide(ui, language));
                ui.add_space(8.0);
                material_card(ui, self.theme, |ui| show_local_prompt(ui, language));
                ui.add_space(8.0);
                material_card(ui, self.theme, |ui| show_feedback_link(ui, language));
            });
    }
}

fn localized_help_text(language: crate::language::Language) -> &'static str {
    match language {
        crate::language::Language::SimplifiedChinese => HELP_TEXT_SIMPLIFIED_CHINESE,
        crate::language::Language::TraditionalChinese => HELP_TEXT_TRADITIONAL_CHINESE,
        crate::language::Language::English => HELP_TEXT_ENGLISH,
    }
}

fn localized_prompt_text(language: crate::language::Language) -> &'static str {
    match language {
        crate::language::Language::SimplifiedChinese => PROMPT_TEXT_SIMPLIFIED_CHINESE,
        crate::language::Language::TraditionalChinese => PROMPT_TEXT_TRADITIONAL_CHINESE,
        crate::language::Language::English => PROMPT_TEXT_ENGLISH,
    }
}

fn render_help_markdown(ui: &mut egui::Ui, help_text: &str) {
    let mut in_code_block = false;
    for line in help_text.lines() {
        let line = line.trim_end();
        if line.starts_with("```") {
            in_code_block = !in_code_block;
            continue;
        }
        if in_code_block {
            ui.monospace(line);
        } else if let Some(text) = line.strip_prefix("# ") {
            ui.heading(strip_inline_markers(text));
        } else if let Some(text) = line.strip_prefix("## ") {
            ui.separator();
            ui.strong(strip_inline_markers(text));
        } else if let Some(text) = line.strip_prefix("- ") {
            ui.horizontal_wrapped(|ui| {
                ui.label("•");
                ui.label(strip_inline_markers(text));
            });
        } else if !line.is_empty() {
            ui.label(strip_inline_markers(line));
        }
    }
}

fn show_connection_guide(ui: &mut egui::Ui, language: crate::language::Language) {
    ui.strong(crate::language::text(
        language,
        "android_connection_guide_title",
    ));
    ui.add_space(6.0);
    ui.label(crate::language::text(
        language,
        "android_connection_guide_note",
    ));

    ui.collapsing(
        crate::language::text(language, "android_enable_developer_mode"),
        |ui| {
            ui.label(crate::language::text(
                language,
                "android_developer_mode_steps",
            ));
            ui.label(crate::language::text(
                language,
                "android_developer_mode_paths",
            ));
        },
    );
    ui.collapsing(
        crate::language::text(language, "android_enable_usb_debugging"),
        |ui| {
            ui.label(crate::language::text(
                language,
                "android_usb_debugging_steps",
            ));
            ui.label(crate::language::text(
                language,
                "android_usb_debugging_extra",
            ));
        },
    );
    ui.collapsing(
        crate::language::text(language, "android_connect_and_authorize"),
        |ui| {
            ui.label(crate::language::text(language, "android_connect_steps"));
        },
    );
    ui.collapsing(
        crate::language::text(language, "android_check_connection"),
        |ui| {
            ui.label(crate::language::text(
                language,
                "android_check_connection_steps",
            ));
            ui.label(crate::language::text(
                language,
                "android_authorization_troubleshooting",
            ));
        },
    );

    ui.add_space(6.0);
    ui.strong(crate::language::text(language, "android_disable_debugging"));
    ui.label(crate::language::text(
        language,
        "android_disable_debugging_note",
    ));
}

fn show_local_prompt(ui: &mut egui::Ui, language: crate::language::Language) {
    ui.strong(crate::language::text(
        language,
        "android_local_prompt_title",
    ));
    ui.label(crate::language::text(language, "android_local_prompt_note"));

    let Some(prompt) = extract_prompt_body(localized_prompt_text(language)) else {
        ui.colored_label(
            app_material::error(),
            crate::language::text(language, "android_prompt_invalid"),
        );
        return;
    };

    egui::ScrollArea::vertical()
        .id_salt("android_help_prompt")
        .max_height(220.0)
        .show(ui, |ui| {
            ui.monospace(prompt);
        });

    if ui
        .button(crate::language::text(language, "android_copy_prompt"))
        .clicked()
    {
        ui.ctx().copy_text(prompt.to_owned());
    }
    ui.small(crate::language::text(language, "android_copy_prompt_note"));
}

fn show_feedback_link(ui: &mut egui::Ui, language: crate::language::Language) {
    ui.strong(crate::language::text(language, "android_feedback_title"));
    ui.label(crate::language::text(language, "android_feedback_note"));
    ui.hyperlink_to(
        crate::language::text(language, "android_open_issue_template"),
        ANDROID_ISSUE_TEMPLATE_URL,
    );
}

fn extract_prompt_body(markdown: &str) -> Option<&str> {
    const START: &str = "```text";
    const END: &str = "\n```";

    let start = markdown.find(START)? + START.len();
    let remaining = markdown[start..]
        .strip_prefix("\r\n")
        .or_else(|| markdown[start..].strip_prefix('\n'))?;
    let end = remaining.find(END)?;
    Some(
        remaining[..end]
            .strip_suffix('\r')
            .unwrap_or(&remaining[..end]),
    )
}

fn strip_inline_markers(text: &str) -> String {
    text.replace("**", "").replace('`', "")
}
