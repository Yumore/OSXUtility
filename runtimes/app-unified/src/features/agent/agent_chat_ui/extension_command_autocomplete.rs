use crate::language::{self, Language};
use app_agent::ChatExtensionCommand;
use eframe::egui::{self, text::CCursor, text::CCursorRange, widgets::text_edit::TextEditState};

const MAX_COMMAND_SUGGESTIONS: usize = 50;

#[derive(Clone, Debug, Eq, PartialEq)]
struct Suggestion {
    name: String,
    description: String,
}

#[derive(Default)]
pub(super) struct ExtensionCommandAutocomplete {
    source_text: String,
    source_cursor_byte: usize,
    suggestions: Vec<Suggestion>,
    selected: usize,
}

impl ExtensionCommandAutocomplete {
    pub(super) fn update(
        &mut self,
        ui: &egui::Ui,
        editor_id: egui::Id,
        text: &str,
        commands: &[ChatExtensionCommand],
        resources: &app_agent::ChatResources,
        locale: Language,
    ) {
        if !ui.memory(|memory| memory.has_focus(editor_id)) {
            self.clear();
            return;
        }
        let Some(state) = TextEditState::load(ui.ctx(), editor_id) else {
            self.clear();
            return;
        };
        let Some(range) = state.cursor.char_range() else {
            self.clear();
            return;
        };
        let [start, end] = range.sorted_cursors();
        if start.index != end.index {
            self.clear();
            return;
        }
        let cursor_byte = char_index_to_byte(text, end.index.min(text.chars().count()));
        let Some(prefix) = slash_command_prefix(text, cursor_byte) else {
            self.clear();
            return;
        };

        let mut suggestions = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for (name, key) in [
            ("help", "agent_chat_command_help_description"),
            ("reload", "agent_chat_command_reload_description"),
            ("clear", "agent_chat_command_clear_description"),
            ("new", "agent_chat_command_clear_description"),
            ("exit", "agent_chat_command_exit_description"),
            ("quit", "agent_chat_command_exit_description"),
            ("provider", "agent_chat_command_provider_description"),
            ("settings", "agent_chat_command_settings_description"),
            ("images", "agent_chat_command_images_description"),
            ("tools", "agent_chat_command_tools_description"),
            ("scoped-models", "agent_chat_scoped_models_description"),
            ("hotkeys", "agent_chat_command_hotkeys_title"),
            ("history", "agent_chat_command_history_description"),
            ("model", "agent_chat_command_model_description"),
            ("thinking", "agent_chat_command_thinking_description"),
            ("usage", "agent_chat_command_usage_description"),
            ("copy", "agent_chat_command_copy_description"),
            ("export", "agent_chat_export"),
            ("import", "agent_chat_command_import_description"),
            ("share", "agent_chat_command_share_description"),
            ("name", "agent_chat_command_name_description"),
            ("compact", "agent_chat_compact_hint"),
            ("context", "agent_chat_command_context_description"),
            ("theme", "agent_chat_command_theme_description"),
            ("trust", "agent_chat_command_trust_description"),
            ("login", "agent_chat_command_login_description"),
            ("logout", "agent_chat_command_logout_description"),
            ("skills", "agent_chat_command_skill_description"),
            ("version", "agent_chat_command_version_description"),
            ("changelog", "agent_chat_command_changelog_description"),
            ("fork", "agent_chat_fork_session_hint"),
            ("clone", "agent_chat_fork_session_hint"),
            ("session", "agent_chat_command_session_description"),
            ("tree", "agent_chat_tree_browse"),
        ] {
            push_suggestion(
                &mut suggestions,
                &mut seen,
                name,
                language::text(locale, key),
                prefix,
            );
        }
        for command in commands {
            let name = command.name.strip_prefix('/').unwrap_or(&command.name);
            if super::is_reserved_pi_builtin(name) {
                continue;
            }
            push_suggestion(
                &mut suggestions,
                &mut seen,
                &command.name,
                &command.description,
                prefix,
            );
        }
        for template in &resources.prompt_templates {
            let name = template.name.strip_prefix('/').unwrap_or(&template.name);
            if super::is_reserved_pi_builtin(name) {
                continue;
            }
            push_suggestion(
                &mut suggestions,
                &mut seen,
                &template.name,
                template.description.as_deref().unwrap_or(""),
                prefix,
            );
        }
        for skill in &resources.skills {
            let name = format!("skill:{}", skill.name);
            push_suggestion(
                &mut suggestions,
                &mut seen,
                &name,
                if skill.description.trim().is_empty() {
                    language::text(locale, "agent_chat_command_skill_description")
                } else {
                    &skill.description
                },
                prefix,
            );
        }
        suggestions.truncate(MAX_COMMAND_SUGGESTIONS);

        if self.source_text != text || self.source_cursor_byte != cursor_byte {
            self.selected = 0;
        }
        self.source_text = text.to_owned();
        self.source_cursor_byte = cursor_byte;
        self.suggestions = suggestions;
        self.selected = self.selected.min(self.suggestions.len().saturating_sub(1));
    }

