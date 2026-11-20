use eframe::egui::{self, Key, KeyboardShortcut, Modifiers};
use serde_json::Value;

use super::model_cycle_direction::ModelCycleDirection;

#[derive(Clone, Debug)]
pub(super) struct ChatKeyBindings {
    model_select: Vec<KeyboardShortcut>,
    model_forward: Vec<KeyboardShortcut>,
    model_backward: Vec<KeyboardShortcut>,
    thinking_cycle: Vec<KeyboardShortcut>,
    thinking_toggle: Vec<KeyboardShortcut>,
    clipboard_paste_image: Vec<KeyboardShortcut>,
    external_editor: Vec<KeyboardShortcut>,
    message_follow_up: Vec<KeyboardShortcut>,
    message_dequeue: Vec<KeyboardShortcut>,
    message_copy: Vec<KeyboardShortcut>,
    tool_outputs_expand: Vec<KeyboardShortcut>,
}

impl ChatKeyBindings {
    pub(super) fn load() -> Self {
        let mut bindings = Self::default();
        let Ok(settings) = app_agent::cli::settings::load_settings() else {
            return bindings;
        };
        let Some(overrides) = settings.keybindings else {
            return bindings;
        };

        bindings.model_select =
            apply_override(overrides.get("app.model.select"), bindings.model_select);
        bindings.model_forward = apply_override(
            overrides.get("app.model.cycleForward"),
            bindings.model_forward,
        );
        bindings.model_backward = apply_override(
            overrides.get("app.model.cycleBackward"),
            bindings.model_backward,
        );
        bindings.thinking_cycle =
            apply_override(overrides.get("app.thinking.cycle"), bindings.thinking_cycle);
        bindings.thinking_toggle = apply_override(
            overrides.get("app.thinking.toggle"),
            bindings.thinking_toggle,
        );
        bindings.clipboard_paste_image = apply_override(
            overrides.get("app.clipboard.pasteImage"),
            bindings.clipboard_paste_image,
        );
        bindings.external_editor = apply_override(
            overrides.get("app.editor.external"),
            bindings.external_editor,
        );
        bindings.message_follow_up = apply_override(
            overrides.get("app.message.followUp"),
            bindings.message_follow_up,
        );
        bindings.message_dequeue = apply_override(
            overrides.get("app.message.dequeue"),
            bindings.message_dequeue,
        );
        bindings.message_copy =
            apply_override(overrides.get("app.message.copy"), bindings.message_copy);
        bindings.tool_outputs_expand = apply_override(
            overrides.get("app.tools.expand"),
            bindings.tool_outputs_expand,
        );
        bindings
    }

    pub(super) fn consume_select(&self, input: &mut egui::InputState) -> bool {
        consume_shortcuts(input, &self.model_select)
    }

    pub(super) fn consume_model_cycle(
        &self,
        input: &mut egui::InputState,
    ) -> Option<ModelCycleDirection> {
        if consume_shortcuts(input, &self.model_backward) {
            Some(ModelCycleDirection::Backward)
        } else if consume_shortcuts(input, &self.model_forward) {
            Some(ModelCycleDirection::Forward)
        } else {
            None
        }
    }

    pub(super) fn model_forward_label(&self) -> Option<String> {
        format_shortcuts(&self.model_forward)
    }

    pub(super) fn model_select_label(&self) -> Option<String> {
        format_shortcuts(&self.model_select)
    }

    pub(super) fn model_backward_label(&self) -> Option<String> {
        format_shortcuts(&self.model_backward)
    }

    pub(super) fn consume_thinking_cycle(&self, input: &mut egui::InputState) -> bool {
        consume_shortcuts(input, &self.thinking_cycle)
    }

    pub(super) fn thinking_cycle_label(&self) -> Option<String> {
        format_shortcuts(&self.thinking_cycle)
    }

    pub(super) fn consume_thinking_toggle(&self, input: &mut egui::InputState) -> bool {
        consume_shortcuts(input, &self.thinking_toggle)
    }

    pub(super) fn thinking_toggle_label(&self) -> Option<String> {
        format_shortcuts(&self.thinking_toggle)
    }

    pub(super) fn consume_clipboard_paste_image(&self, input: &mut egui::InputState) -> bool {
        consume_shortcuts(input, &self.clipboard_paste_image)
    }

    pub(super) fn clipboard_paste_image_label(&self) -> Option<String> {
        format_shortcuts(&self.clipboard_paste_image)
    }

    pub(super) fn consume_external_editor(&self, input: &mut egui::InputState) -> bool {
        consume_shortcuts(input, &self.external_editor)
    }

