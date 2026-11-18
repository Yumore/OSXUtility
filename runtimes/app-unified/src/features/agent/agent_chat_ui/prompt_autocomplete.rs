use crate::language::{self, Language};
use eframe::egui::{self, text::CCursor, text::CCursorRange, widgets::text_edit::TextEditState};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

const MAX_WORKSPACE_ENTRIES: usize = 10_000;
const MAX_WORKSPACE_DIRECTORIES: usize = 2_048;
const MAX_WORKSPACE_DEPTH: usize = 64;
const MAX_SUGGESTIONS: usize = 50;
const MAX_DISPLAY_CHARS: usize = 96;

#[derive(Clone, Debug, Eq, PartialEq)]
struct QueryKey {
    source_text: String,
    cursor_byte: usize,
    workspace_root: PathBuf,
}

#[derive(Clone)]
struct QueryRequest {
    key: QueryKey,
    generation: u64,
    replace_start: usize,
    partial_path: String,
    quoted_prefix: bool,
}

#[derive(Clone, Debug)]
struct Suggestion {
    insertion: String,
    label: String,
    description: String,
    is_directory: bool,
    insert_space: bool,
    quoted_prefix: bool,
}

struct QueryResponse {
    generation: u64,
    key: QueryKey,
    replace_start: usize,
    items: Vec<Suggestion>,
}

#[derive(Default)]
pub(super) struct PromptAutocomplete {
    workspace_input: Option<PathBuf>,
    workspace_root: Option<PathBuf>,
    current_key: Option<QueryKey>,
    pending_request: Option<QueryRequest>,
    generation: u64,
    generation_signal: Arc<AtomicU64>,
    receiver: Option<Receiver<QueryResponse>>,
    worker_running: bool,
    retry_after: Option<std::time::Instant>,
    suggestions: Vec<Suggestion>,
    replace_start: usize,
    source_text: String,
    source_cursor_byte: usize,
    selected: usize,
}

impl PromptAutocomplete {
    pub(super) fn update(
        &mut self,
        ui: &egui::Ui,
        editor_id: egui::Id,
        text: &str,
        workspace: Option<&Path>,
        workspace_is_trusted: bool,
    ) {
        self.poll(ui.ctx());
        let workspace = workspace.filter(|_| workspace_is_trusted);
        let workspace_input = workspace.map(Path::to_path_buf);
        if self.workspace_input != workspace_input {
            self.workspace_input = workspace_input.clone();
            self.workspace_root = workspace_input.and_then(|path| path.canonicalize().ok());
            self.invalidate_query();
        }

        if !ui.memory(|memory| memory.has_focus(editor_id)) {
            self.clear_query();
            self.poll(ui.ctx());
            return;
        }
        let Some(workspace_root) = self.workspace_root.clone() else {
            self.clear_query();
            self.poll(ui.ctx());
            return;
        };
        let Some(state) = TextEditState::load(ui.ctx(), editor_id) else {
            self.clear_query();
            self.poll(ui.ctx());
            return;
        };
        let char_count = text.chars().count();
        let Some(range) = state.cursor.char_range() else {
            self.clear_query();
            self.poll(ui.ctx());
            return;
        };
        let [start, end] = range.sorted_cursors();
        if start.index != end.index {
            self.clear_query();
            self.poll(ui.ctx());
            return;
        }
        let cursor_byte = char_index_to_byte(text, end.index.min(char_count));
        let Some((replace_start, partial_path, quoted_prefix)) =
            parse_at_path_query(text, cursor_byte)
        else {
            self.clear_query();
            self.poll(ui.ctx());
            return;
        };
        let key = QueryKey {
            source_text: text.to_owned(),
            cursor_byte,
            workspace_root,
        };
        if self.current_key.as_ref() != Some(&key) {
            self.generation = self.generation.wrapping_add(1);
            self.generation_signal
                .store(self.generation, AtomicOrdering::Release);
            self.current_key = Some(key.clone());
            self.suggestions.clear();
            self.selected = 0;
            self.retry_after = None;
            self.pending_request = Some(QueryRequest {
                key,
                generation: self.generation,
                replace_start,
                partial_path,
                quoted_prefix,
            });
        }
        self.start_pending_request();
        self.poll(ui.ctx());
    }

