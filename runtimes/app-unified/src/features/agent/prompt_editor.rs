use std::{collections::VecDeque, ops::Range};

use eframe::egui::{self, text::CCursor, text::CCursorRange, widgets::text_edit::TextEditState};

const MAX_KILL_RING_ENTRIES: usize = 64;
const MAX_KILL_RING_BYTES: usize = 1024 * 1024;
const MAX_KILL_ENTRY_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy)]
enum KillDirection {
    Backward,
    Forward,
}

#[derive(Default)]
pub(crate) struct PromptEditor {
    kill_ring: VecDeque<String>,
    kill_ring_bytes: usize,
    last_action_was_kill: bool,
    last_action_was_yank: bool,
    last_yank_range: Option<Range<usize>>,
}

impl PromptEditor {
    pub(crate) fn handle_shortcuts(
        &mut self,
        ui: &egui::Ui,
        editor_id: egui::Id,
        text: &mut String,
    ) -> bool {
        if !ui.memory(|memory| memory.has_focus(editor_id)) {
            self.last_action_was_kill = false;
            self.last_action_was_yank = false;
            self.last_yank_range = None;
            return false;
        }

        let events = ui.input(|input| input.events.clone());
        let mut kill_shortcut_seen = false;
        let mut yank_shortcut_seen = false;
        let mut yank_pop_shortcut_seen = false;
        let mut other_edit_activity = false;
        for event in &events {
            match event {
                egui::Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    ..
                } if is_kill_shortcut(*key, *modifiers) => kill_shortcut_seen = true,
                egui::Event::Key {
                    key: egui::Key::Y,
                    modifiers,
                    pressed: true,
                    ..
                } if modifiers.matches_exact(egui::Modifiers::CTRL) => yank_shortcut_seen = true,
                egui::Event::Key {
                    key: egui::Key::Y,
                    modifiers,
                    pressed: true,
                    ..
                } if modifiers.matches_exact(egui::Modifiers::ALT) => yank_pop_shortcut_seen = true,
                egui::Event::Key { pressed: true, .. }
                | egui::Event::Text(_)
                | egui::Event::Paste(_)
                | egui::Event::PointerButton { pressed: true, .. } => other_edit_activity = true,
                _ => {}
            }
        }
        if other_edit_activity
            && !kill_shortcut_seen
            && !yank_shortcut_seen
            && !yank_pop_shortcut_seen
        {
            self.last_action_was_kill = false;
            self.last_action_was_yank = false;
            self.last_yank_range = None;
        }

        let shortcut = ui.input_mut(|input| {
            if consume_exact_key(input, egui::Key::K, egui::Modifiers::CTRL) {
                Some((Some(KillDirection::Forward), LineMode::ToEnd))
            } else if consume_exact_key(input, egui::Key::U, egui::Modifiers::CTRL) {
                Some((Some(KillDirection::Backward), LineMode::ToStart))
            } else if consume_exact_key(input, egui::Key::W, egui::Modifiers::CTRL) {
                Some((Some(KillDirection::Backward), LineMode::PreviousWord))
            } else if consume_exact_key(input, egui::Key::Backspace, egui::Modifiers::ALT) {
                Some((Some(KillDirection::Backward), LineMode::PreviousWord))
            } else if consume_exact_key(input, egui::Key::D, egui::Modifiers::ALT)
                || consume_exact_key(input, egui::Key::Delete, egui::Modifiers::ALT)
            {
                Some((Some(KillDirection::Forward), LineMode::NextWord))
            } else if !self.kill_ring.is_empty()
                && consume_exact_key(input, egui::Key::Y, egui::Modifiers::CTRL)
            {
                Some((None, LineMode::Yank))
            } else if consume_exact_key(input, egui::Key::Y, egui::Modifiers::ALT) {
                Some((None, LineMode::YankPop))
            } else {
                None
            }
        });
        let Some((direction, mode)) = shortcut else {
            return false;
        };

        let mut state = TextEditState::load(ui.ctx(), editor_id).unwrap_or_default();
        let char_count = text.chars().count();
        let current_range = state
            .cursor
            .char_range()
            .unwrap_or_else(|| CCursorRange::one(CCursor::new(char_count)));
        let [start_cursor, end_cursor] = current_range.sorted_cursors();
        let selection = start_cursor.index.min(char_count)..end_cursor.index.min(char_count);