    pub(super) fn external_editor_label(&self) -> Option<String> {
        format_shortcuts(&self.external_editor)
    }

    pub(super) fn consume_message_follow_up(&self, input: &mut egui::InputState) -> bool {
        consume_shortcuts(input, &self.message_follow_up)
    }

    pub(super) fn message_follow_up_label(&self) -> Option<String> {
        format_shortcuts(&self.message_follow_up)
    }

    pub(super) fn consume_message_dequeue(&self, input: &mut egui::InputState) -> bool {
        consume_shortcuts(input, &self.message_dequeue)
    }

    pub(super) fn message_dequeue_label(&self) -> Option<String> {
        format_shortcuts(&self.message_dequeue)
    }

    pub(super) fn consume_message_copy(&self, input: &mut egui::InputState) -> bool {
        consume_shortcuts(input, &self.message_copy)
    }

    pub(super) fn matches_message_copy(&self, input: &egui::InputState) -> bool {
        shortcuts_match(input, &self.message_copy)
    }

    pub(super) fn matches_other_shortcut(&self, input: &egui::InputState) -> bool {
        [
            &self.model_select,
            &self.model_forward,
            &self.model_backward,
            &self.thinking_cycle,
            &self.thinking_toggle,
            &self.clipboard_paste_image,
            &self.external_editor,
            &self.message_follow_up,
            &self.message_dequeue,
            &self.tool_outputs_expand,
        ]
        .iter()
        .any(|shortcuts| shortcuts_match(input, shortcuts))
    }

    pub(super) fn message_copy_label(&self) -> Option<String> {
        format_shortcuts(&self.message_copy)
    }

    pub(super) fn consume_tool_outputs_expand(&self, input: &mut egui::InputState) -> bool {
        consume_shortcuts(input, &self.tool_outputs_expand)
    }

    pub(super) fn tool_outputs_expand_label(&self) -> Option<String> {
        format_shortcuts(&self.tool_outputs_expand)
    }

    pub(super) fn consume_paste_event(&self, input: &mut egui::InputState) -> Option<String> {
        let mut pasted_text = None;
        input.events.retain(|event| match event {
            egui::Event::Paste(text) if pasted_text.is_none() => {
                pasted_text = Some(text.clone());
                false
            }
            _ => true,
        });
        pasted_text
    }
}

impl Default for ChatKeyBindings {
    fn default() -> Self {
        let forward = KeyboardShortcut::new(Modifiers::CTRL, Key::P);
        let backward = if cfg!(windows) {
            KeyboardShortcut::new(Modifiers::ALT, Key::P)
        } else {
            KeyboardShortcut::new(Modifiers::CTRL | Modifiers::SHIFT, Key::P)
        };
        Self {
            model_select: vec![KeyboardShortcut::new(Modifiers::CTRL, Key::L)],
            model_forward: vec![forward],
            model_backward: vec![backward],
            thinking_cycle: vec![KeyboardShortcut::new(Modifiers::SHIFT, Key::Tab)],
            thinking_toggle: vec![KeyboardShortcut::new(Modifiers::CTRL, Key::T)],
            clipboard_paste_image: if cfg!(windows) {
                vec![
                    KeyboardShortcut::new(Modifiers::CTRL, Key::V),
                    KeyboardShortcut::new(Modifiers::ALT, Key::V),
                ]
            } else {
                vec![KeyboardShortcut::new(Modifiers::CTRL, Key::V)]
            },
            external_editor: vec![KeyboardShortcut::new(Modifiers::CTRL, Key::G)],
            message_follow_up: if cfg!(windows) {
                vec![
                    KeyboardShortcut::new(Modifiers::CTRL, Key::Q),
                    KeyboardShortcut::new(Modifiers::ALT, Key::Enter),
                ]
            } else {
                vec![KeyboardShortcut::new(Modifiers::ALT, Key::Enter)]
            },
            message_dequeue: if cfg!(windows) {
                vec![KeyboardShortcut::new(Modifiers::ALT, Key::Q)]
            } else {
                vec![KeyboardShortcut::new(Modifiers::ALT, Key::ArrowUp)]
            },
            message_copy: vec![KeyboardShortcut::new(Modifiers::CTRL, Key::X)],
            tool_outputs_expand: vec![KeyboardShortcut::new(Modifiers::CTRL, Key::O)],
        }
    }
}