    pub(super) fn handle_shortcuts(
        &mut self,
        ui: &egui::Ui,
        editor_id: egui::Id,
        text: &mut String,
    ) -> bool {
        if !ui.memory(|memory| memory.has_focus(editor_id)) || self.suggestions.is_empty() {
            return false;
        }
        if self
            .current_key
            .as_ref()
            .map_or(true, |key| key.source_text != *text)
        {
            self.clear_query();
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
        if self.current_key.is_some() && (self.worker_running || self.pending_request.is_some()) {
            ui.small(language::text(
                language,
                "agent_chat_autocomplete_searching",
            ));
        }
        if self.suggestions.is_empty() {
            return;
        }
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(language::text(
                        language,
                        "agent_chat_autocomplete_heading",
                    ))
                    .strong(),
                );
                ui.weak(language::text(language, "agent_chat_autocomplete_hint"));
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .id_salt("agent_chat_file_autocomplete")
                .max_height(144.0)
                .show(ui, |ui| {
                    for (index, suggestion) in self.suggestions.iter().enumerate() {
                        let selected = index == self.selected;
                        let label = truncate_display(&suggestion.label);
                        let description = truncate_display(&suggestion.description);
                        let row = ui.horizontal(|ui| {
                            ui.label(if suggestion.is_directory { "▸" } else { "·" });
                            ui.label(if selected {
                                egui::RichText::new(label).strong()
                            } else {
                                egui::RichText::new(label)
                            });
                            ui.weak(description);
                        });
                        if selected && !ui.is_rect_visible(row.response.rect) {
                            ui.scroll_to_rect(row.response.rect, Some(egui::Align::Center));
                        }
                    }
                });
        });
    }

    fn poll(&mut self, context: &egui::Context) {
        let received = self.receiver.as_ref().map(Receiver::try_recv);
        match received {
            Some(Ok(response)) => {
                self.receiver = None;
                self.worker_running = false;
                if response.generation == self.generation
                    && self.current_key.as_ref() == Some(&response.key)
                {
                    self.source_text = response.key.source_text;
                    self.source_cursor_byte = response.key.cursor_byte;
                    self.replace_start = response.replace_start;
                    self.suggestions = response.items;
                    self.selected = self.selected.min(self.suggestions.len().saturating_sub(1));
                }
                self.start_pending_request();
                context.request_repaint();
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.receiver = None;
                self.worker_running = false;
                self.start_pending_request();
                context.request_repaint();
            }
            Some(Err(TryRecvError::Empty)) | None => {}
        }
        if self.worker_running || self.pending_request.is_some() {
            context.request_repaint_after(Duration::from_millis(75));
        }
    }

    fn start_pending_request(&mut self) {
        if self.worker_running {
            return;
        }
        if self
            .retry_after
            .is_some_and(|deadline| std::time::Instant::now() < deadline)
        {
            return;
        }
        let Some(request) = self.pending_request.take() else {
            return;
        };
        let worker_request = request.clone();
        let generation_signal = Arc::clone(&self.generation_signal);
        let (sender, receiver) = mpsc::channel();
        let worker_generation = request.generation;
        let result = std::thread::Builder::new()
            .name("pi-chat-file-autocomplete".to_owned())
            .spawn(move || {
                let items = scan_workspace_directory(&worker_request, &generation_signal);
                let _ = sender.send(QueryResponse {
                    generation: worker_generation,
                    key: worker_request.key,
                    replace_start: worker_request.replace_start,
                    items,
                });
            });
        match result {
            Ok(_) => {
                self.receiver = Some(receiver);
                self.worker_running = true;
                self.retry_after = None;
            }
            Err(_) => {
                self.pending_request = Some(request);
                self.retry_after = Some(std::time::Instant::now() + Duration::from_millis(500));
            }
        }
    }

    fn accept_selected(&mut self, ui: &egui::Ui, editor_id: egui::Id, text: &mut String) {
        if self.source_text != *text
            || self.source_cursor_byte > text.len()
            || !text.is_char_boundary(self.source_cursor_byte)
            || self.replace_start > self.source_cursor_byte
            || !text.is_char_boundary(self.replace_start)
        {
            self.clear_query();
            return;
        }
        let Some(suggestion) = self.suggestions.get(self.selected) else {
            return;
        };
        let insertion = suggestion.insertion.clone();
        text.replace_range(self.replace_start..self.source_cursor_byte, &insertion);
        let mut cursor_byte = self.replace_start.saturating_add(insertion.len());
        if suggestion.quoted_prefix {
            let has_closing_quote = text[cursor_byte..].starts_with('"');
            if !has_closing_quote {
                text.insert(cursor_byte, '"');
            }
            if !suggestion.is_directory {
                cursor_byte = cursor_byte.saturating_add(1);
                if suggestion.insert_space {
                    text.insert(cursor_byte, ' ');
                    cursor_byte = cursor_byte.saturating_add(1);
                }
            }
        } else if suggestion.is_directory && insertion.starts_with('"') && insertion.ends_with('"')
        {
            cursor_byte = cursor_byte.saturating_sub(1);
        } else if suggestion.insert_space {
            text.insert(cursor_byte, ' ');
            cursor_byte = cursor_byte.saturating_add(1);
        }
        let cursor_char = text[..cursor_byte].chars().count();
        let mut state = TextEditState::load(ui.ctx(), editor_id).unwrap_or_default();
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(cursor_char))));
        state.clone().store(ui.ctx(), editor_id);
        self.clear_query();
    }

    fn clear_query(&mut self) {
        if self.current_key.is_some()
            || self.pending_request.is_some()
            || !self.suggestions.is_empty()
        {
            self.invalidate_query();
        }
    }

    fn invalidate_query(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.generation_signal
            .store(self.generation, AtomicOrdering::Release);
        self.current_key = None;
        self.pending_request = None;
        self.suggestions.clear();
        self.selected = 0;
        self.source_text.clear();
        self.source_cursor_byte = 0;
        self.retry_after = None;
    }
}