        if matches!(mode, LineMode::Yank) {
            return self.yank(text, selection, &mut state, ui, editor_id);
        }
        if matches!(mode, LineMode::YankPop) {
            return self.yank_pop(text, &mut state, ui, editor_id);
        }

        let cursor = current_range.primary.index.min(char_count);
        let range = if !selection.is_empty() {
            selection
        } else {
            match mode {
                LineMode::ToEnd => cursor..line_end(text, cursor),
                LineMode::ToStart => line_start(text, cursor)..cursor,
                LineMode::PreviousWord => previous_word_start(text, cursor)..cursor,
                LineMode::NextWord => cursor..next_word_end(text, cursor),
                LineMode::Yank | LineMode::YankPop => unreachable!(),
            }
        };
        if range.is_empty() {
            return true;
        }

        let byte_range = char_range_to_byte_range(text, range.clone());
        let killed = text[byte_range.clone()].to_owned();
        if killed.len() > MAX_KILL_ENTRY_BYTES {
            self.last_action_was_kill = false;
            self.last_action_was_yank = false;
            self.last_yank_range = None;
            return true;
        }
        text.replace_range(byte_range, "");
        let stored = self.push_kill(&killed, direction.unwrap_or(KillDirection::Backward));
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(range.start))));
        state.clone().store(ui.ctx(), editor_id);
        self.last_action_was_kill = stored;
        self.last_action_was_yank = false;
        self.last_yank_range = None;
        true
    }

    fn yank(
        &mut self,
        text: &mut String,
        selection: Range<usize>,
        state: &mut TextEditState,
        ui: &egui::Ui,
        editor_id: egui::Id,
    ) -> bool {
        let Some(value) = self.kill_ring.front().cloned() else {
            return true;
        };
        self.last_action_was_kill = false;
        self.last_action_was_yank = true;
        let byte_range = char_range_to_byte_range(text, selection.clone());
        text.replace_range(byte_range, &value);
        let start = selection.start;
        let end = start + value.chars().count();
        self.last_yank_range = Some(start..end);
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(end))));
        state.clone().store(ui.ctx(), editor_id);
        true
    }

    fn yank_pop(
        &mut self,
        text: &mut String,
        state: &mut TextEditState,
        ui: &egui::Ui,
        editor_id: egui::Id,
    ) -> bool {
        if !self.last_action_was_yank || self.kill_ring.len() <= 1 {
            return true;
        }
        let Some(range) = self.last_yank_range.clone() else {
            return true;
        };
        let Some(previous) = self.kill_ring.front() else {
            return true;
        };
        let char_count = text.chars().count();
        if range.end > char_count
            || &text[char_range_to_byte_range(text, range.clone())] != previous.as_str()
        {
            self.last_action_was_yank = false;
            self.last_yank_range = None;
            return true;
        }

        if let Some(previous) = self.kill_ring.pop_front() {
            self.kill_ring.push_back(previous);
        }
        let Some(value) = self.kill_ring.front().cloned() else {
            return true;
        };
        let byte_range = char_range_to_byte_range(text, range.clone());
        text.replace_range(byte_range, &value);
        let end = range.start + value.chars().count();
        self.last_yank_range = Some(range.start..end);
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(end))));
        state.clone().store(ui.ctx(), editor_id);
        true
    }

    fn push_kill(&mut self, value: &str, direction: KillDirection) -> bool {
        if value.is_empty() || value.len() > MAX_KILL_ENTRY_BYTES {
            self.last_action_was_kill = false;
            self.last_action_was_yank = false;
            self.last_yank_range = None;
            return false;
        }
        if self.last_action_was_kill {
            if let Some(front) = self
                .kill_ring
                .front_mut()
                .filter(|front| front.len().saturating_add(value.len()) <= MAX_KILL_ENTRY_BYTES)
            {
                match direction {
                    KillDirection::Backward => front.insert_str(0, value),
                    KillDirection::Forward => front.push_str(value),
                }
                self.kill_ring_bytes = self.kill_ring.iter().map(String::len).sum();
                self.trim_kill_ring();
                return true;
            }
        }
        if self.kill_ring.front().is_some_and(|front| front == value) {
            self.last_action_was_kill = true;
            return true;
        }
        self.kill_ring.push_front(value.to_owned());
        self.kill_ring_bytes = self.kill_ring_bytes.saturating_add(value.len());
        self.trim_kill_ring();
        true
    }

    fn trim_kill_ring(&mut self) {
        while self.kill_ring.len() > MAX_KILL_RING_ENTRIES
            || self.kill_ring_bytes > MAX_KILL_RING_BYTES
        {
            let Some(removed) = self.kill_ring.pop_back() else {
                break;
            };
            self.kill_ring_bytes = self.kill_ring_bytes.saturating_sub(removed.len());
        }
    }
}