    pub(super) fn handle_shortcuts(
        &mut self,
        ui: &egui::Ui,
        editor_id: egui::Id,
        text: &mut String,
    ) -> bool {
        if self.suggestions.is_empty()
            || !ui.memory(|memory| memory.has_focus(editor_id))
            || self.source_text != *text
            || self.source_cursor_byte > text.len()
            || !text.is_char_boundary(self.source_cursor_byte)
        {
            return false;
        }

        let action = ui.input_mut(|input| {
            if consume_plain_shortcut(input, egui::Key::ArrowUp) {
                Some(AutocompleteAction::Previous)
            } else if consume_plain_shortcut(input, egui::Key::ArrowDown) {
                Some(AutocompleteAction::Next)
            } else if consume_plain_shortcut(input, egui::Key::Tab) {
                Some(AutocompleteAction::Accept)
            } else {
                None
            }
        });
        match action {
            Some(AutocompleteAction::Previous) => {
                self.selected = self.selected.saturating_sub(1);
                true
            }
            Some(AutocompleteAction::Next) => {
                self.selected = self
                    .selected
                    .saturating_add(1)
                    .min(self.suggestions.len().saturating_sub(1));
                true
            }
            Some(AutocompleteAction::Accept) => {
                self.accept_selected(ui, editor_id, text);
                true
            }
            None => false,
        }
    }

    pub(super) fn show(&self, ui: &mut egui::Ui, language: Language) {
        if self.suggestions.is_empty() {
            return;
        }
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(language::text(
                        language,
                        "agent_chat_command_autocomplete_heading",
                    ))
                    .strong(),
                );
                ui.weak(language::text(
                    language,
                    "agent_chat_command_autocomplete_hint",
                ));
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .id_salt("agent_chat_command_autocomplete")
                .max_height(144.0)
                .show(ui, |ui| {
                    for (index, suggestion) in self.suggestions.iter().enumerate() {
                        let label = format!("/{}", suggestion.name);
                        let row = ui.horizontal(|ui| {
                            ui.label(if index == self.selected {
                                egui::RichText::new(label).strong()
                            } else {
                                egui::RichText::new(label)
                            });
                            if !suggestion.description.is_empty() {
                                ui.weak(&suggestion.description);
                            }
                        });
                        if index == self.selected && !ui.is_rect_visible(row.response.rect) {
                            ui.scroll_to_rect(row.response.rect, Some(egui::Align::Center));
                        }
                    }
                });
        });
    }

    fn accept_selected(&mut self, ui: &egui::Ui, editor_id: egui::Id, text: &mut String) {
        if self.source_text != *text
            || self.source_cursor_byte > text.len()
            || !text.is_char_boundary(self.source_cursor_byte)
            || self.source_cursor_byte == 0
            || !text.starts_with('/')
        {
            self.clear();
            return;
        }
        let Some(suggestion) = self.suggestions.get(self.selected) else {
            return;
        };
        text.replace_range(1..self.source_cursor_byte, &suggestion.name);
        let mut cursor_byte = 1 + suggestion.name.len();
        if !text[cursor_byte..]
            .chars()
            .next()
            .is_some_and(char::is_whitespace)
        {
            text.insert(cursor_byte, ' ');
            cursor_byte += 1;
        }
        let cursor_char = text[..cursor_byte].chars().count();
        let mut state = TextEditState::load(ui.ctx(), editor_id).unwrap_or_default();
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(cursor_char))));
        state.store(ui.ctx(), editor_id);
        self.clear();
    }

    fn clear(&mut self) {
        self.source_text.clear();
        self.source_cursor_byte = 0;
        self.suggestions.clear();
        self.selected = 0;
    }
}

fn push_suggestion(
    suggestions: &mut Vec<Suggestion>,
    seen: &mut std::collections::BTreeSet<String>,
    name: &str,
    description: &str,
    prefix: &str,
) {
    let name = name.strip_prefix('/').unwrap_or(name);
    if name.is_empty()
        || name.chars().any(char::is_whitespace)
        || !name.starts_with(prefix)
        || !seen.insert(name.to_owned())
    {
        return;
    }
    suggestions.push(Suggestion {
        name: name.to_owned(),
        description: description.to_owned(),
    });
}

enum AutocompleteAction {
    Previous,
    Next,
    Accept,
}

fn slash_command_prefix(text: &str, cursor_byte: usize) -> Option<&str> {
    if text.contains('\n')
        || text.contains('\r')
        || !text.starts_with('/')
        || cursor_byte == 0
        || cursor_byte > text.len()
        || !text.is_char_boundary(cursor_byte)
    {
        return None;
    }
    let command_end = text
        .char_indices()
        .find_map(|(index, character)| character.is_whitespace().then_some(index))
        .unwrap_or(text.len());
    if cursor_byte > command_end {
        return None;
    }
    Some(&text[1..cursor_byte])
}

fn consume_plain_shortcut(input: &mut egui::InputState, key: egui::Key) -> bool {
    let index = input.events.iter().position(|event| {
        matches!(
            event,
            egui::Event::Key {
                key: event_key,
                modifiers,
                pressed: true,
                ..
            } if *event_key == key && modifiers.matches_exact(egui::Modifiers::NONE)
        )
    });
    let Some(index) = index else {
        return false;
    };
    input.events.remove(index);
    true
}

fn char_index_to_byte(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map(|(byte, _)| byte)
        .unwrap_or(text.len())
}