enum AutocompleteAction {
    Previous,
    Next,
    Accept,
}

fn parse_at_path_query(input: &str, cursor_byte: usize) -> Option<(usize, String, bool)> {
    if cursor_byte > input.len() || !input.is_char_boundary(cursor_byte) {
        return None;
    }
    let before_cursor = &input[..cursor_byte];
    let mut token_start = 0;
    let mut inside_quotes = false;
    for (index, character) in before_cursor.char_indices() {
        if character == '"' {
            inside_quotes = !inside_quotes;
            continue;
        }
        if !inside_quotes
            && (character.is_whitespace()
                || matches!(
                    character,
                    '\'' | '='
                        | ','
                        | '，'
                        | '．'
                        | '：'
                        | '；'
                        | '！'
                        | '？'
                        | '（'
                        | '）'
                        | '［'
                        | '］'
                        | '｛'
                        | '｝'
                        | '“'
                        | '”'
                        | '‘'
                        | '’'
                        | '…'
                        | '—'
                ))
        {
            token_start = index + character.len_utf8();
        }
    }
    let token = &before_cursor[token_start..];
    let (partial_path, replace_start, quoted_prefix) = if let Some(path) = token.strip_prefix("@\"")
    {
        (path, token_start + 2, true)
    } else if let Some(path) = token.strip_prefix('@') {
        (path, token_start + 1, false)
    } else {
        return None;
    };
    if matches!(partial_path.chars().next(), Some('/' | '\\' | '~'))
        || partial_path
            .chars()
            .any(|character| matches!(character, '"' | '\'' | ':' | '\0') || character.is_control())
    {
        return None;
    }
    let normalized = partial_path.replace('\\', "/");
    if normalized.len() > 4_096
        || normalized.split('/').count() > 64
        || normalized
            .split('/')
            .any(|component| component == ".." || component == ".")
        || normalized.contains("//")
    {
        return None;
    }
    Some((replace_start, normalized, quoted_prefix))
}