fn apply_override(value: Option<&Value>, defaults: Vec<KeyboardShortcut>) -> Vec<KeyboardShortcut> {
    let Some(value) = value else {
        return defaults;
    };
    match value {
        Value::Null => Vec::new(),
        Value::String(value) => parse_shortcut(value)
            .map(|shortcut| vec![shortcut])
            .unwrap_or(defaults),
        Value::Array(values) => {
            if values.is_empty() {
                return Vec::new();
            }
            let configured: Vec<_> = values.iter().filter_map(Value::as_str).collect();
            let shortcuts: Vec<_> = configured
                .iter()
                .filter_map(|value| parse_shortcut(value))
                .collect();
            if !shortcuts.is_empty() {
                shortcuts
            } else {
                defaults
            }
        }
        _ => defaults,
    }
}

fn parse_shortcut(value: &str) -> Option<KeyboardShortcut> {
    let mut modifiers = Modifiers::default();
    let mut key_name = None;
    let normalized = value.trim().to_ascii_lowercase();
    for part in normalized.split('+') {
        match part {
            "ctrl" | "control" => modifiers |= Modifiers::CTRL,
            "shift" => modifiers |= Modifiers::SHIFT,
            "alt" | "option" => modifiers |= Modifiers::ALT,
            "super" | "cmd" | "command" | "meta" => {
                if !cfg!(target_os = "macos") {
                    return None;
                }
                modifiers |= Modifiers::MAC_CMD;
                modifiers.command = true;
            }
            part if !part.is_empty() => key_name = Some(part),
            _ => {}
        }
    }

    let key_name = key_name?;
    let (logical_key, implied_shift) = parse_key(key_name)?;
    modifiers.shift |= implied_shift;
    Some(KeyboardShortcut::new(modifiers, logical_key))
}

fn parse_key(key_name: &str) -> Option<(Key, bool)> {
    let key = match key_name {
        "esc" | "escape" => Key::Escape,
        "enter" | "return" => Key::Enter,
        "tab" => Key::Tab,
        "backspace" | "back" => Key::Backspace,
        "delete" | "del" => Key::Delete,
        "up" | "arrowup" => Key::ArrowUp,
        "down" | "arrowdown" => Key::ArrowDown,
        "left" | "arrowleft" => Key::ArrowLeft,
        "right" | "arrowright" => Key::ArrowRight,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" | "page-up" => Key::PageUp,
        "pagedown" | "page-down" => Key::PageDown,
        "space" => Key::Space,
        "f1" => Key::F1,
        "f2" => Key::F2,
        "f3" => Key::F3,
        "f4" => Key::F4,
        "f5" => Key::F5,
        "f6" => Key::F6,
        "f7" => Key::F7,
        "f8" => Key::F8,
        "f9" => Key::F9,
        "f10" => Key::F10,
        "f11" => Key::F11,
        "f12" => Key::F12,
        _ => return parse_single_character(key_name),
    };
    Some((key, false))
}

fn parse_single_character(key_name: &str) -> Option<(Key, bool)> {
    let mut characters = key_name.chars();
    let character = characters.next()?;
    if characters.next().is_some() {
        return None;
    }
    let mapped = match character {
        'a' => (Key::A, false),
        'b' => (Key::B, false),
        'c' => (Key::C, false),
        'd' => (Key::D, false),
        'e' => (Key::E, false),
        'f' => (Key::F, false),
        'g' => (Key::G, false),
        'h' => (Key::H, false),
        'i' => (Key::I, false),
        'j' => (Key::J, false),
        'k' => (Key::K, false),
        'l' => (Key::L, false),
        'm' => (Key::M, false),
        'n' => (Key::N, false),
        'o' => (Key::O, false),
        'p' => (Key::P, false),
        'q' => (Key::Q, false),
        'r' => (Key::R, false),
        's' => (Key::S, false),
        't' => (Key::T, false),
        'u' => (Key::U, false),
        'v' => (Key::V, false),
        'w' => (Key::W, false),
        'x' => (Key::X, false),
        'y' => (Key::Y, false),
        'z' => (Key::Z, false),
        '0' => (Key::Num0, false),
        '1' => (Key::Num1, false),
        '2' => (Key::Num2, false),
        '3' => (Key::Num3, false),
        '4' => (Key::Num4, false),
        '5' => (Key::Num5, false),
        '6' => (Key::Num6, false),
        '7' => (Key::Num7, false),
        '8' => (Key::Num8, false),
        '9' => (Key::Num9, false),
        ':' => (Key::Colon, true),
        ',' => (Key::Comma, false),
        '<' => (Key::Comma, true),
        '\\' => (Key::Backslash, false),
        '/' => (Key::Slash, false),
        '|' => (Key::Pipe, true),
        '?' => (Key::Questionmark, true),
        '!' => (Key::Exclamationmark, true),
        '[' => (Key::OpenBracket, false),
        ']' => (Key::CloseBracket, false),
        '{' => (Key::OpenCurlyBracket, true),
        '}' => (Key::CloseCurlyBracket, true),
        '`' => (Key::Backtick, false),
        '~' => (Key::Backtick, true),
        '-' => (Key::Minus, false),
        '_' => (Key::Minus, true),
        '.' => (Key::Period, false),
        '>' => (Key::Period, true),
        '=' => (Key::Equals, false),
        ';' => (Key::Semicolon, false),
        '\'' => (Key::Quote, false),
        '"' => (Key::Quote, true),
        '@' => (Key::Num2, true),
        '#' => (Key::Num3, true),
        '$' => (Key::Num4, true),
        '%' => (Key::Num5, true),
        '^' => (Key::Num6, true),
        '&' => (Key::Num7, true),
        '*' => (Key::Num8, true),
        '(' => (Key::Num9, true),
        ')' => (Key::Num0, true),
        _ => return None,
    };
    Some(mapped)
}