#[derive(Clone, Copy)]
enum LineMode {
    ToStart,
    ToEnd,
    PreviousWord,
    NextWord,
    Yank,
    YankPop,
}

fn is_kill_shortcut(key: egui::Key, modifiers: egui::Modifiers) -> bool {
    (modifiers.matches_exact(egui::Modifiers::CTRL)
        && matches!(key, egui::Key::K | egui::Key::U | egui::Key::W))
        || (modifiers.matches_exact(egui::Modifiers::ALT)
            && matches!(key, egui::Key::Backspace | egui::Key::D | egui::Key::Delete))
}

fn consume_exact_key(
    input: &mut egui::InputState,
    key: egui::Key,
    expected_modifiers: egui::Modifiers,
) -> bool {
    let mut matched = false;
    let mut skip_associated_text = false;
    input.events.retain(|event| {
        if skip_associated_text {
            skip_associated_text = false;
            if matches!(event, egui::Event::Text(_)) {
                return false;
            }
        }
        let is_match = matches!(
            event,
            egui::Event::Key {
                key: event_key,
                modifiers,
                pressed: true,
                ..
            } if *event_key == key && modifiers.matches_exact(expected_modifiers)
        );
        if is_match {
            matched = true;
            skip_associated_text =
                expected_modifiers.alt && matches!(key, egui::Key::D | egui::Key::Y);
        }
        !is_match
    });
    matched
}

fn line_start(text: &str, cursor: usize) -> usize {
    let byte_cursor = char_index_to_byte(text, cursor);
    text[..byte_cursor]
        .rfind('\n')
        .map(|index| text[..index].chars().count() + 1)
        .unwrap_or(0)
}

fn line_end(text: &str, cursor: usize) -> usize {
    let chars = text.chars().collect::<Vec<_>>();
    (cursor..chars.len())
        .find(|index| chars[*index] == '\n')
        .unwrap_or(chars.len())
}

fn previous_word_start(text: &str, cursor: usize) -> usize {
    let chars = text.chars().collect::<Vec<_>>();
    let cursor = cursor.min(chars.len());
    let line_start = chars[..cursor]
        .iter()
        .rposition(|character| *character == '\n')
        .map(|index| index + 1)
        .unwrap_or(0);
    if cursor == line_start {
        return line_start;
    }
    let mut index = cursor - 1;
    while index > line_start && (chars[index].is_whitespace() || is_word_boundary(chars[index])) {
        index -= 1;
    }
    while index > line_start && !is_word_boundary(chars[index - 1]) {
        index -= 1;
    }
    index
}

fn next_word_end(text: &str, cursor: usize) -> usize {
    let chars = text.chars().collect::<Vec<_>>();
    let cursor = cursor.min(chars.len());
    let line_end = (cursor..chars.len())
        .find(|index| chars[*index] == '\n')
        .unwrap_or(chars.len());
    let mut index = cursor;
    while index < line_end && (chars[index].is_whitespace() || is_word_boundary(chars[index])) {
        index += 1;
    }
    while index < line_end && !is_word_boundary(chars[index]) {
        index += 1;
    }
    index
}

fn is_word_boundary(character: char) -> bool {
    matches!(
        character,
        ' ' | '\t'
            | '\n'
            | '\r'
            | '-'
            | '_'
            | '.'
            | '/'
            | ':'
            | '\\'
            | '('
            | ')'
            | '['
            | ']'
            | '{'
            | '}'
            | '<'
            | '>'
            | '='
            | '+'
            | '*'
            | '&'
            | '|'
            | '!'
            | '@'
            | '#'
            | '$'
            | '%'
            | '^'
            | '~'
            | '`'
            | ','
            | ';'
            | '"'
            | '\''
    )
}

fn char_index_to_byte(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map(|(byte, _)| byte)
        .unwrap_or(text.len())
}

fn char_range_to_byte_range(text: &str, range: Range<usize>) -> Range<usize> {
    char_index_to_byte(text, range.start)..char_index_to_byte(text, range.end)
}