fn scan_workspace_directory(
    request: &QueryRequest,
    generation_signal: &AtomicU64,
) -> Vec<Suggestion> {
    let normalized = request.partial_path.as_str();
    let (scope_path, query) = normalized
        .rsplit_once('/')
        .map_or(("", normalized), |(scope, query)| (scope, query));
    let scope_components = scope_path
        .split('/')
        .filter(|component| !component.is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let root = &request.key.workspace_root;
    let query = query.to_lowercase();
    let mut directories = VecDeque::from([Vec::<String>::new()]);
    let mut inspected = 0usize;
    let mut opened_directories = 0usize;
    let mut ranked = Vec::new();
    while let Some(components) = directories.pop_front() {
        if generation_signal.load(AtomicOrdering::Acquire) != request.generation {
            return Vec::new();
        }
        if opened_directories >= MAX_WORKSPACE_DIRECTORIES {
            break;
        }
        opened_directories = opened_directories.saturating_add(1);
        let full_components = scope_components
            .iter()
            .map(String::as_str)
            .chain(components.iter().map(String::as_str))
            .collect::<Vec<_>>();
        let Some(directory) =
            checked_workspace_directory(root, &full_components, request, generation_signal)
        else {
            continue;
        };
        let Ok(read_dir) = std::fs::read_dir(directory) else {
            continue;
        };
        for entry in read_dir {
            if generation_signal.load(AtomicOrdering::Acquire) != request.generation {
                return Vec::new();
            }
            if inspected >= MAX_WORKSPACE_ENTRIES {
                break;
            }
            inspected = inspected.saturating_add(1);
            let Ok(entry) = entry else {
                continue;
            };
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() || (!file_type.is_file() && !file_type.is_dir()) {
                continue;
            }
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if is_hidden_or_sensitive(&name) || !is_safe_completion_name(&name) {
                continue;
            }
            let mut scope_relative_components = components.clone();
            scope_relative_components.push(name.clone());
            let scope_relative_path = scope_relative_components.join("/");
            let mut workspace_components = scope_components.clone();
            workspace_components.extend(scope_relative_components.iter().cloned());
            let workspace_relative_path = workspace_components.join("/");
            let is_directory = file_type.is_dir();
            if is_directory
                && workspace_components.len() < MAX_WORKSPACE_DEPTH
                && opened_directories.saturating_add(directories.len()) < MAX_WORKSPACE_DIRECTORIES
            {
                directories.push_back(scope_relative_components);
            }
            let score = score_workspace_path(&scope_relative_path, &name, &query, is_directory);
            let Some(score) = score else {
                continue;
            };
            ranked.push((
                score,
                path_depth(&scope_relative_path),
                scope_relative_path.len(),
                scope_relative_path,
                make_suggestion(
                    workspace_relative_path,
                    name,
                    is_directory,
                    request.quoted_prefix,
                ),
            ));
        }
        if inspected >= MAX_WORKSPACE_ENTRIES {
            break;
        }
    }
    ranked.sort_by(
        |(left_score, left_depth, left_len, left_path, _),
         (right_score, right_depth, right_len, right_path, _)| {
            right_score
                .cmp(left_score)
                .then_with(|| left_depth.cmp(right_depth))
                .then_with(|| left_len.cmp(right_len))
                .then_with(|| left_path.cmp(right_path))
        },
    );
    ranked
        .into_iter()
        .take(MAX_SUGGESTIONS)
        .map(|(_, _, _, _, suggestion)| suggestion)
        .collect()
}

fn score_workspace_path(path: &str, name: &str, query: &str, is_directory: bool) -> Option<i32> {
    let lower_path = path.to_lowercase();
    let lower_name = name.to_lowercase();
    let score = if query.is_empty() {
        1
    } else if lower_name == query {
        100
    } else if lower_name.starts_with(query) {
        80
    } else if lower_name.contains(query) {
        50
    } else if lower_path.contains(query) {
        30
    } else {
        0
    };
    if score == 0 {
        None
    } else if is_directory {
        Some(score + 10)
    } else {
        Some(score)
    }
}

fn path_depth(path: &str) -> usize {
    path.split('/')
        .filter(|component| !component.is_empty())
        .count()
}

fn checked_workspace_directory(
    root: &Path,
    components: &[&str],
    request: &QueryRequest,
    generation_signal: &AtomicU64,
) -> Option<PathBuf> {
    let mut directory = root.to_path_buf();
    for component in components {
        if generation_signal.load(AtomicOrdering::Acquire) != request.generation
            || component.is_empty()
            || is_hidden_or_sensitive(component)
        {
            return None;
        }
        directory.push(component);
        let metadata = std::fs::symlink_metadata(&directory).ok()?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return None;
        }
    }
    let canonical_directory = directory.canonicalize().ok()?;
    canonical_directory
        .starts_with(root)
        .then_some(canonical_directory)
}