fn consume_shortcuts(input: &mut egui::InputState, shortcuts: &[KeyboardShortcut]) -> bool {
    for shortcut in shortcuts {
        let mut matched = false;
        input.events.retain(|event| {
            let is_match = matches!(
                event,
                egui::Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    ..
                } if *key == shortcut.logical_key
                    && modifiers.matches_exact(shortcut.modifiers)
            );
            matched |= is_match;
            !is_match
        });
        if matched {
            return true;
        }
    }
    false
}

fn shortcuts_match(input: &egui::InputState, shortcuts: &[KeyboardShortcut]) -> bool {
    shortcuts.iter().any(|shortcut| {
        input.events.iter().any(|event| {
            matches!(
                event,
                egui::Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    ..
                } if *key == shortcut.logical_key
                    && modifiers.matches_exact(shortcut.modifiers)
            )
        })
    })
}

fn format_shortcuts(shortcuts: &[KeyboardShortcut]) -> Option<String> {
    if shortcuts.is_empty() {
        return None;
    }
    Some(
        shortcuts
            .iter()
            .map(format_shortcut)
            .collect::<Vec<_>>()
            .join(" / "),
    )
}

fn format_shortcut(shortcut: &KeyboardShortcut) -> String {
    let mut parts = Vec::new();
    if shortcut.modifiers.ctrl {
        parts.push("Ctrl".to_owned());
    }
    if shortcut.modifiers.alt {
        parts.push("Alt".to_owned());
    }
    if shortcut.modifiers.shift {
        parts.push("Shift".to_owned());
    }
    if shortcut.modifiers.mac_cmd {
        parts.push("Cmd".to_owned());
    }
    parts.push(key_label(shortcut.logical_key));
    parts.join("+")
}

fn key_label(key: Key) -> String {
    match key {
        Key::Escape => "Esc".to_owned(),
        Key::ArrowUp => "Up".to_owned(),
        Key::ArrowDown => "Down".to_owned(),
        Key::ArrowLeft => "Left".to_owned(),
        Key::ArrowRight => "Right".to_owned(),
        Key::Num0 => "0".to_owned(),
        Key::Num1 => "1".to_owned(),
        Key::Num2 => "2".to_owned(),
        Key::Num3 => "3".to_owned(),
        Key::Num4 => "4".to_owned(),
        Key::Num5 => "5".to_owned(),
        Key::Num6 => "6".to_owned(),
        Key::Num7 => "7".to_owned(),
        Key::Num8 => "8".to_owned(),
        Key::Num9 => "9".to_owned(),
        Key::Colon => ":".to_owned(),
        Key::Comma => ",".to_owned(),
        Key::Backslash => "\\".to_owned(),
        Key::Slash => "/".to_owned(),
        Key::Pipe => "|".to_owned(),
        Key::Questionmark => "?".to_owned(),
        Key::Exclamationmark => "!".to_owned(),
        Key::OpenBracket => "[".to_owned(),
        Key::CloseBracket => "]".to_owned(),
        Key::OpenCurlyBracket => "{".to_owned(),
        Key::CloseCurlyBracket => "}".to_owned(),
        Key::Backtick => "`".to_owned(),
        Key::Minus => "-".to_owned(),
        Key::Period => ".".to_owned(),
        Key::Plus => "+".to_owned(),
        Key::Equals => "=".to_owned(),
        Key::Semicolon => ";".to_owned(),
        Key::Quote => "'".to_owned(),
        other => format!("{other:?}"),
    }
}