fn make_suggestion(
    relative_path: String,
    name: String,
    is_directory: bool,
    quoted_prefix: bool,
) -> Suggestion {
    let mut path = relative_path.clone();
    if is_directory {
        path.push('/');
    }
    let needs_quotes = path.chars().any(completion_needs_quotes);
    let insertion = if quoted_prefix || !needs_quotes {
        path
    } else {
        format!("\"{path}\"")
    };
    Suggestion {
        insertion,
        label: name,
        description: relative_path,
        is_directory,
        insert_space: !is_directory,
        quoted_prefix,
    }
}

fn completion_needs_quotes(character: char) -> bool {
    character.is_whitespace()
        || matches!(
            character,
            '，' | '．'
                | '：'
                | '；'
                | '！'
                | '？'
                | '（'
                | '）'
                | '［'
                | '］'
                | '｛'
                | '｝'
                | '“'
                | '”'
                | '‘'
                | '’'
                | '…'
                | '—'
        )
}

fn is_hidden_or_sensitive(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with('.')
        || matches!(
            lower.as_str(),
            "target"
                | "bin"
                | "obj"
                | "node_modules"
                | "dist"
                | "build"
                | "out"
                | "release"
                | "debug"
                | "coverage"
                | "vendor"
                | "pods"
                | "deriveddata"
                | ".next"
                | ".turbo"
                | ".cache"
                | "__pycache__"
                | ".gradle"
                | ".venv"
                | "venv"
        )
    {
        return true;
    }
    matches!(
        lower.as_str(),
        "auth.json"
            | "credentials"
            | "credentials.json"
            | "secrets"
            | "secrets.json"
            | "id_rsa"
            | "id_ed25519"
            | "known_hosts"
            | "authorized_keys"
    ) || [
        "secret",
        "credential",
        "password",
        "private",
        "api_key",
        "apikey",
        "token",
    ]
    .iter()
    .any(|part| lower.contains(part))
        || lower.ends_with(".pem")
        || lower.ends_with(".p12")
        || lower.ends_with(".pfx")
        || lower.ends_with(".key")
        || lower.ends_with(".secret")
}

fn is_safe_completion_name(name: &str) -> bool {
    !name.chars().any(|character| {
        matches!(character, '"' | '\'' | ':' | '\\' | '\0') || character.is_control()
    })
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

fn truncate_display(text: &str) -> String {
    let mut result = text.chars().take(MAX_DISPLAY_CHARS).collect::<String>();
    if text.chars().count() > MAX_DISPLAY_CHARS {
        result.push('…');
    }
    result
}
