use crate::language::{self, Language};
use app_agent::{
    ChatBashFailureKind, ChatEvent, ChatFailure, ChatMessage, ChatRole, ChatToolExecution,
    ChatToolExecutionStatus,
};
use app_material::ThemeMode;
use eframe::egui::{self, RichText};
use std::collections::{BTreeSet, HashMap};
use std::io::Read;
use std::path::PathBuf;
use std::sync::mpsc::TryRecvError;

use crate::agent_image_preview::{ImagePreviewCache, ImagePreviewSource};
use crate::agent_markdown_view::{self, MarkdownMessage};
use crate::prompt_editor::PromptEditor;

#[path = "agent_chat_ui/prompt_autocomplete.rs"]
mod prompt_autocomplete;
use self::prompt_autocomplete::PromptAutocomplete;
#[path = "agent_chat_ui/extension_command_autocomplete.rs"]
mod extension_command_autocomplete;
use self::extension_command_autocomplete::ExtensionCommandAutocomplete;
#[path = "agent_chat_ui/help.rs"]
mod help;
#[path = "agent_chat_ui/provider_alias.rs"]
mod provider_alias;
use self::provider_alias::{resolve_provider_alias, ProviderAliasError};
#[path = "agent_chat_ui/model_cycle_direction.rs"]
mod model_cycle_direction;
use self::model_cycle_direction::ModelCycleDirection;
#[path = "agent_chat_ui/chat_key_bindings.rs"]
mod chat_key_bindings;
use self::chat_key_bindings::ChatKeyBindings;
#[path = "agent_chat_ui/clipboard_paste.rs"]
mod clipboard_paste;
use self::clipboard_paste::ClipboardPasteResult;
#[path = "agent_chat_ui/external_editor.rs"]
mod external_editor;
use self::external_editor::ExternalEditorTask;
#[path = "agent_chat_ui/tools_selector.rs"]
mod tools_selector;
use self::tools_selector::{ToolsSelector, ToolsSelectorAction};
#[path = "agent_chat_ui/scoped_models_selector.rs"]
mod scoped_models_selector;
use self::scoped_models_selector::{scoped_model_key, ScopedModelsAction, ScopedModelsSelector};
#[path = "agent_chat_ui/share_dialog.rs"]
mod share_dialog;
use self::share_dialog::ShareDialog;
#[path = "agent_chat_ui/plan_todo_panel.rs"]
mod plan_todo_panel;
use self::plan_todo_panel::PlanTodoPanel;

const MAX_CHAT_IMAGES: usize = 4;
const MAX_CHAT_IMAGE_BYTES: usize = 5 * 1024 * 1024;
const MAX_CHAT_IMAGE_TOTAL_BYTES: usize = 16 * 1024 * 1024;
const MAX_CHAT_TEXT_FILES: usize = 32;
const MAX_CHAT_TEXT_FILE_BYTES: usize = 1024 * 1024;
const MAX_CHAT_TEXT_TOTAL_BYTES: usize = 8 * 1024 * 1024;
const MAX_PROMPT_HISTORY_ENTRIES: usize = 100;
const MAX_PROMPT_HISTORY_ENTRY_BYTES: usize = 256 * 1024;
const MAX_PROMPT_HISTORY_TOTAL_BYTES: usize = 2 * 1024 * 1024;
const MAX_EXTENSION_EDITOR_DRAFT_CHARS: usize = 65_536;
const MAX_RENDERED_TRANSCRIPT_ITEMS: usize = 512;

fn prompt_with_text_attachments(prompt: &str, attachments: &[ChatTextAttachment]) -> String {
    if attachments.is_empty() {
        return prompt.to_owned();
    }
    let mut result = String::new();
    for attachment in attachments {
        let name = attachment
            .name
            .replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        result.push_str(&format!(
            "<file name=\"{name}\">\n{}\n</file>\n",
            attachment.content
        ));
    }
    result.push_str(prompt);
    result
}

fn safe_external_editor_detail(detail: &str) -> String {
    let sanitized: String = detail
        .chars()
        .filter(|character| !character.is_control())
        .take(512)
        .collect();
    if sanitized.is_empty() {
        "External editor did not return details".to_owned()
    } else {
        sanitized
    }
}

fn tool_output_preview(output: &str) -> String {
    let mut characters = output.chars().map(|character| {
        if character.is_control() {
            ' '
        } else {
            character
        }
    });
    let mut preview = characters.by_ref().take(180).collect::<String>();
    if characters.next().is_some() {
        preview.push('…');
    }
    preview
}

fn strip_skill_frontmatter(content: &str) -> &str {
    let Some(rest) = content.strip_prefix("---\n") else {
        return content;
    };
    let Some(end) = rest.find("\n---") else {
        return content;
    };
    let after = &rest[end + 4..];
    after.strip_prefix('\n').unwrap_or(after)
}

fn standard_base64_decoded_len(value: &str) -> Option<usize> {
    let bytes = value.as_bytes();
    if bytes.is_empty() || bytes.len() % 4 != 0 {
        return None;
    }
    let padding = bytes.iter().rev().take_while(|byte| **byte == b'=').count();
    if padding > 2 {
        return None;
    }
    let content_len = bytes.len().checked_sub(padding)?;
    if bytes[..content_len]
        .iter()
        .any(|byte| !(byte.is_ascii_alphanumeric() || matches!(*byte, b'+' | b'/')))
    {
        return None;
    }
    let expected_content_remainder = match padding {
        0 => 0,
        1 => 3,
        2 => 2,
        _ => return None,
    };
    if content_len % 4 != expected_content_remainder {
        return None;
    }
    (bytes.len() / 4).checked_mul(3)?.checked_sub(padding)
}

fn merge_queue_text_into_draft(queued_text: &str, current: &str) -> String {
    if current.trim().is_empty() {
        queued_text.to_owned()
    } else {
        format!("{queued_text}\n\n{current}")
    }
}

fn extension_command_invocation(
    input: &str,
    commands: &[app_agent::ChatExtensionCommand],
) -> Option<(String, String)> {
    if input.contains('\n') || input.contains('\r') || !input.starts_with('/') {
        return None;
    }
    let command_end = input
        .char_indices()
        .find_map(|(index, character)| character.is_whitespace().then_some(index))
        .unwrap_or(input.len());
    let typed_name = input.get(1..command_end)?;
    if typed_name.is_empty() {
        return None;
    }
    let command = commands
        .iter()
        .find(|command| command.name.strip_prefix('/').unwrap_or(&command.name) == typed_name)?;
    Some((command.name.clone(), input[command_end..].trim().to_owned()))
}

enum ChatSlashCommand {
    Clear,
    Exit,
    Settings,
    Images,
    Tools,
    Hotkeys,
    ScopedModels,
    History(TranscriptPageDirection),
    InvalidHistoryArguments,
    Provider(String),
    Model(String),
    Thinking(String),
    Usage,
    Copy,
    Share,
    Export(app_agent::ChatExportFormat),
    InvalidExportFormat,
    Import(String),
    Name(String),
    Compact,
    Context,
    Version,
    Changelog {
        all: bool,
    },
    InvalidChangelogArguments,
    Theme(Option<crate::theme_choice::ThemeChoice>),
    UnknownTheme(String),
    Trust(Option<bool>),
    InvalidTrust,
    Login(String),
    Logout(String),
    Skills,
    UnknownSkill(String),
    Fork,
    Session,
    Tree,
    Help,
    Reload,
    UnsupportedBuiltin,
    Skill {
        name: String,
        instructions: String,
    },
    Template {
        name: String,
        arguments: Vec<String>,
    },
    Extension {
        name: String,
        arguments: String,
    },
}

#[derive(Clone, Copy)]
enum TranscriptPageDirection {
    Older,
    Newer,
    Latest,
}

const TRANSCRIPT_HISTORY_PAGE_SIZE: usize = 50;

fn chat_slash_command_invocation(
    input: &str,
    commands: &[app_agent::ChatExtensionCommand],
    resources: &app_agent::ChatResources,
) -> Option<ChatSlashCommand> {
    if input.contains('\n') || input.contains('\r') || !input.starts_with('/') {
        return None;
    }
    let command_end = input
        .char_indices()
        .find_map(|(index, character)| character.is_whitespace().then_some(index))
        .unwrap_or(input.len());
    let typed_name = input.get(1..command_end)?;
    if typed_name.is_empty() {
        return None;
    }
    let arguments = input[command_end..].trim();
    match typed_name {
        "clear" | "new" => return Some(ChatSlashCommand::Clear),
        "exit" | "quit" | "q" => return Some(ChatSlashCommand::Exit),
        "settings" => return Some(ChatSlashCommand::Settings),
        "images" => return Some(ChatSlashCommand::Images),
        "tools" => return Some(ChatSlashCommand::Tools),
        "hotkeys" => return Some(ChatSlashCommand::Hotkeys),
        "scoped-models" => return Some(ChatSlashCommand::ScopedModels),
        "history" => {
            return Some(match arguments.to_ascii_lowercase().as_str() {
                "" | "older" => ChatSlashCommand::History(TranscriptPageDirection::Older),
                "newer" => ChatSlashCommand::History(TranscriptPageDirection::Newer),
                "latest" => ChatSlashCommand::History(TranscriptPageDirection::Latest),
                _ => ChatSlashCommand::InvalidHistoryArguments,
            });
        }
        "provider" => return Some(ChatSlashCommand::Provider(arguments.to_owned())),
        "model" | "m" => return Some(ChatSlashCommand::Model(arguments.to_owned())),
        "thinking" | "think" => return Some(ChatSlashCommand::Thinking(arguments.to_owned())),
        "usage" => return Some(ChatSlashCommand::Usage),
        "copy" => return Some(ChatSlashCommand::Copy),
        "share" => return Some(ChatSlashCommand::Share),
        "export" => {
            let format = match arguments.to_ascii_lowercase().as_str() {
                "" | "md" | "markdown" => app_agent::ChatExportFormat::Markdown,
                "html" => app_agent::ChatExportFormat::Html,
                "jsonl" => app_agent::ChatExportFormat::Jsonl,
                _ => return Some(ChatSlashCommand::InvalidExportFormat),
            };
            return Some(ChatSlashCommand::Export(format));
        }
        "import" => return Some(ChatSlashCommand::Import(arguments.to_owned())),
        "name" => return Some(ChatSlashCommand::Name(arguments.to_owned())),
        "compact" => return Some(ChatSlashCommand::Compact),
        "context" => return Some(ChatSlashCommand::Context),
        "version" | "v" => return Some(ChatSlashCommand::Version),
        "changelog" => {
            return Some(match arguments {
                "" => ChatSlashCommand::Changelog { all: false },
                "all" => ChatSlashCommand::Changelog { all: true },
                _ => ChatSlashCommand::InvalidChangelogArguments,
            });
        }
        "theme" => {
            let requested = arguments.to_ascii_lowercase();
            return Some(match requested.as_str() {
                "" => ChatSlashCommand::Theme(None),
                "system" => ChatSlashCommand::Theme(Some(crate::theme_choice::ThemeChoice::System)),
                "light" => ChatSlashCommand::Theme(Some(crate::theme_choice::ThemeChoice::Light)),
                "dark" => ChatSlashCommand::Theme(Some(crate::theme_choice::ThemeChoice::Dark)),
                _ => ChatSlashCommand::UnknownTheme(arguments.to_owned()),
            });
        }
        "trust" => {
            return Some(match arguments.to_ascii_lowercase().as_str() {
                "" | "yes" | "y" | "true" => ChatSlashCommand::Trust(Some(true)),
                "no" | "n" | "false" => ChatSlashCommand::Trust(Some(false)),
                "clear" | "reset" | "none" => ChatSlashCommand::Trust(None),
                _ => ChatSlashCommand::InvalidTrust,
            });
        }
        "login" => return Some(ChatSlashCommand::Login(arguments.to_owned())),
        "logout" => return Some(ChatSlashCommand::Logout(arguments.to_owned())),
        "skills" => {
            if arguments.is_empty() {
                return Some(ChatSlashCommand::Skills);
            }
            let (name, instructions) = arguments
                .split_once(char::is_whitespace)
                .map(|(name, instructions)| (name, instructions.trim()))
                .unwrap_or((arguments, ""));
            return Some(if resources.skills.iter().any(|skill| skill.name == name) {
                ChatSlashCommand::Skill {
                    name: name.to_owned(),
                    instructions: instructions.to_owned(),
                }
            } else {
                ChatSlashCommand::UnknownSkill(name.to_owned())
            });
        }
        "fork" | "clone" => return Some(ChatSlashCommand::Fork),
        "session" | "resume" => return Some(ChatSlashCommand::Session),
        "tree" => return Some(ChatSlashCommand::Tree),
        "reload" => return Some(ChatSlashCommand::Reload),
        // Keep built-ins reserved even though Material exposes only a mapped subset.
        "help" | "?" => return Some(ChatSlashCommand::Help),
        _ => {}
    }
    if is_reserved_pi_builtin(typed_name) {
        return Some(ChatSlashCommand::UnsupportedBuiltin);
    }
    if let Some((name, arguments)) = extension_command_invocation(input, commands) {
        return Some(ChatSlashCommand::Extension { name, arguments });
    }

    // pi-rust exposes prompt-template commands before generated skill commands
    // and keeps the first resource with a duplicate slash name.
    if let Some(template) = resources.prompt_templates.iter().find(|template| {
        template.name.strip_prefix('/').unwrap_or(&template.name) == typed_name
            && !typed_name.chars().any(char::is_whitespace)
    }) {
        return Some(ChatSlashCommand::Template {
            name: template.name.clone(),
            arguments: arguments.split_whitespace().map(str::to_owned).collect(),
        });
    }
    if let Some(skill) = resources
        .skills
        .iter()
        .find(|skill| format!("skill:{}", skill.name) == typed_name)
    {
        return Some(ChatSlashCommand::Skill {
            name: skill.name.clone(),
            instructions: arguments.to_owned(),
        });
    }
    None
}

fn durable_status_label(language: Language, status: &str) -> String {
    let key = match status {
        "running" => "agent_chat_durable_status_running",
        "paused" => "agent_chat_durable_status_paused",
        "completed" => "agent_chat_durable_status_completed",
        "failed" => "agent_chat_durable_status_failed",
        "pending" => "agent_chat_durable_status_pending",
        "in_progress" => "agent_chat_durable_status_in_progress",
        "queued" => "agent_chat_durable_status_queued",
        "claimed" => "agent_chat_durable_status_claimed",
        "cancelled" => "agent_chat_durable_status_cancelled",
        _ => return status.to_owned(),
    };
    language::text(language, key).to_owned()
}

fn durable_count(value: Option<&serde_json::Value>) -> usize {
    value
        .and_then(serde_json::Value::as_u64)
        .map(|count| usize::try_from(count).unwrap_or(usize::MAX))
        .unwrap_or_default()
}

#[derive(Clone)]
struct ChatAttachment {
    name: String,
    image: app_agent::ai::types::ImageContent,
    bytes_len: usize,
}

struct ChatTextAttachment {
    name: String,
    content: String,
    bytes_len: usize,
}

struct PendingQueueSubmission {
    kind: app_agent::ChatQueueKind,
    submitted_text: String,
    draft_text: String,
}

#[derive(Clone, Copy)]
enum QueueRestoreNotice {
    Empty,
    Restored(usize),
}

#[derive(Clone)]
struct PendingExtensionAutoSend {
    deadline: std::time::Instant,
    text: String,
}

struct ExtensionDialogOption {
    title: String,
    description: Option<String>,
}

struct ExtensionCommandOption {
    value: String,
    label: String,
    description: Option<String>,
}

struct ExtensionDialogDraft {
    request_id: String,
    header: Option<String>,
    question: String,
    context: Option<String>,
    kind: String,
    options: Vec<ExtensionDialogOption>,
    options_truncated: bool,
    allow_multiple: bool,
    allow_freeform: bool,
    suggest: Option<String>,
    selected: Option<String>,
    selected_many: BTreeSet<String>,
    freeform_selected: bool,
    answer: String,
}

struct ExtensionCommandFlow {
    name: String,
    kind: String,
    title: String,
    placeholder: Option<String>,
    input: String,
    options: Vec<ExtensionCommandOption>,
    options_truncated: bool,
    page: usize,
    selected: Option<String>,
}

#[derive(Default)]
struct OAuthInteractionDraft {
    provider: String,
    prompt: app_agent::ChatOAuthPrompt,
    input: String,
}

enum OAuthUiAction {
    Begin,
    Exchange(String),
    Refresh,
    Revoke,
    Cancel,
}

impl ExtensionCommandFlow {
    fn from_result(name: String, value: &serde_json::Value) -> Option<Self> {
        let kind = value.get("kind")?.as_str()?.to_owned();
        if !matches!(kind.as_str(), "selector" | "input" | "editor") {
            return None;
        }
        let mut options = Vec::new();
        let mut options_truncated = false;
        if kind == "selector" {
            let items = value.get("items")?.as_array()?;
            options_truncated = items.len() > 10_000;
            for item in items.iter().take(10_000) {
                let option = if let Some(value) = item.as_str() {
                    Some(ExtensionCommandOption {
                        value: value.to_owned(),
                        label: bounded_dialog_text(value),
                        description: None,
                    })
                } else {
                    item.as_object().and_then(|object| {
                        let value = object.get("value")?.as_str()?;
                        Some({
                            let label = object
                                .get("label")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or(value);
                            ExtensionCommandOption {
                                value: value.to_owned(),
                                label: bounded_dialog_text(label),
                                description: object
                                    .get("description")
                                    .and_then(serde_json::Value::as_str)
                                    .map(bounded_dialog_text),
                            }
                        })
                    })
                };
                if let Some(option) = option {
                    options.push(option);
                }
            }
        }
        Some(Self {
            name,
            kind,
            title: value
                .get("title")
                .and_then(serde_json::Value::as_str)
                .map(bounded_dialog_text)
                .unwrap_or_default(),
            placeholder: value
                .get("placeholder")
                .and_then(serde_json::Value::as_str)
                .map(bounded_dialog_text),
            input: value
                .get("initialText")
                .or_else(|| value.get("text"))
                .and_then(serde_json::Value::as_str)
                .map(|text| bounded_dialog_text(text))
                .unwrap_or_default(),
            options,
            options_truncated,
            page: 0,
            selected: None,
        })
    }
}

impl ExtensionDialogDraft {
    fn from_request(request: app_agent::extensions::UiDialogRequest) -> Self {
        let ui = &request.ui;
        let nested = ui
            .get("questions")
            .and_then(serde_json::Value::as_array)
            .and_then(|items| items.first())
            .filter(|value| value.is_object());
        let source = nested.unwrap_or(ui);
        let string_field = |keys: &[&str]| {
            keys.iter()
                .find_map(|key| source.get(*key).and_then(serde_json::Value::as_str))
                .or_else(|| {
                    keys.iter()
                        .find_map(|key| ui.get(*key).and_then(serde_json::Value::as_str))
                })
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(bounded_dialog_text)
        };
        let kind = ui
            .get("kind")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("selector")
            .to_owned();
        let (mut options, mut options_truncated) = parse_extension_dialog_options(source);
        if options.is_empty() {
            let (fallback_options, fallback_truncated) = parse_extension_dialog_options(ui);
            options = fallback_options;
            options_truncated = fallback_truncated;
        }
        if kind == "confirm" && options.is_empty() {
            options = vec![
                ExtensionDialogOption {
                    title: "Yes".to_owned(),
                    description: None,
                },
                ExtensionDialogOption {
                    title: "No".to_owned(),
                    description: None,
                },
            ];
        }
        let options_truncated = options_truncated && kind != "input";
        let bool_field = |keys: &[&str]| {
            keys.iter()
                .find_map(|key| source.get(*key).and_then(serde_json::Value::as_bool))
                .or_else(|| {
                    keys.iter()
                        .find_map(|key| ui.get(*key).and_then(serde_json::Value::as_bool))
                })
        };
        Self {
            request_id: request.request_id,
            header: string_field(&["header"]),
            question: string_field(&["question", "summary", "title"]).unwrap_or_default(),
            context: string_field(&["context", "message"]),
            kind,
            allow_multiple: bool_field(&["allowMultiple", "allow_multiple", "multiple"])
                .unwrap_or(false),
            allow_freeform: bool_field(&["allowFreeform", "allow_freeform", "allow_custom"])
                .unwrap_or(options.is_empty()),
            suggest: string_field(&["suggest", "placeholder"]),
            options,
            options_truncated,
            selected: None,
            selected_many: BTreeSet::new(),
            freeform_selected: false,
            answer: String::new(),
        }
    }
}

fn bounded_dialog_text(value: &str) -> String {
    let mut chars = value.chars();
    let text: String = chars.by_ref().take(4096).collect();
    if chars.next().is_some() {
        format!("{text}…")
    } else {
        text
    }
}

fn bounded_extension_activity_name(value: &str) -> String {
    let mut chars = value.chars().filter(|character| !character.is_control());
    let mut name: String = chars.by_ref().take(128).collect();
    if chars.next().is_some() {
        name.push('…');
    }
    name
}

fn bounded_extension_output(value: &str) -> String {
    let mut chars = value.chars();
    let text: String = chars.by_ref().take(32_768).collect();
    if chars.next().is_some() {
        format!("{text}…")
    } else {
        text
    }
}

fn extension_render_key(session_id: Option<&str>, request_key: &str) -> String {
    format!("{}:{request_key}", session_id.unwrap_or("session"))
}

fn parse_extension_dialog_options(value: &serde_json::Value) -> (Vec<ExtensionDialogOption>, bool) {
    let Some(items) = value.get("options").and_then(serde_json::Value::as_array) else {
        return (Vec::new(), false);
    };
    let truncated = items.len() > 100;
    let options = items
        .iter()
        .take(100)
        .filter_map(|item| {
            if let Some(title) = item.as_str() {
                let title = title.trim();
                return (!title.is_empty()).then(|| ExtensionDialogOption {
                    title: bounded_dialog_text(title),
                    description: None,
                });
            }
            let object = item.as_object()?;
            let title = ["title", "label", "text", "value", "name"]
                .iter()
                .find_map(|key| object.get(*key).and_then(serde_json::Value::as_str))?
                .trim();
            if title.is_empty() {
                return None;
            }
            let description = object
                .get("description")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(bounded_dialog_text);
            Some(ExtensionDialogOption {
                title: bounded_dialog_text(title),
                description,
            })
        })
        .collect();
    (options, truncated)
}

enum ResourceInvocation {
    Skill(String),
    Template(String),
}

#[derive(Clone, Copy)]
enum ProjectResourceKind {
    Skill,
    Template,
    Context,
}

#[derive(Default)]
pub(crate) struct AgentChatPanel {
    egui_context: Option<egui::Context>,
    client: Option<app_agent::ChatClient>,
    started: bool,
    ready: bool,
    needs_settings_reconnect: bool,
    running: bool,
    compacting: bool,
    exporting: bool,
    forking: bool,
    importing: bool,
    tree_loading: bool,
    navigating_tree: bool,
    tree_visible: bool,
    tree_loaded: bool,
    retry_available: bool,
    model: Option<app_agent::ai::Model>,
    available_models: Vec<app_agent::ai::Model>,
    thinking_level: Option<app_agent::ai::types::ThinkingLevel>,
    pending_thinking_level: Option<app_agent::ai::types::ThinkingLevel>,
    pending_model: Option<(String, String)>,
    target: app_agent::ChatSessionTarget,
    request_timeout_seconds: Option<u64>,
    no_skills: bool,
    no_prompt_templates: bool,
    no_context_files: bool,
    no_themes: bool,
    system_prompt_override: Option<String>,
    appended_system_prompt: Option<String>,
    current_session_id: Option<String>,
    session_name: String,
    saved_session_name: String,
    session_name_saving: bool,
    workspace: Option<PathBuf>,
    project_trusted: bool,
    project_skill_paths: Vec<PathBuf>,
    project_template_paths: Vec<PathBuf>,
    project_context_paths: Vec<PathBuf>,
    sessions: Vec<app_agent::ChatSessionInfo>,
    messages: Vec<ChatMessage>,
    rendered_messages: Vec<MarkdownMessage>,
    rendered_thinking_messages: Vec<MarkdownMessage>,
    image_preview_cache: ImagePreviewCache,
    extension_render_results: HashMap<String, app_agent::ChatExtensionRenderResult>,
    extension_render_requests: Option<Vec<app_agent::ChatExtensionRenderRequest>>,
    extension_render_batch: Option<u64>,
    extension_render_next_batch: u64,
    markdown_theme: Option<ThemeMode>,
    extension_themes: Vec<app_agent::ChatExtensionTheme>,
    extension_theme_diagnostics: Vec<String>,
    extension_loader_diagnostics: Vec<app_agent::ChatExtensionDiagnostic>,
    selected_extension_theme: Option<String>,
    extension_theme_dirty: bool,
    extension_theme_error: Option<String>,
    extension_theme_save_error: bool,
    session_errors: Vec<(&'static str, String)>,
    resources: app_agent::ChatResources,
    resources_reloading: bool,
    resource_reload_rejected: bool,
    resource_reload_result: Option<app_agent::ChatResourceReloadResult>,
    durable_status: Option<serde_json::Value>,
    durable_status_busy: bool,
    durable_status_error: bool,
    durable_status_generation: u64,
    durable_history: Vec<serde_json::Value>,
    durable_history_cursor: Option<serde_json::Value>,
    durable_history_scanned_records: usize,
    durable_history_unavailable_runs: usize,
    durable_history_loaded: bool,
    durable_history_busy: bool,
    durable_history_error: bool,
    durable_history_generation: u64,
    tool_approvals: Vec<app_agent::ToolApprovalRequest>,
    extension_dialog: Option<ExtensionDialogDraft>,
    extension_commands: Vec<app_agent::ChatExtensionCommand>,
    extension_capabilities: app_agent::ChatExtensionCapabilitySummary,
    extension_tool_activity: Vec<app_agent::ExtensionToolActivity>,
    extension_command_activity: Vec<app_agent::ChatExtensionCommandActivity>,
    extension_command_args: String,
    extension_command_running: bool,
    extension_command_flow: Option<ExtensionCommandFlow>,
    extension_command_output: Option<String>,
    extension_command_markdown: Option<MarkdownMessage>,
    extension_status: String,
    extension_pet_status: Option<app_agent::ChatExtensionPetStatus>,
    extension_panels: Vec<(String, app_agent::extensions::ExtensionPanel)>,
    extension_panels_omitted: usize,
    extension_auto_send: Option<PendingExtensionAutoSend>,
    extension_editor_notice: Option<&'static str>,
    extension_editor_focus_requested: bool,
    oauth_providers: Vec<app_agent::ChatOAuthProvider>,
    oauth_login_requested: Option<String>,
    oauth_busy: Option<String>,
    oauth_prompt: Option<OAuthInteractionDraft>,
    oauth_revoke_confirmation: Option<String>,
    oauth_notice: Option<(String, Result<(), app_agent::ChatOAuthFailure>)>,
    resource_instructions: String,
    template_arguments: String,
    attachments: Vec<ChatAttachment>,
    clipboard_paste_receiver: Option<std::sync::mpsc::Receiver<ClipboardPasteResult>>,
    external_editor_task: Option<ExternalEditorTask>,
    clipboard_paste_fallback_text: Option<String>,
    clipboard_paste_session_id: Option<Option<String>>,
    text_attachments: Vec<ChatTextAttachment>,
    text_attachment_error: bool,
    queued_messages: Vec<app_agent::ChatQueuedMessage>,
    plan_todo_panel: PlanTodoPanel,
    pending_queue_submission: Option<PendingQueueSubmission>,
    queue_clear_pending: bool,
    queue_restore_pending: bool,
    queue_restore_notice: Option<QueueRestoreNotice>,
    streaming_index: Option<usize>,
    transcript_scroll_to_latest: bool,
    transcript_history_page: usize,
    input: String,
    last_editor_change_text: String,
    command_notice: Option<&'static str>,
    command_notice_detail: Option<String>,
    command_markdown: Option<MarkdownMessage>,
    prompt_editor: PromptEditor,
    prompt_autocomplete: PromptAutocomplete,
    extension_command_autocomplete: ExtensionCommandAutocomplete,
    model_picker_filter: String,
    model_picker_requested: bool,
    provider_selection_mode: bool,
    provider_switch_persist: bool,
    theme_choice_selector_open: bool,
    theme_choice_requested: Option<crate::theme_choice::ThemeChoice>,
    thinking_picker_requested: bool,
    thinking_blocks_visible: bool,
    tool_outputs_expanded: bool,
    tool_outputs_expansion_pending: Option<bool>,
    thinking_visibility_scope: Option<(Option<PathBuf>, bool)>,
    session_hide_thinking: Option<bool>,
    thinking_visibility_override_pending: bool,
    session_picker_requested: bool,
    resources_open_requested: bool,
    settings_view_requested: bool,
    settings_provider_target: Option<String>,
    settings_credential_provider_target: Option<String>,
    settings_credential_removal_target: Option<String>,
    image_previews_visible: Option<bool>,
    image_preview_selector_open: bool,
    image_preview_selector_selection: bool,
    tools_selector: ToolsSelector,
    scoped_models_selector: ScopedModelsSelector,
    chat_key_bindings: Option<ChatKeyBindings>,
    prompt_history_cursor: Option<usize>,
    prompt_history_draft: Option<String>,
    double_escape_action: String,
    last_empty_composer_escape: Option<std::time::Instant>,
    tree_targets: Vec<app_agent::ChatTreeTarget>,
    tree_filter: String,
    tree_selected: Option<String>,
    current_tree_entry_id: Option<String>,
    tree_label_draft: String,
    tree_label_entry_id: Option<String>,
    tree_label_saving: bool,
    error: Option<ChatFailure>,
    usage: Option<app_agent::ChatUsage>,
    usage_details: Option<app_agent::ChatUsageDetails>,
    usage_details_open_requested: bool,
    usage_details_busy: bool,
    usage_details_error: bool,
    usage_details_generation: u64,
    export_format: app_agent::ChatExportFormat,
    export_picker_requested: bool,
    exported_path: Option<String>,
    sharing: ShareDialog,
}

impl AgentChatPanel {
    pub(crate) fn take_session_errors(&mut self) -> Vec<(&'static str, String)> {
        std::mem::take(&mut self.session_errors)
    }

    pub(crate) fn take_settings_view_requested(&mut self) -> bool {
        std::mem::take(&mut self.settings_view_requested)
    }

    pub(crate) fn take_settings_provider_target(&mut self) -> Option<String> {
        self.settings_provider_target.take()
    }

    pub(crate) fn take_settings_credential_provider_target(&mut self) -> Option<String> {
        self.settings_credential_provider_target.take()
    }

    pub(crate) fn take_settings_credential_removal_target(&mut self) -> Option<String> {
        self.settings_credential_removal_target.take()
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        preferences: &mut crate::user_preferences::UserPreferences,
    ) {
        self.egui_context = Some(ui.ctx().clone());
        if self.chat_key_bindings.is_none() {
            self.chat_key_bindings = Some(ChatKeyBindings::load());
        }
        if let Some(theme_choice) = self.theme_choice_requested.take() {
            preferences.theme = theme_choice;
            ui.ctx().request_repaint();
        }
        self.request_timeout_seconds = preferences.pi_request_timeout_seconds;
        self.no_skills = preferences.pi_no_skills;
        self.no_prompt_templates = preferences.pi_no_prompt_templates;
        self.no_context_files = preferences.pi_no_context_files;
        self.no_themes = preferences.pi_no_themes;
        self.system_prompt_override = preferences.pi_system_prompt_override.clone();
        self.appended_system_prompt = preferences.pi_system_prompt.clone();
        self.ensure_started();
        self.poll(ui, language);
        self.poll_clipboard_paste(ui);
        self.poll_external_editor();
        self.load_thinking_visibility_if_needed();
        self.sharing.show(ui.ctx(), language);
        self.sync_rendered_messages();
        if self.ready {
            if let Some(saved) = preferences.pi_markdown_theme.as_ref() {
                if self.selected_extension_theme.as_ref() != Some(saved)
                    && self
                        .extension_themes
                        .iter()
                        .any(|candidate| &candidate.name == saved)
                {
                    self.selected_extension_theme = Some(saved.clone());
                    self.extension_theme_dirty = true;
                    self.extension_theme_error = None;
                }
            }
        }
        if self.markdown_theme != Some(theme) || self.extension_theme_dirty {
            let selected_theme = self.selected_extension_theme.as_deref().and_then(|name| {
                self.extension_themes
                    .iter()
                    .find(|candidate| candidate.name == name)
            });
            let theme_error = selected_theme.and_then(|candidate| {
                agent_markdown_view::apply_pi_theme_json(&candidate.json).err()
            });
            if selected_theme.is_none() || theme_error.is_some() {
                agent_markdown_view::apply_material_theme(theme);
            }
            self.extension_theme_error = theme_error;
            self.markdown_theme = Some(theme);
            self.extension_theme_dirty = false;
        }

        crate::agent_extension_panels_ui::show_sidebar_panels(ui, &self.extension_panels);
        let pet_work_layout = self
            .extension_pet_status
            .as_ref()
            .is_some_and(|status| status.work_layout)
            && ui.available_width() >= 760.0;
        let chat_content_rect = ui.available_rect_before_wrap();
        ui.heading(language::text(language, "agent_chat_title"));
        ui.label(language::text(language, "agent_chat_description"));
        if !self.extension_loader_diagnostics.is_empty() {
            let mut dismiss_diagnostics = false;
            super::material_card(ui, theme, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(
                        app_material::warning(),
                        language::text(language, "agent_chat_extension_loader_diagnostics"),
                    );
                    if ui
                        .small_button(language::text(
                            language,
                            "agent_chat_extension_diagnostics_hide",
                        ))
                        .clicked()
                    {
                        dismiss_diagnostics = true;
                    }
                });
                ui.collapsing(
                    language::text(language, "agent_chat_extension_diagnostics_details"),
                    |ui| {
                        for diagnostic in &self.extension_loader_diagnostics {
                            let label_key = match diagnostic.kind {
                                app_agent::ChatExtensionDiagnosticKind::Warning => {
                                    "agent_chat_extension_diagnostic_warning"
                                }
                                app_agent::ChatExtensionDiagnosticKind::Unsupported => {
                                    "agent_chat_extension_diagnostic_unsupported"
                                }
                            };
                            ui.horizontal_wrapped(|ui| {
                                ui.weak(language::text(language, label_key));
                                ui.label(&diagnostic.message);
                            });
                        }
                    },
                );
            });
            if dismiss_diagnostics {
                self.extension_loader_diagnostics.clear();
            }
        }
        if let Some(key) = self.command_notice {
            let message = language::text(language, key);
            if matches!(
                key,
                "agent_chat_command_version"
                    | "agent_chat_command_changelog"
                    | "agent_chat_command_changelog_empty"
                    | "agent_chat_command_help"
                    | "agent_chat_command_provider_settings"
                    | "agent_chat_command_provider_switched"
                    | "agent_chat_command_images_enabled"
                    | "agent_chat_command_images_hidden"
                    | "agent_chat_command_tools_updated"
                    | "agent_chat_command_hotkeys_title"
                    | "agent_chat_command_history_page"
                    | "agent_chat_command_history_oldest"
                    | "agent_chat_command_history_latest"
                    | "agent_chat_history_page_empty"
                    | "agent_chat_scoped_models_saved"
                    | "agent_chat_scoped_models_cleared"
                    | "agent_chat_command_trust_enabled"
                    | "agent_chat_command_trust_disabled"
                    | "agent_chat_command_trust_cleared"
                    | "agent_chat_command_login_oauth_started"
                    | "agent_chat_command_logout_oauth_confirm"
                    | "agent_chat_external_editor_applied"
            ) {
                ui.label(message);
            } else {
                ui.colored_label(app_material::warning(), message);
            }
        }
        if let Some(detail) = self.command_notice_detail.as_deref() {
            ui.weak(detail);
        }
        if let Some(markdown) = self.command_markdown.as_ref() {
            super::material_card(ui, theme, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("agent_chat_command_output")
                    .max_height(320.0)
                    .show(ui, |ui| markdown.show(ui, language));
            });
        }
        if !self.extension_status.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.weak(language::text(
                    language,
                    "agent_chat_extension_status_title",
                ));
                ui.label(&self.extension_status);
            });
        }
        if !pet_work_layout {
            if let Some(pet) = &self.extension_pet_status {
                crate::agent_pet_status_ui::show(ui, theme, language, pet);
            }
        }
        if self.needs_settings_reconnect {
            ui.colored_label(
                app_material::warning(),
                language::text(language, "agent_chat_settings_changed"),
            );
        }
        ui.horizontal(|ui| {
            if !self.running
                && !self.compacting
                && !self.exporting
                && !self.forking
                && !self.tree_loading
                && !self.navigating_tree
                && self.pending_model.is_none()
                && self.pending_thinking_level.is_none()
                && !self.extension_command_running
                && !self.durable_status_busy
                && !self.durable_history_busy
                && self.oauth_busy.is_none()
                && self.pending_queue_submission.is_none()
                && !self.queue_clear_pending
                && self.tool_approvals.is_empty()
                && self.client.is_some()
            {
                if ui
                    .button(language::text(language, "agent_chat_reconnect"))
                    .clicked()
                {
                    self.restart_client();
                }
            }
        });

        if !self.ready {
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if self.started && self.error.is_none() {
                    ui.spinner();
                    ui.label(language::text(language, "agent_chat_loading"));
                } else if let Some(error) = self.error {
                    ui.colored_label(
                        app_material::warning(),
                        language::text(language, failure_key(error)),
                    );
                    if ui
                        .button(language::text(language, "agent_chat_retry"))
                        .clicked()
                    {
                        self.stop_client();
                        self.started = false;
                        self.error = None;
                        self.ensure_started();
                    }
                }
            });
        } else {
            ui.add_space(8.0);
            self.show_session_selector(ui, language);
            if self.is_ephemeral_session() {
                ui.colored_label(
                    app_material::warning(),
                    language::text(language, "agent_chat_temporary_session_active"),
                );
            }
            self.show_model_selector(ui, language);
            self.show_thinking_selector(ui, language);
            self.show_thinking_visibility_toggle(ui, language);
            let has_turn = self
                .messages
                .iter()
                .any(|message| message.role == ChatRole::User);
            let can_manage_turn = self.can_manage_turn();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        can_manage_turn && has_turn,
                        egui::Button::new(language::text(language, "agent_chat_compact")),
                    )
                    .on_hover_text(language::text(language, "agent_chat_compact_hint"))
                    .clicked()
                {
                    if self.client.as_ref().is_some_and(|client| client.compact()) {
                        self.compacting = true;
                        self.error = None;
                    } else {
                        self.error = Some(ChatFailure::Runtime);
                    }
                }
                if self.retry_available
                    && ui
                        .add_enabled(
                            can_manage_turn,
                            egui::Button::new(language::text(language, "agent_chat_retry_turn")),
                        )
                        .clicked()
                {
                    self.retry_turn();
                }
                if self.compacting {
                    ui.spinner();
                    ui.weak(language::text(language, "agent_chat_compacting"));
                }
                if self.forking {
                    ui.spinner();
                    ui.weak(language::text(language, "agent_chat_forking_session"));
                }
                if self.importing {
                    ui.spinner();
                    ui.weak(language::text(language, "agent_chat_importing_session"));
                }
            });
            self.show_workspace_controls(ui, language, can_manage_turn);
            self.show_tool_approvals(ui, theme, language);
            self.show_extension_dialog(ui, theme, language);
            self.show_extension_commands(ui, theme, language, can_manage_turn);
            self.show_extension_capabilities(ui, theme, language);
            self.show_extension_activity(ui, theme, language);
            self.show_extension_themes(ui, theme, language, preferences);
            self.show_extension_oauth(
                ui,
                theme,
                language,
                can_manage_turn
                    && self.extension_dialog.is_none()
                    && self.extension_command_flow.is_none(),
            );
            self.show_export_controls(ui, language, can_manage_turn);
            self.show_tree_controls(ui, language, can_manage_turn && !self.exporting);
            let mut load_usage_details = false;
            let usage_details_open_requested =
                std::mem::take(&mut self.usage_details_open_requested);
            if let Some(usage) = &self.usage {
                ui.small(
                    language::text(language, "agent_chat_usage")
                        .replace("{messages}", &usage.message_count.to_string())
                        .replace("{tokens}", &usage.total_tokens.to_string())
                        .replace("{cost}", &format!("{:.4}", usage.cost_total)),
                );
                if !self.is_ephemeral_session() {
                    egui::CollapsingHeader::new(language::text(
                        language,
                        "agent_chat_usage_details",
                    ))
                    .open(usage_details_open_requested.then_some(true))
                    .show(ui, |ui| {
                        if usage_details_open_requested
                            && can_manage_turn
                            && !self.usage_details_busy
                        {
                            load_usage_details = true;
                        }
                        ui.small(
                            language::text(language, "agent_chat_usage_cached")
                                .replace("{tokens}", &usage.cached_tokens.to_string()),
                        );
                        ui.small(
                            language::text(language, "agent_chat_usage_uncached")
                                .replace("{tokens}", &usage.uncached_tokens.to_string()),
                        );
                        let input_tokens =
                            usage.cached_tokens.saturating_add(usage.uncached_tokens);
                        if input_tokens > 0 {
                            let ratio = (usage.cached_tokens.max(0) as f64 / input_tokens as f64)
                                .clamp(0.0, 1.0)
                                * 100.0;
                            ui.small(
                                language::text(language, "agent_chat_usage_cache_hit")
                                    .replace("{ratio}", &format!("{ratio:.1}%")),
                            );
                        } else {
                            ui.small(language::text(
                                language,
                                "agent_chat_usage_cache_unavailable",
                            ));
                        }
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    can_manage_turn && !self.usage_details_busy,
                                    egui::Button::new(language::text(
                                        language,
                                        "agent_chat_usage_details_load",
                                    )),
                                )
                                .clicked()
                            {
                                load_usage_details = true;
                            }
                            if self.usage_details_busy {
                                ui.spinner();
                                ui.weak(language::text(
                                    language,
                                    "agent_chat_usage_details_loading",
                                ));
                            }
                        });
                        if self.usage_details_error {
                            ui.small(language::text(language, "agent_chat_usage_details_error"));
                        }
                        if let Some(details) = &self.usage_details {
                            ui.small(
                                language::text(language, "agent_chat_usage_input_output")
                                    .replace("{input}", &details.input_tokens.to_string())
                                    .replace("{output}", &details.output_tokens.to_string()),
                            );
                            ui.small(
                                language::text(language, "agent_chat_usage_lane")
                                    .replace("{lane}", &details.lane),
                            );
                            let leaf_id = details.leaf_id.as_deref().unwrap_or_else(|| {
                                language::text(language, "agent_chat_usage_empty_leaf")
                            });
                            ui.small(
                                language::text(language, "agent_chat_usage_leaf")
                                    .replace("{leaf}", leaf_id),
                            );
                            if let Some(operation) = details.active_operation.as_deref() {
                                ui.small(
                                    language::text(language, "agent_chat_usage_active")
                                        .replace("{operation}", operation),
                                );
                            } else {
                                ui.small(language::text(language, "agent_chat_usage_idle"));
                            }
                        }
                    });
                }
            }
            if load_usage_details {
                self.request_usage_details();
            }
            self.show_resources(ui, theme, language, can_manage_turn);
            let composer_id = egui::Id::new("agent-chat-prompt-composer");
            let composer_focused = ui.memory(|memory| memory.has_focus(composer_id));
            let model_popup_id = ui
                .make_persistent_id(egui::Id::new("agent_chat_model_selector"))
                .with("popup");
            let thinking_popup_id = ui
                .make_persistent_id(egui::Id::new("agent_chat_thinking_level"))
                .with("popup");
            let chat_shortcut_overlays_closed = !self.scoped_models_selector.is_open()
                && !self.tools_selector.is_open()
                && !self.image_preview_selector_open
                && self.extension_dialog.is_none()
                && self.oauth_busy.is_none()
                && self.oauth_prompt.is_none()
                && !egui::Popup::is_id_open(ui.ctx(), model_popup_id)
                && !egui::Popup::is_id_open(ui.ctx(), thinking_popup_id);
            let mut transcript_copy_event_injected = false;
            let transcript_selection_active = !ui.input(|input| input.pointer.any_pressed())
                && ui
                    .ctx()
                    .with_plugin::<egui::text_selection::LabelSelectionState, _>(|selection| {
                        selection.has_selection()
                    })
                    .unwrap_or(false);
            let transcript_selection_copy_requested = transcript_selection_active
                && chat_shortcut_overlays_closed
                && !self.model_picker_requested
                && !self.thinking_picker_requested
                && self.external_editor_task.is_none()
                && self.chat_key_bindings.as_ref().is_some_and(|bindings| {
                    ui.input_mut(|input| {
                        !bindings.matches_other_shortcut(input)
                            && bindings.matches_message_copy(input)
                            && bindings.consume_message_copy(input)
                    })
                });
            if transcript_selection_copy_requested {
                if let Some(reply) = self
                    .messages
                    .iter()
                    .rev()
                    .find(|message| message.role == ChatRole::Assistant && !message.text.is_empty())
                    .map(|message| message.text.clone())
                {
                    ui.ctx().copy_text(reply);
                }
                let selected_draft = if composer_focused {
                    egui::TextEdit::load_state(ui.ctx(), composer_id)
                        .and_then(|state| state.cursor.char_range())
                        .map(|range| range.as_sorted_char_range())
                        .filter(|range| {
                            range.start < range.end && range.end <= self.input.chars().count()
                        })
                        .map(|range| {
                            use egui::TextBuffer as _;
                            self.input.char_range(range).to_owned()
                        })
                } else {
                    None
                };
                if let Some(selected_draft) = selected_draft {
                    ui.ctx().copy_text(selected_draft);
                }
                ui.input_mut(|input| input.events.push(egui::Event::Copy));
                transcript_copy_event_injected = true;
                self.command_notice = Some("agent_chat_message_copy_selection_requested");
                self.error = None;
            }
            let transcript_height = (ui.available_height() - 164.0).max(160.0);
            let messages = &self.messages;
            let transcript_message_count = messages.len();
            let transcript_page_count = transcript_message_count
                .saturating_add(TRANSCRIPT_HISTORY_PAGE_SIZE - 1)
                / TRANSCRIPT_HISTORY_PAGE_SIZE;
            let transcript_page = self
                .transcript_history_page
                .min(transcript_page_count.saturating_sub(1));
            self.transcript_history_page = transcript_page;
            let transcript_page_end = transcript_message_count
                .saturating_sub(transcript_page.saturating_mul(TRANSCRIPT_HISTORY_PAGE_SIZE));
            let transcript_page_start =
                transcript_page_end.saturating_sub(TRANSCRIPT_HISTORY_PAGE_SIZE);
            let transcript_page_status = if transcript_message_count == 0 {
                language::text(language, "agent_chat_history_page_empty").to_owned()
            } else {
                language::text(language, "agent_chat_history_page_status")
                    .replace("{start}", &(transcript_page_start + 1).to_string())
                    .replace("{end}", &transcript_page_end.to_string())
                    .replace("{total}", &transcript_message_count.to_string())
            };
            let history_navigation_enabled = self.can_manage_turn();
            let rendered_messages = &self.rendered_messages;
            let rendered_thinking_messages = &self.rendered_thinking_messages;
            let thinking_blocks_visible = self.effective_thinking_blocks_visible();
            let tool_outputs_expanded = self.tool_outputs_expanded;
            let current_session_id = self.current_session_id.as_deref();
            let extension_render_results = &self.extension_render_results;
            let streaming_index = self.streaming_index;
            let image_previews_visible = self.image_previews_visible.unwrap_or(true);
            let image_preview_cache = &mut self.image_preview_cache;
            let scroll_to_latest = std::mem::take(&mut self.transcript_scroll_to_latest);
            let mut requested_history_navigation = None;
            let mut show_transcript = |ui: &mut egui::Ui| {
                ui.horizontal(|ui| {
                    if transcript_message_count == 0 {
                        ui.small(&transcript_page_status);
                    } else {
                        if ui
                            .add_enabled(
                                history_navigation_enabled
                                    && transcript_page + 1 < transcript_page_count,
                                egui::Button::new(language::text(
                                    language,
                                    "agent_chat_history_older",
                                )),
                            )
                            .clicked()
                        {
                            requested_history_navigation = Some(TranscriptPageDirection::Older);
                        }
                        if ui
                            .add_enabled(
                                history_navigation_enabled && transcript_page > 0,
                                egui::Button::new(language::text(
                                    language,
                                    "agent_chat_history_newer",
                                )),
                            )
                            .clicked()
                        {
                            requested_history_navigation = Some(TranscriptPageDirection::Newer);
                        }
                        if ui
                            .add_enabled(
                                history_navigation_enabled && transcript_page > 0,
                                egui::Button::new(language::text(
                                    language,
                                    "agent_chat_history_latest",
                                )),
                            )
                            .clicked()
                        {
                            requested_history_navigation = Some(TranscriptPageDirection::Latest);
                        }
                        ui.small(&transcript_page_status);
                    }
                });
                let mut scroll_area = egui::ScrollArea::vertical()
                    .id_salt("agent_chat_transcript")
                    .max_height(transcript_height);
                if scroll_to_latest {
                    scroll_area = scroll_area.vertical_scroll_offset(f32::MAX);
                }
                scroll_area.stick_to_bottom(true).show(ui, |ui| {
                    if messages.is_empty() {
                        ui.weak(language::text(language, "agent_chat_empty"));
                    }
                    for (index, (message, rendered)) in messages
                        .iter()
                        .zip(rendered_messages.iter())
                        .enumerate()
                        .skip(transcript_page_start)
                        .take(transcript_page_end.saturating_sub(transcript_page_start))
                    {
                        super::material_card(ui, theme, |ui| {
                            let role_key = match message.role {
                                ChatRole::User => "agent_chat_user",
                                ChatRole::Assistant => "agent_chat_assistant",
                                ChatRole::Tool => "agent_chat_tool_output",
                                ChatRole::Extension => "agent_chat_extension",
                            };
                            ui.label(RichText::new(language::text(language, role_key)).strong());
                            ui.add_space(4.0);
                            let displayed_images = if let Some(execution) = &message.tool_execution
                            {
                                if tool_outputs_expanded {
                                    execution.images.as_slice()
                                } else {
                                    &[]
                                }
                            } else {
                                message.images.as_slice()
                            };
                            let extension_result =
                                message.extension_render.as_ref().and_then(|request| {
                                    let key =
                                        extension_render_key(current_session_id, &request.key);
                                    extension_render_results.get(&key)
                                });
                            if let Some(execution) = &message.tool_execution {
                                let status_key = match execution.status {
                                    ChatToolExecutionStatus::Running => "agent_chat_tool_running",
                                    ChatToolExecutionStatus::Completed => {
                                        "agent_chat_tool_completed"
                                    }
                                    ChatToolExecutionStatus::Failed => "agent_chat_tool_failed",
                                };
                                ui.horizontal(|ui| {
                                    if let Some(skill_name) = &execution.skill_name {
                                        let skill_label =
                                            language::text(language, "agent_chat_tool_skill");
                                        ui.label(
                                            RichText::new(format!("[{skill_label}] {skill_name}"))
                                                .strong(),
                                        );
                                    } else {
                                        ui.label(RichText::new(&execution.name).strong());
                                    }
                                    ui.weak(language::text(language, status_key));
                                });
                                if !tool_outputs_expanded && execution.skill_name.is_none() {
                                    if let Some(summary) = &execution.arguments_summary {
                                        let label = if execution.name.eq_ignore_ascii_case("bash") {
                                            "agent_chat_tool_bash_command"
                                        } else {
                                            "agent_chat_tool_arguments"
                                        };
                                        ui.weak(language::text(language, label));
                                        let prefix = if execution.name.eq_ignore_ascii_case("bash")
                                        {
                                            "$ "
                                        } else {
                                            ""
                                        };
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(format!("{prefix}{summary}"))
                                                    .monospace(),
                                            )
                                            .selectable(true),
                                        );
                                    }
                                }
                                if let Some(details) = &execution.bash_details {
                                    if let Some(milliseconds) =
                                        details.execution_ms.filter(|value| *value > 100)
                                    {
                                        ui.weak(
                                            language::text(
                                                language,
                                                "agent_chat_tool_bash_elapsed",
                                            )
                                            .replace(
                                                "{duration}",
                                                &format_bash_execution_elapsed(milliseconds),
                                            ),
                                        );
                                    }
                                    if let Some(failure_kind) = details.failure_kind {
                                        let failure_key = match failure_kind {
                                            ChatBashFailureKind::CommandFailed => {
                                                "agent_chat_tool_bash_command_failed"
                                            }
                                            ChatBashFailureKind::Cancelled => {
                                                "agent_chat_tool_bash_cancelled"
                                            }
                                            ChatBashFailureKind::Timeout => {
                                                "agent_chat_tool_bash_timeout"
                                            }
                                            ChatBashFailureKind::ToolFailed => {
                                                "agent_chat_tool_bash_tool_failed"
                                            }
                                        };
                                        ui.weak(language::text(language, failure_key));
                                    }
                                    if let Some(exit_code) =
                                        details.exit_code.filter(|code| *code != 0)
                                    {
                                        ui.weak(
                                            language::text(
                                                language,
                                                "agent_chat_tool_bash_exit_code",
                                            )
                                            .replace("{code}", &exit_code.to_string()),
                                        );
                                    }
                                    if details.output_truncated {
                                        ui.weak(language::text(
                                            language,
                                            "agent_chat_tool_bash_output_truncated",
                                        ));
                                        if let Some(path) = &details.full_output_path {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.weak(language::text(
                                                    language,
                                                    "agent_chat_tool_bash_full_output_path",
                                                ));
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(path).monospace(),
                                                    )
                                                    .selectable(true),
                                                );
                                            });
                                        }
                                    }
                                }
                                if tool_outputs_expanded {
                                    if execution.skill_name.is_none()
                                        && !execution.arguments.is_empty()
                                        && execution.arguments != "{}"
                                    {
                                        ui.weak(language::text(
                                            language,
                                            "agent_chat_tool_arguments",
                                        ));
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&execution.arguments).monospace(),
                                            )
                                            .selectable(true),
                                        );
                                    }
                                    if !execution.output.is_empty() {
                                        let output_label = if execution.skill_name.is_some() {
                                            "agent_chat_tool_skill_content"
                                        } else {
                                            "agent_chat_tool_output_label"
                                        };
                                        ui.weak(language::text(language, output_label));
                                        if execution.output_markdown {
                                            rendered.show_selectable(ui, language);
                                        } else {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&execution.output).monospace(),
                                                )
                                                .selectable(true),
                                            );
                                        }
                                    }
                                } else if execution.skill_name.is_none() {
                                    let preview = tool_output_preview(&execution.output);
                                    if !preview.is_empty() {
                                        ui.add(egui::Label::new(preview).selectable(true));
                                    }
                                }
                                if let Some(diff) = &execution.edit_diff {
                                    const COLLAPSED_DIFF_LINES: usize = 6;
                                    const EXPANDED_DIFF_LINES: usize = 40;
                                    ui.weak(language::text(language, "agent_chat_tool_edit_diff"));
                                    let limit = if tool_outputs_expanded {
                                        EXPANDED_DIFF_LINES
                                    } else {
                                        COLLAPSED_DIFF_LINES
                                    };
                                    let shown = diff.lines.len().min(limit);
                                    for line in diff.lines.iter().take(shown) {
                                        let color = match line.chars().next() {
                                            Some('+') => app_material::diff_added(theme),
                                            Some('-') => app_material::diff_removed(theme),
                                            _ => app_material::palette(theme).text_secondary,
                                        };
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(line).monospace().color(color),
                                            )
                                            .selectable(true),
                                        );
                                    }
                                    let hidden = diff.total_lines.saturating_sub(shown);
                                    if hidden > 0 {
                                        ui.weak(
                                            language::text(
                                                language,
                                                "agent_chat_tool_edit_diff_more",
                                            )
                                            .replace("{count}", &hidden.to_string()),
                                        );
                                    }
                                }
                            } else if message.role == ChatRole::Extension {
                                if let Some(result) =
                                    extension_result.filter(|result| !result.markdown)
                                {
                                    ui.add(egui::Label::new(&result.text).selectable(true));
                                } else {
                                    rendered.show_selectable(ui, language);
                                }
                            } else {
                                rendered.show_selectable(ui, language);
                            }
                            if message.role == ChatRole::Assistant
                                && thinking_blocks_visible
                                && !message.thinking.trim().is_empty()
                            {
                                ui.add_space(4.0);
                                ui.weak(language::text(
                                    language,
                                    "agent_chat_thinking_blocks_title",
                                ));
                                if let Some(thinking) = rendered_thinking_messages.get(index) {
                                    thinking.show_selectable(ui, language);
                                }
                            }
                            if !displayed_images.is_empty() {
                                ui.weak(
                                    language::text(language, "agent_chat_image_count")
                                        .replace("{count}", &displayed_images.len().to_string()),
                                );
                                if image_previews_visible && streaming_index != Some(index) {
                                    for image in displayed_images {
                                        image_preview_cache.show(
                                            ui,
                                            ImagePreviewSource::Base64 {
                                                data: &image.data,
                                                mime_type: &image.mime_type,
                                            },
                                            language,
                                        );
                                    }
                                }
                            }
                        });
                        ui.add_space(8.0);
                    }
                });
            };
            if pet_work_layout {
                if let Some(pet) = &self.extension_pet_status {
                    let available_width = ui.available_width();
                    let gap = 12.0;
                    let pet_width = 260.0_f32.min(available_width * 0.34);
                    let transcript_width = (available_width - pet_width - gap).max(0.0);
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(transcript_width, transcript_height),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| show_transcript(ui),
                        );
                        ui.add_space(gap);
                        ui.allocate_ui_with_layout(
                            egui::vec2(pet_width, transcript_height),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| crate::agent_pet_status_ui::show(ui, theme, language, pet),
                        );
                    });
                } else {
                    show_transcript(ui);
                }
            } else {
                show_transcript(ui);
            }
            drop(show_transcript);
            if transcript_copy_event_injected {
                ui.input_mut(|input| {
                    if let Some(copy_event) = input
                        .events
                        .iter()
                        .rposition(|event| matches!(event, egui::Event::Copy))
                    {
                        input.events.remove(copy_event);
                    }
                });
            }
            if let Some(navigation) = requested_history_navigation {
                self.navigate_transcript_history(navigation, language);
            }

            self.show_image_preview_selector(ui.ctx(), language);
            self.show_theme_choice_selector(ui.ctx(), language, preferences);
            self.show_tools_selector(ui.ctx(), language);
            self.show_scoped_models_selector(ui.ctx(), language);

            self.plan_todo_panel.show(ui, theme, language);
            self.show_queue_panel(ui, theme, language);
            let mut composer_enabled = self.pending_queue_submission.is_none()
                && self.oauth_busy.is_none()
                && !self.queue_restore_pending;
            let dequeue_shortcut_requested = composer_enabled
                && composer_focused
                && chat_shortcut_overlays_closed
                && !self.model_picker_requested
                && !self.thinking_picker_requested
                && self.external_editor_task.is_none()
                && self.chat_key_bindings.as_ref().is_some_and(|bindings| {
                    ui.input_mut(|input| bindings.consume_message_dequeue(input))
                });
            if dequeue_shortcut_requested {
                self.request_queue_restore();
                composer_enabled = self.pending_queue_submission.is_none()
                    && self.oauth_busy.is_none()
                    && !self.queue_restore_pending;
            }
            self.prompt_autocomplete.update(
                ui,
                composer_id,
                &self.input,
                self.workspace.as_deref(),
                self.project_trusted,
            );
            self.extension_command_autocomplete.update(
                ui,
                composer_id,
                &self.input,
                &self.extension_commands,
                &self.resources,
                language,
            );
            if composer_enabled
                && self.extension_command_autocomplete.handle_shortcuts(
                    ui,
                    composer_id,
                    &mut self.input,
                )
            {
                self.reset_prompt_history_navigation();
            }
            if composer_enabled
                && self
                    .prompt_editor
                    .handle_shortcuts(ui, composer_id, &mut self.input)
            {
                self.reset_prompt_history_navigation();
            }
            if composer_enabled
                && self
                    .prompt_autocomplete
                    .handle_shortcuts(ui, composer_id, &mut self.input)
            {
                self.reset_prompt_history_navigation();
            }
            let can_handle_chat_shortcut =
                composer_focused && self.can_manage_turn() && chat_shortcut_overlays_closed;
            let select_model_requested = can_handle_chat_shortcut
                && !self.available_models.is_empty()
                && !self.model_picker_requested
                && self
                    .chat_key_bindings
                    .as_ref()
                    .is_some_and(|bindings| ui.input_mut(|input| bindings.consume_select(input)));
            if select_model_requested {
                self.model_picker_filter.clear();
                self.provider_selection_mode = false;
                self.model_picker_requested = true;
                ui.ctx().request_repaint();
            }
            let cycle_model_direction = if can_handle_chat_shortcut {
                self.chat_key_bindings
                    .as_ref()
                    .and_then(|bindings| ui.input_mut(|input| bindings.consume_model_cycle(input)))
            } else {
                None
            };
            if let Some(direction) = cycle_model_direction {
                self.cycle_scoped_model(direction == ModelCycleDirection::Backward);
            }
            let thinking_cycle_requested = can_handle_chat_shortcut
                && self.chat_key_bindings.as_ref().is_some_and(|bindings| {
                    ui.input_mut(|input| bindings.consume_thinking_cycle(input))
                });
            if thinking_cycle_requested {
                self.cycle_thinking_level();
            }
            let thinking_toggle_requested = composer_focused
                && chat_shortcut_overlays_closed
                && !self.model_picker_requested
                && !self.thinking_visibility_override_pending
                && self.chat_key_bindings.as_ref().is_some_and(|bindings| {
                    ui.input_mut(|input| bindings.consume_thinking_toggle(input))
                });
            if thinking_toggle_requested {
                self.toggle_session_thinking_visibility();
            }
            let tool_outputs_expand_requested = chat_shortcut_overlays_closed
                && !self.model_picker_requested
                && !self.thinking_picker_requested
                && self.tool_outputs_expansion_pending.is_none()
                && self.chat_key_bindings.as_ref().is_some_and(|bindings| {
                    ui.input_mut(|input| bindings.consume_tool_outputs_expand(input))
                });
            if tool_outputs_expand_requested {
                let expanded = !self.tool_outputs_expanded;
                if self
                    .client
                    .as_ref()
                    .is_some_and(|client| client.set_tool_outputs_expanded(expanded))
                {
                    self.tool_outputs_expanded = expanded;
                    self.tool_outputs_expansion_pending = Some(expanded);
                    self.error = None;
                } else {
                    self.command_notice = Some("agent_chat_tool_output_save_failed");
                    self.error = Some(ChatFailure::Runtime);
                }
            }
            let follow_up_shortcut_requested = composer_enabled
                && composer_focused
                && chat_shortcut_overlays_closed
                && !self.model_picker_requested
                && !self.thinking_picker_requested
                && self.external_editor_task.is_none()
                && self.chat_key_bindings.as_ref().is_some_and(|bindings| {
                    ui.input_mut(|input| bindings.consume_message_follow_up(input))
                });
            let clipboard_paste_requested = composer_enabled
                && composer_focused
                && self.supports_image_input()
                && self.clipboard_paste_receiver.is_none()
                && !self.model_picker_requested
                && !self.thinking_picker_requested
                && chat_shortcut_overlays_closed
                && self.chat_key_bindings.as_ref().is_some_and(|bindings| {
                    ui.input_mut(|input| {
                        if bindings.consume_clipboard_paste_image(input) {
                            self.clipboard_paste_fallback_text =
                                bindings.consume_paste_event(input);
                            true
                        } else {
                            false
                        }
                    })
                });
            if clipboard_paste_requested {
                if !clipboard_paste::text_fallback_allowed() {
                    self.clipboard_paste_fallback_text = None;
                }
                self.clipboard_paste_session_id = Some(self.current_session_id.clone());
                self.clipboard_paste_receiver = Some(clipboard_paste::start(ui.ctx()));
            }
            let external_editor_requested = composer_enabled
                && composer_focused
                && self.ready
                && self.external_editor_task.is_none()
                && chat_shortcut_overlays_closed
                && self.chat_key_bindings.as_ref().is_some_and(|bindings| {
                    ui.input_mut(|input| bindings.consume_external_editor(input))
                });
            let message_copy_requested = chat_shortcut_overlays_closed
                && !self.model_picker_requested
                && !self.thinking_picker_requested
                && self.external_editor_task.is_none()
                && self.chat_key_bindings.as_ref().is_some_and(|bindings| {
                    ui.input_mut(|input| bindings.consume_message_copy(input))
                });
            if message_copy_requested {
                let selected_draft = if composer_focused {
                    egui::TextEdit::load_state(ui.ctx(), composer_id)
                        .and_then(|state| state.cursor.char_range())
                        .map(|range| range.as_sorted_char_range())
                        .filter(|range| {
                            range.start < range.end && range.end <= self.input.chars().count()
                        })
                        .map(|range| {
                            use egui::TextBuffer as _;
                            self.input.char_range(range).to_owned()
                        })
                } else {
                    None
                };
                if let Some(selected_draft) = selected_draft {
                    ui.ctx().copy_text(selected_draft);
                    self.command_notice = Some("agent_chat_message_copy_selection_requested");
                } else if let Some(reply) = self
                    .messages
                    .iter()
                    .rev()
                    .find(|message| message.role == ChatRole::Assistant && !message.text.is_empty())
                    .map(|message| message.text.clone())
                {
                    ui.ctx().copy_text(reply);
                    self.command_notice = Some("agent_chat_command_copy_requested");
                } else {
                    self.command_notice = Some("agent_chat_command_copy_empty");
                }
                self.error = None;
            }
            if external_editor_requested {
                self.command_notice = None;
                self.command_notice_detail = None;
                self.error = None;
                match ExternalEditorTask::start(
                    ui.ctx().clone(),
                    self.current_session_id.clone(),
                    self.input.clone(),
                ) {
                    Ok(task) => self.external_editor_task = Some(task),
                    Err(error) => {
                        self.command_notice = Some("agent_chat_external_editor_failed");
                        self.command_notice_detail = Some(safe_external_editor_detail(&error));
                    }
                }
            }
            let clipboard_paste_pending = self.clipboard_paste_receiver.is_some();
            self.extension_command_autocomplete.show(ui, language);
            self.prompt_autocomplete.show(ui, language);
            let composer_response = ui
                .add_enabled_ui(composer_enabled, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.input)
                            .id(composer_id)
                            .desired_rows(3)
                            .hint_text(language::text(language, "agent_chat_input_hint")),
                    )
                })
                .inner;
            if self.extension_editor_focus_requested && composer_response.enabled() {
                composer_response.request_focus();
                self.extension_editor_focus_requested = false;
            }
            if composer_response.changed() {
                self.queue_restore_notice = None;
                self.reset_prompt_history_navigation();
            }
            let mut can_send = false;
            self.update_extension_auto_send(ui, language);
            self.sync_editor_change(false);
            if self.external_editor_task.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak(language::text(
                        language,
                        "agent_chat_external_editor_running",
                    ));
                });
            }
            if let Some(key) = self.extension_editor_notice {
                ui.weak(language::text(language, key));
            }
            self.show_attachments(ui, language);
            if !self.attachments.is_empty() && !self.supports_image_input() {
                ui.weak(language::text(
                    language,
                    "agent_chat_image_model_unsupported",
                ));
            }
            let can_queue = self.running
                && (!self.input.trim().is_empty()
                    || !self.attachments.is_empty()
                    || !self.text_attachments.is_empty())
                && !clipboard_paste_pending
                && self.image_attachments_fit_limits()
                && (self.attachments.is_empty() || self.supports_image_input())
                && self.oauth_busy.is_none()
                && self.pending_queue_submission.is_none()
                && !self.queue_clear_pending
                && !self.queue_restore_pending;
            ui.horizontal(|ui| {
                if self.running {
                    ui.spinner();
                    ui.label(language::text(language, "agent_chat_sending"));
                    if ui
                        .button(language::text(language, "agent_chat_cancel"))
                        .clicked()
                    {
                        if let Some(client) = &self.client {
                            let _ = client.abort();
                        }
                    }
                    if ui
                        .add_enabled(
                            can_queue,
                            egui::Button::new(language::text(language, "agent_chat_steer")),
                        )
                        .clicked()
                    {
                        self.queue_message(app_agent::ChatQueueKind::Steering, language);
                    }
                    if ui
                        .add_enabled(
                            can_queue,
                            egui::Button::new(language::text(language, "agent_chat_follow_up")),
                        )
                        .clicked()
                    {
                        self.queue_message(app_agent::ChatQueueKind::FollowUp, language);
                    }
                } else {
                    can_send = (!self.input.trim().is_empty()
                        || !self.attachments.is_empty()
                        || !self.text_attachments.is_empty())
                        && !clipboard_paste_pending
                        && self.image_attachments_fit_limits()
                        && (self.attachments.is_empty() || self.supports_image_input())
                        && !self.compacting
                        && !self.exporting
                        && !self.forking
                        && !self.tree_loading
                        && !self.navigating_tree
                        && self.pending_model.is_none()
                        && self.pending_thinking_level.is_none()
                        && !self.extension_command_running
                        && self.oauth_busy.is_none()
                        && self.pending_queue_submission.is_none()
                        && !self.queue_clear_pending
                        && !self.queue_restore_pending;
                    if ui
                        .add_enabled(
                            can_send,
                            egui::Button::new(language::text(language, "agent_chat_send")),
                        )
                        .clicked()
                    {
                        self.send(language);
                    }
                }
            });
            if follow_up_shortcut_requested {
                if self.running && can_queue {
                    self.queue_message(app_agent::ChatQueueKind::FollowUp, language);
                } else if !self.running && can_send {
                    self.send(language);
                }
            }
            let send_shortcut_pressed = composer_response.has_focus()
                && can_send
                && ui.input_mut(|input| {
                    input.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)
                });
            if send_shortcut_pressed {
                self.send(language);
            }
            self.handle_double_escape(ui, composer_response.has_focus() && composer_enabled);
            if composer_response.has_focus()
                && (self.prompt_history_cursor.is_some() || !self.input.contains('\n'))
            {
                let (previous, next) = ui.input(|input| {
                    (
                        input.key_pressed(egui::Key::ArrowUp),
                        input.key_pressed(egui::Key::ArrowDown),
                    )
                });
                if previous {
                    self.navigate_prompt_history(true);
                } else if next {
                    self.navigate_prompt_history(false);
                }
            }
            ui.small(language::text(language, "agent_chat_send_shortcut_hint"));
            ui.small(language::text(language, "agent_chat_editor_shortcut_hint"));
            if clipboard_paste_pending {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak(language::text(
                        language,
                        "agent_chat_clipboard_paste_pending",
                    ));
                });
            }
            if self.pending_queue_submission.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak(language::text(language, "agent_chat_queue_submitting"));
                });
            }
            if let Some(error) = self.error {
                ui.colored_label(
                    app_material::warning(),
                    language::text(language, failure_key(error)),
                );
            }
        }
        if self.started && !self.ready && self.error.is_none() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        if self.running
            || self.compacting
            || self.exporting
            || self.forking
            || self.importing
            || self.tree_loading
            || self.navigating_tree
            || self.pending_thinking_level.is_some()
            || self.pending_queue_submission.is_some()
            || self.queue_clear_pending
            || self.durable_status_busy
            || self.durable_history_busy
            || self.oauth_busy.is_some()
        {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        if self.extension_auto_send.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        crate::agent_extension_panels_ui::render_footer_panels(
            ui,
            &self.extension_panels,
            self.extension_panels_omitted,
            language,
        );
        crate::agent_extension_panels_ui::render_anchored_panels(
            ui.ctx(),
            chat_content_rect,
            &self.extension_panels,
        );
    }

    fn ensure_started(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        self.needs_settings_reconnect = false;
        self.double_escape_action = app_agent::cli::settings::load_settings()
            .ok()
            .and_then(|settings| settings.double_escape_action)
            .map(|action| action.to_ascii_lowercase())
            .unwrap_or_else(|| "tree".to_owned());
        self.last_empty_composer_escape = None;
        let workspace = self
            .workspace
            .clone()
            .or_else(|| std::env::current_dir().ok());
        let Some(workspace) = workspace else {
            self.error = Some(ChatFailure::Startup);
            return;
        };
        let Ok(workspace) = std::fs::canonicalize(workspace) else {
            self.error = Some(ChatFailure::Startup);
            return;
        };
        self.project_trusted = match app_agent::workspace_is_trusted(&workspace) {
            Ok(trusted) => trusted,
            Err(_) => {
                self.session_errors.push((
                    "Read workspace trust",
                    "The workspace trust setting could not be read; this session will remain untrusted."
                        .to_owned(),
                ));
                false
            }
        };
        self.workspace = Some(workspace.clone());
        let repaint_context = self.egui_context.clone();
        match app_agent::start_chat_in_with_context_and_options_and_waker(
            self.target.clone(),
            workspace,
            self.project_skill_paths.clone(),
            self.project_template_paths.clone(),
            self.project_context_paths.clone(),
            app_agent::ChatStartupOptions {
                workspace_trust_decision: Some(self.project_trusted),
                request_timeout_seconds: self.request_timeout_seconds,
                no_skills: self.no_skills,
                no_prompt_templates: self.no_prompt_templates,
                no_context_files: self.no_context_files,
                no_themes: self.no_themes,
                system_prompt_override: self.system_prompt_override.clone(),
                appended_system_prompt: self.appended_system_prompt.clone(),
            },
            move || {
                if let Some(context) = &repaint_context {
                    context.request_repaint();
                }
            },
        ) {
            Ok(client) => self.client = Some(client),
            Err(error) => self.error = Some(error),
        }
    }

    fn is_ephemeral_session(&self) -> bool {
        matches!(&self.target, app_agent::ChatSessionTarget::Ephemeral)
    }

    fn can_manage_turn(&self) -> bool {
        !self.running
            && !self.resources_reloading
            && !self.compacting
            && !self.exporting
            && !self.forking
            && !self.importing
            && !self.tree_loading
            && !self.navigating_tree
            && self.pending_model.is_none()
            && self.pending_thinking_level.is_none()
            && !self.extension_command_running
            && self.oauth_busy.is_none()
            && self.pending_queue_submission.is_none()
            && !self.queue_clear_pending
            && !self.queue_restore_pending
            && self.tool_approvals.is_empty()
    }

    fn can_manage_session(&self) -> bool {
        !self.running
            && !self.compacting
            && !self.exporting
            && !self.forking
            && !self.importing
            && !self.tree_loading
            && !self.navigating_tree
            && self.pending_model.is_none()
            && self.pending_thinking_level.is_none()
            && !self.extension_command_running
            && self.oauth_busy.is_none()
            && self.pending_queue_submission.is_none()
            && !self.queue_clear_pending
            && !self.queue_restore_pending
    }

    fn handle_double_escape(&mut self, ui: &mut egui::Ui, composer_focused: bool) {
        let action = self.double_escape_action.clone();
        let action_enabled = match action.as_str() {
            "tree" => self.can_manage_turn() && !self.exporting,
            "fork" => self.can_manage_session() && !self.is_ephemeral_session(),
            _ => false,
        };
        let modal_or_operation_active = !self.ready
            || self.running
            || self.compacting
            || self.exporting
            || self.forking
            || self.importing
            || self.tree_loading
            || self.navigating_tree
            || self.resources_reloading
            || self.durable_status_busy
            || self.durable_history_busy
            || self.extension_command_running
            || self.extension_command_flow.is_some()
            || self.extension_dialog.is_some()
            || !self.tool_approvals.is_empty()
            || self.oauth_busy.is_some()
            || self.oauth_prompt.is_some()
            || self.oauth_revoke_confirmation.is_some()
            || self.pending_queue_submission.is_some()
            || self.queue_clear_pending
            || self.extension_auto_send.is_some();
        let can_handle = composer_focused
            && self.input.trim().is_empty()
            && self.attachments.is_empty()
            && self.text_attachments.is_empty()
            && action_enabled
            && !modal_or_operation_active;
        if !can_handle {
            self.last_empty_composer_escape = None;
            return;
        }
        // Use exact modifiers and count each key-down event: egui's `consume_key`
        // ignores Shift/Alt and only reports a boolean for all frame events.
        let escape_presses = ui.input_mut(|input| {
            let mut presses = 0;
            input.events.retain(|event| match event {
                egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.matches_exact(egui::Modifiers::NONE) => {
                    presses += 1;
                    false
                }
                _ => true,
            });
            presses
        });
        if escape_presses == 0 {
            return;
        }
        let now = std::time::Instant::now();
        let mut double_pressed = false;
        for _ in 0..escape_presses {
            let matches_previous = self
                .last_empty_composer_escape
                .take()
                .is_some_and(|previous| {
                    now.duration_since(previous) <= std::time::Duration::from_millis(500)
                });
            if matches_previous {
                double_pressed = true;
            } else {
                self.last_empty_composer_escape = Some(now);
            }
        }
        if !double_pressed {
            return;
        }
        match action.as_str() {
            "tree" => self.request_tree_open(),
            "fork" => self.request_fork_current_session(),
            _ => {}
        }
    }

    fn request_fork_current_session(&mut self) {
        if self
            .client
            .as_ref()
            .is_some_and(|client| client.fork_session())
        {
            self.forking = true;
            self.exported_path = None;
            self.error = None;
        } else {
            self.error = Some(ChatFailure::Runtime);
        }
    }

    fn request_tree_open(&mut self) {
        if self.tree_loaded {
            self.tree_visible = true;
        } else if self
            .client
            .as_ref()
            .is_some_and(|client| client.load_tree())
        {
            self.tree_loading = true;
            self.error = None;
        } else {
            self.error = Some(ChatFailure::Runtime);
        }
    }

    fn restart_client(&mut self) {
        self.stop_client();
        self.started = false;
        self.ready = false;
        self.needs_settings_reconnect = false;
        self.model = None;
        self.available_models.clear();
        self.oauth_providers.clear();
        self.oauth_busy = None;
        self.oauth_prompt = None;
        self.oauth_revoke_confirmation = None;
        self.oauth_notice = None;
        self.queued_messages.clear();
        self.usage_details_open_requested = false;
        self.clear_usage_details();
        self.pending_queue_submission = None;
        self.queue_clear_pending = false;
        self.queue_restore_pending = false;
        self.queue_restore_notice = None;
        self.pending_model = None;
        self.pending_thinking_level = None;
        self.tool_approvals.clear();
        self.clear_durable_views();
        self.extension_capabilities = app_agent::ChatExtensionCapabilitySummary::default();
        self.resources = app_agent::ChatResources::default();
        self.error = None;
        self.ensure_started();
    }

    pub(crate) fn mark_settings_changed(&mut self) {
        self.needs_settings_reconnect = self.client.is_some();
    }

    pub(crate) fn cancel_auto_send_when_hidden(&mut self) {
        if self.extension_auto_send.take().is_some() {
            self.extension_editor_notice = Some("agent_chat_extension_auto_send_cancelled_hidden");
        }
    }

    fn request_usage_details(&mut self) {
        self.usage_details_generation = self.usage_details_generation.saturating_add(1);
        self.usage_details = None;
        self.usage_details_error = false;
        let request_id = self.usage_details_generation;
        self.usage_details_busy = self
            .client
            .as_ref()
            .is_some_and(|client| client.load_usage_details(request_id));
        if !self.usage_details_busy {
            self.usage_details_error = true;
        }
    }

    fn clear_usage_details(&mut self) {
        self.usage_details_generation = self.usage_details_generation.saturating_add(1);
        self.usage_details = None;
        self.usage_details_busy = false;
        self.usage_details_error = false;
    }

    fn supports_image_input(&self) -> bool {
        self.model.as_ref().is_some_and(|model| {
            model
                .input
                .contains(&app_agent::ai::types::InputModality::Image)
        })
    }

    fn apply_extension_editor_text(&mut self, edit: app_agent::extensions::EditorTextEdit) {
        self.reset_prompt_history_navigation();
        let text = match edit.mode {
            app_agent::extensions::EditorTextMode::Replace => edit.text,
            app_agent::extensions::EditorTextMode::Append => {
                if self.input.is_empty() {
                    edit.text
                } else {
                    let mut combined = self.input.trim_end().to_owned();
                    combined.push(' ');
                    combined.push_str(&edit.text);
                    combined
                }
            }
        };
        if text
            .chars()
            .take(MAX_EXTENSION_EDITOR_DRAFT_CHARS.saturating_add(1))
            .count()
            > MAX_EXTENSION_EDITOR_DRAFT_CHARS
        {
            self.extension_auto_send = None;
            self.extension_editor_notice = Some("agent_chat_extension_text_too_long");
            return;
        }
        self.input = text.clone();
        self.sync_editor_change(true);
        self.extension_editor_focus_requested = true;
        self.extension_editor_notice = None;
        self.extension_auto_send = edit.auto_send_ms.and_then(|milliseconds| {
            std::time::Instant::now()
                .checked_add(std::time::Duration::from_millis(milliseconds))
                .map(|deadline| PendingExtensionAutoSend { deadline, text })
        });
        if edit.auto_send_ms.is_some() && self.extension_auto_send.is_none() {
            self.extension_editor_notice = Some("agent_chat_extension_auto_send_delay_unsupported");
        }
    }

    fn update_extension_auto_send(&mut self, ui: &mut egui::Ui, language: Language) {
        let Some(pending) = self.extension_auto_send.clone() else {
            return;
        };
        if self.input != pending.text || self.input.trim().is_empty() {
            self.extension_auto_send = None;
            return;
        }

        let keyboard_activity = ui.input(|input| {
            input.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key { pressed: true, .. }
                        | egui::Event::Text(_)
                        | egui::Event::Paste(_)
                )
            })
        });
        if keyboard_activity
            || !self.ready
            || self.running
            || self.compacting
            || self.exporting
            || self.forking
            || self.tree_loading
            || self.navigating_tree
            || self.pending_model.is_some()
            || self.pending_thinking_level.is_some()
            || self.extension_command_running
            || self.oauth_busy.is_some()
            || self.pending_queue_submission.is_some()
            || self.queue_clear_pending
            || (!self.attachments.is_empty() && !self.supports_image_input())
        {
            self.extension_auto_send = None;
            return;
        }

        let remaining = pending
            .deadline
            .saturating_duration_since(std::time::Instant::now());
        let mut cancel = false;
        ui.horizontal(|ui| {
            ui.weak(
                language::text(language, "agent_chat_extension_auto_send")
                    .replace("{seconds}", &format!("{:.1}", remaining.as_secs_f64())),
            );
            cancel = ui
                .button(language::text(
                    language,
                    "agent_chat_extension_auto_send_cancel",
                ))
                .clicked();
        });
        if cancel {
            self.extension_auto_send = None;
            return;
        }
        if remaining.is_zero() {
            self.extension_auto_send = None;
            self.send_with_extension_command(false, language);
        }
    }

    fn sync_editor_change(&mut self, from_extension: bool) {
        if self.input == self.last_editor_change_text {
            return;
        }
        self.last_editor_change_text.clone_from(&self.input);
        if self.extension_capabilities.editor_change_handlers == 0 {
            return;
        }
        let chars = self.input.chars().count();
        let empty = self.input.is_empty();
        if let Some(client) = &self.client {
            let _ = client.editor_change(chars, empty, from_extension);
        }
    }

    fn show_attachments(&mut self, ui: &mut egui::Ui, language: Language) {
        let mut add_images_clicked = false;
        let mut add_text_files_clicked = false;
        let mut remove_image_index = None;
        let mut remove_text_index = None;
        let hover_key = if self.supports_image_input() {
            "agent_chat_attachment_limit"
        } else {
            "agent_chat_image_model_unsupported"
        };
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    self.pending_queue_submission.is_none()
                        && !self.queue_restore_pending
                        && self.supports_image_input(),
                    egui::Button::new(language::text(language, "agent_chat_attach_images")),
                )
                .on_hover_text(language::text(language, hover_key))
                .clicked()
            {
                add_images_clicked = true;
            }
            if ui
                .add_enabled(
                    self.pending_queue_submission.is_none() && !self.queue_restore_pending,
                    egui::Button::new(language::text(language, "agent_chat_attach_text_files")),
                )
                .on_hover_text(language::text(language, "agent_chat_text_attachment_limit"))
                .clicked()
            {
                add_text_files_clicked = true;
            }
            for (index, attachment) in self.attachments.iter().enumerate() {
                ui.weak(
                    language::text(language, "agent_chat_attachment_chip")
                        .replace("{name}", &attachment.name)
                        .replace("{mime}", &attachment.image.mime_type)
                        .replace(
                            "{size}",
                            &format!("{:.1}", attachment.bytes_len as f64 / (1024.0 * 1024.0)),
                        ),
                );
                if ui
                    .add_enabled(
                        self.pending_queue_submission.is_none() && !self.queue_restore_pending,
                        egui::Button::new("×"),
                    )
                    .clicked()
                {
                    remove_image_index = Some(index);
                }
            }
            for (index, attachment) in self.text_attachments.iter().enumerate() {
                ui.weak(
                    language::text(language, "agent_chat_text_attachment_chip")
                        .replace("{name}", &attachment.name)
                        .replace(
                            "{size}",
                            &format!("{:.1}", attachment.bytes_len as f64 / (1024.0 * 1024.0)),
                        ),
                );
                if ui
                    .add_enabled(
                        self.pending_queue_submission.is_none() && !self.queue_restore_pending,
                        egui::Button::new("×"),
                    )
                    .clicked()
                {
                    remove_text_index = Some(index);
                }
            }
        });
        if let Some(index) = remove_image_index {
            self.attachments.remove(index);
        }
        if let Some(index) = remove_text_index {
            self.text_attachments.remove(index);
            self.text_attachment_error = false;
        }
        if add_images_clicked {
            self.add_image_attachments(language);
        }
        if add_text_files_clicked {
            self.add_text_attachments();
        }
        ui.small(language::text(language, "agent_chat_attachment_limit"));
        ui.small(language::text(language, "agent_chat_text_attachment_limit"));
        if !self.image_attachments_fit_limits() {
            ui.colored_label(
                app_material::warning(),
                language::text(language, "agent_chat_queue_restore_limits_warning"),
            );
        }
        if self.text_attachment_error {
            ui.colored_label(
                app_material::warning(),
                language::text(language, "agent_chat_text_attachment_error"),
            );
        }
    }

    fn add_image_attachments(&mut self, language: Language) {
        let paths = rfd::FileDialog::new()
            .add_filter(
                language::text(language, "agent_chat_image_filter"),
                &["png", "jpg", "jpeg", "gif", "webp", "bmp"],
            )
            .pick_files();
        let Some(paths) = paths else {
            return;
        };
        let available_slots = MAX_CHAT_IMAGES.saturating_sub(self.attachments.len());
        let mut rejected = paths.len() > available_slots;
        let mut total_bytes = self
            .attachments
            .iter()
            .map(|attachment| attachment.bytes_len)
            .sum::<usize>();
        for path in paths.into_iter().take(available_slots) {
            let Some(attachment) = clipboard_paste::image_attachment_from_path(&path) else {
                rejected = true;
                continue;
            };
            if total_bytes.saturating_add(attachment.bytes_len) > MAX_CHAT_IMAGE_TOTAL_BYTES {
                rejected = true;
                continue;
            }
            total_bytes += attachment.bytes_len;
            self.attachments.push(attachment);
        }
        if rejected {
            self.error = Some(ChatFailure::Attachment);
        } else {
            self.error = None;
        }
    }

    fn add_text_attachments(&mut self) {
        let Some(paths) = rfd::FileDialog::new().pick_files() else {
            return;
        };
        let available_slots = MAX_CHAT_TEXT_FILES.saturating_sub(self.text_attachments.len());
        let mut rejected = paths.len() > available_slots;
        let mut total_bytes = self
            .text_attachments
            .iter()
            .map(|attachment| attachment.bytes_len)
            .sum::<usize>();
        for path in paths.into_iter().take(available_slots) {
            let Ok(metadata) = std::fs::metadata(&path) else {
                rejected = true;
                continue;
            };
            if !metadata.is_file() || metadata.len() > MAX_CHAT_TEXT_FILE_BYTES as u64 {
                rejected = true;
                continue;
            }
            let Ok(file) = std::fs::File::open(&path) else {
                rejected = true;
                continue;
            };
            let mut bytes = Vec::with_capacity(metadata.len() as usize);
            if file
                .take(MAX_CHAT_TEXT_FILE_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
                .is_err()
                || bytes.len() > MAX_CHAT_TEXT_FILE_BYTES
                || total_bytes.saturating_add(bytes.len()) > MAX_CHAT_TEXT_TOTAL_BYTES
            {
                rejected = true;
                continue;
            }
            let bytes_len = bytes.len();
            let Ok(content) = String::from_utf8(bytes) else {
                rejected = true;
                continue;
            };
            if content.contains('\0') {
                rejected = true;
                continue;
            }
            let Some(name) = path.file_name().map(|name| {
                name.to_string_lossy()
                    .chars()
                    .filter(|character| !character.is_control())
                    .take(256)
                    .collect::<String>()
            }) else {
                rejected = true;
                continue;
            };
            if name.is_empty() {
                rejected = true;
                continue;
            }
            total_bytes += bytes_len;
            self.text_attachments.push(ChatTextAttachment {
                name,
                content,
                bytes_len,
            });
        }
        self.text_attachment_error = rejected;
    }

    fn show_resources(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        can_invoke: bool,
    ) {
        let resources = self.resources.clone();
        let mut invocation = None;
        let mut reload_resources = false;
        let open_requested = std::mem::take(&mut self.resources_open_requested);
        egui::CollapsingHeader::new(language::text(language, "agent_chat_resources"))
            .id_salt("agent_chat_resources")
            .default_open(false)
            .open(open_requested.then_some(true))
            .show(ui, |ui| {
                ui.small(language::text(language, "agent_chat_resources_description"));
                if ui
                    .add_enabled(
                        can_invoke && !self.resources_reloading,
                        egui::Button::new(language::text(language, "agent_chat_resource_reload")),
                    )
                    .clicked()
                {
                    reload_resources = true;
                }
                if self.resources_reloading {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak(language::text(language, "agent_chat_resource_reloading"));
                    });
                }
                if self.resource_reload_rejected {
                    ui.colored_label(
                        app_material::warning(),
                        language::text(language, "agent_chat_resource_reload_idle_only"),
                    );
                }
                if let Some(result) = &self.resource_reload_result {
                    let status_key = if result.had_errors {
                        "agent_chat_resource_reload_failed"
                    } else if result.had_warnings {
                        "agent_chat_resource_reload_warning"
                    } else {
                        "agent_chat_resource_reload_complete"
                    };
                    ui.colored_label(
                        if result.had_errors || result.had_warnings {
                            app_material::warning()
                        } else {
                            app_material::success()
                        },
                        language::text(language, status_key)
                            .replace("{extensions}", &result.extension_count.to_string())
                            .replace("{skills}", &result.skill_count.to_string())
                            .replace("{templates}", &result.template_count.to_string()),
                    );
                    if !result.details.is_empty() || !result.loader_diagnostics.is_empty() {
                        ui.collapsing(
                            language::text(language, "agent_chat_resource_reload_details"),
                            |ui| {
                                for detail in &result.details {
                                    ui.small(detail);
                                }
                                for diagnostic in &result.loader_diagnostics {
                                    let label_key = match diagnostic.kind {
                                        app_agent::ChatExtensionDiagnosticKind::Warning => {
                                            "agent_chat_extension_diagnostic_warning"
                                        }
                                        app_agent::ChatExtensionDiagnosticKind::Unsupported => {
                                            "agent_chat_extension_diagnostic_unsupported"
                                        }
                                    };
                                    ui.horizontal_wrapped(|ui| {
                                        ui.weak(language::text(language, label_key));
                                        ui.label(&diagnostic.message);
                                    });
                                }
                            },
                        );
                    }
                }
                if resources.skills.is_empty()
                    && resources.prompt_templates.is_empty()
                    && resources.context_files.is_empty()
                {
                    ui.weak(language::text(language, "agent_chat_resources_empty"));
                    return;
                }
                if !resources.skills.is_empty() {
                    super::material_card(ui, theme, |ui| {
                        ui.label(
                            RichText::new(language::text(language, "agent_chat_skills")).strong(),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.resource_instructions).hint_text(
                                language::text(language, "agent_chat_skill_instructions_hint"),
                            ),
                        );
                        for skill in &resources.skills {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&skill.name).strong());
                                    if !skill.description.is_empty() {
                                        ui.small(&skill.description);
                                    }
                                });
                                if ui
                                    .add_enabled(
                                        can_invoke,
                                        egui::Button::new(language::text(
                                            language,
                                            "agent_chat_resource_invoke",
                                        )),
                                    )
                                    .clicked()
                                {
                                    invocation =
                                        Some(ResourceInvocation::Skill(skill.name.clone()));
                                }
                            });
                        }
                    });
                }
                if !resources.prompt_templates.is_empty() {
                    super::material_card(ui, theme, |ui| {
                        ui.label(
                            RichText::new(language::text(language, "agent_chat_templates"))
                                .strong(),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.template_arguments).hint_text(
                                language::text(language, "agent_chat_template_arguments_hint"),
                            ),
                        );
                        for template in &resources.prompt_templates {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(&template.name).strong());
                                    if let Some(description) = &template.description {
                                        if !description.is_empty() {
                                            ui.small(description);
                                        }
                                    }
                                });
                                if ui
                                    .add_enabled(
                                        can_invoke,
                                        egui::Button::new(language::text(
                                            language,
                                            "agent_chat_resource_invoke",
                                        )),
                                    )
                                    .clicked()
                                {
                                    invocation =
                                        Some(ResourceInvocation::Template(template.name.clone()));
                                }
                            });
                        }
                    });
                }
                if !resources.context_files.is_empty() {
                    super::material_card(ui, theme, |ui| {
                        ui.label(
                            RichText::new(language::text(language, "agent_chat_context_sources"))
                                .strong(),
                        );
                        for path in resources.context_files.iter().take(128) {
                            ui.small(path);
                        }
                        if resources.context_files.len() > 128 {
                            ui.weak(
                                language::text(language, "agent_chat_context_sources_more")
                                    .replace(
                                        "{count}",
                                        &(resources.context_files.len() - 128).to_string(),
                                    ),
                            );
                        }
                    });
                }
            });
        if reload_resources {
            self.request_resource_reload();
        }
        match invocation {
            Some(ResourceInvocation::Skill(name)) => {
                let instructions = self.resource_instructions.trim().to_owned();
                if self
                    .client
                    .as_ref()
                    .is_some_and(|client| client.invoke_skill(name, instructions))
                {
                    self.running = true;
                    self.streaming_index = None;
                    self.retry_available = false;
                    self.error = None;
                } else {
                    self.error = Some(ChatFailure::Runtime);
                }
            }
            Some(ResourceInvocation::Template(name)) => {
                let arguments = self
                    .template_arguments
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect();
                if self
                    .client
                    .as_ref()
                    .is_some_and(|client| client.invoke_template(name, arguments))
                {
                    self.running = true;
                    self.streaming_index = None;
                    self.retry_available = false;
                    self.error = None;
                } else {
                    self.error = Some(ChatFailure::Runtime);
                }
            }
            None => {}
        }
    }

    fn request_resource_reload(&mut self) {
        if !self.can_manage_turn() {
            self.resource_reload_rejected = true;
            self.error = None;
            return;
        }
        if self
            .client
            .as_ref()
            .is_some_and(app_agent::ChatClient::reload_resources)
        {
            self.resources_reloading = true;
            self.resource_reload_rejected = false;
            self.resource_reload_result = None;
            self.error = None;
        } else {
            self.error = Some(ChatFailure::Runtime);
        }
    }

    fn show_workspace_controls(&mut self, ui: &mut egui::Ui, language: Language, can_change: bool) {
        let mut choose_workspace = false;
        let mut trust_changed = false;
        let mut project_trusted = self.project_trusted;
        let mut choose_skill_files = false;
        let mut choose_template_files = false;
        let mut choose_context_files = false;
        let mut remove_skill = None;
        let mut remove_template = None;
        let mut remove_context = None;
        ui.horizontal(|ui| {
            ui.label(language::text(language, "agent_chat_workspace"));
            if let Some(workspace) = &self.workspace {
                ui.small(workspace.to_string_lossy());
            }
            if ui
                .add_enabled(
                    can_change,
                    egui::Button::new(language::text(language, "agent_chat_workspace_choose")),
                )
                .clicked()
            {
                choose_workspace = true;
            }
        });
        let workspace_text = self
            .workspace
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();
        ui.small(
            language::text(language, "agent_chat_read_scope_notice")
                .replace("{workspace}", &workspace_text),
        );
        if !self.is_ephemeral_session() {
            ui.small(language::text(language, "agent_chat_durable_notice"));
            self.show_durable_status(ui, language, can_change);
            ui.small(language::text(language, "agent_chat_durable_status_hint"));
            self.show_durable_history(ui, language, can_change);
        }
        ui.small(
            language::text(language, "agent_chat_project_resource_notice")
                .replace("{workspace}", &workspace_text),
        );
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    can_change,
                    egui::Checkbox::new(
                        &mut project_trusted,
                        language::text(language, "agent_chat_trust_workspace"),
                    ),
                )
                .changed()
            {
                trust_changed = true;
            }
        });
        ui.small(language::text(
            language,
            "agent_chat_trust_workspace_notice",
        ));
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    can_change,
                    egui::Button::new(language::text(language, "agent_chat_project_skill_add")),
                )
                .clicked()
            {
                choose_skill_files = true;
            }
            if ui
                .add_enabled(
                    can_change,
                    egui::Button::new(language::text(language, "agent_chat_project_template_add")),
                )
                .clicked()
            {
                choose_template_files = true;
            }
            if ui
                .add_enabled(
                    can_change,
                    egui::Button::new(language::text(language, "agent_chat_project_context_add")),
                )
                .clicked()
            {
                choose_context_files = true;
            }
        });
        if !self.project_skill_paths.is_empty() {
            ui.collapsing(
                language::text(language, "agent_chat_project_skills"),
                |ui| {
                    for (index, path) in self.project_skill_paths.iter().enumerate() {
                        ui.horizontal_wrapped(|ui| {
                            ui.small(path.to_string_lossy());
                            if ui
                                .add_enabled(
                                    can_change,
                                    egui::Button::new(language::text(
                                        language,
                                        "agent_chat_project_resource_remove",
                                    )),
                                )
                                .clicked()
                            {
                                remove_skill = Some(index);
                            }
                        });
                    }
                },
            );
        }
        if !self.project_template_paths.is_empty() {
            ui.collapsing(
                language::text(language, "agent_chat_project_templates"),
                |ui| {
                    for (index, path) in self.project_template_paths.iter().enumerate() {
                        ui.horizontal_wrapped(|ui| {
                            ui.small(path.to_string_lossy());
                            if ui
                                .add_enabled(
                                    can_change,
                                    egui::Button::new(language::text(
                                        language,
                                        "agent_chat_project_resource_remove",
                                    )),
                                )
                                .clicked()
                            {
                                remove_template = Some(index);
                            }
                        });
                    }
                },
            );
        }
        if !self.project_context_paths.is_empty() {
            ui.collapsing(
                language::text(language, "agent_chat_project_context_files"),
                |ui| {
                    for (index, path) in self.project_context_paths.iter().enumerate() {
                        ui.horizontal_wrapped(|ui| {
                            ui.small(path.to_string_lossy());
                            if ui
                                .add_enabled(
                                    can_change,
                                    egui::Button::new(language::text(
                                        language,
                                        "agent_chat_project_resource_remove",
                                    )),
                                )
                                .clicked()
                            {
                                remove_context = Some(index);
                            }
                        });
                    }
                },
            );
        }
        if let Some(index) = remove_skill {
            self.project_skill_paths.remove(index);
            self.restart_client();
            return;
        }
        if let Some(index) = remove_template {
            self.project_template_paths.remove(index);
            self.restart_client();
            return;
        }
        if let Some(index) = remove_context {
            self.project_context_paths.remove(index);
            self.restart_client();
            return;
        }
        if choose_workspace {
            let mut picker = rfd::FileDialog::new();
            if let Some(workspace) = &self.workspace {
                picker = picker.set_directory(workspace);
            }
            let Some(workspace) = picker.pick_folder() else {
                return;
            };
            let Ok(workspace) = std::fs::canonicalize(workspace) else {
                self.error = Some(ChatFailure::Startup);
                return;
            };
            if !workspace.is_dir() {
                self.error = Some(ChatFailure::Startup);
                return;
            }
            if self.workspace.as_ref() == Some(&workspace) {
                return;
            }
            self.workspace = Some(workspace);
            self.project_skill_paths.clear();
            self.project_template_paths.clear();
            self.project_context_paths.clear();
            self.restart_client();
            return;
        }
        if trust_changed {
            if let Some(workspace) = self.workspace.as_ref() {
                match app_agent::set_workspace_trust(workspace, project_trusted) {
                    Ok(()) => {
                        self.project_trusted = project_trusted;
                        self.restart_client();
                    }
                    Err(_) => {
                        self.session_errors.push((
                            "Save workspace trust",
                            "The workspace trust setting could not be saved; its previous value remains in effect."
                                .to_owned(),
                        ));
                        self.error = Some(ChatFailure::Configuration);
                    }
                }
            }
            return;
        }
        if choose_skill_files {
            self.choose_project_resource_files(ProjectResourceKind::Skill);
        } else if choose_template_files {
            self.choose_project_resource_files(ProjectResourceKind::Template);
        } else if choose_context_files {
            self.choose_project_resource_files(ProjectResourceKind::Context);
        }
    }

    fn show_durable_status(&mut self, ui: &mut egui::Ui, language: Language, can_change: bool) {
        let mut request_status = false;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    can_change && !self.durable_status_busy && self.client.is_some(),
                    egui::Button::new(language::text(language, "agent_chat_durable_status_load")),
                )
                .clicked()
            {
                request_status = true;
            }
            if self.durable_status_busy {
                ui.spinner();
                ui.weak(language::text(
                    language,
                    "agent_chat_durable_status_loading",
                ));
            }
            if self.durable_status_error {
                ui.colored_label(
                    app_material::warning(),
                    language::text(language, "agent_chat_durable_status_error"),
                );
            }
        });

        if request_status {
            self.invalidate_durable_status();
            self.durable_status_busy = self.client.as_ref().is_some_and(|client| {
                client.inspect_durable_status(self.durable_status_generation)
            });
            self.durable_status_error = !self.durable_status_busy;
        }

        let Some(response) = self.durable_status.as_ref() else {
            return;
        };
        egui::CollapsingHeader::new(language::text(language, "agent_chat_durable_status_title"))
            .default_open(true)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(240.0)
                    .show(ui, |ui| {
                        let snapshot = response.get("state").unwrap_or(response);
                        let control = snapshot.get("state").unwrap_or(snapshot);
                        if let Some(scope) = snapshot.get("scope") {
                            if let Some(session_id) =
                                scope.get("sessionId").and_then(serde_json::Value::as_str)
                            {
                                ui.small(format!(
                                    "{}: {session_id}",
                                    language::text(language, "agent_chat_durable_status_session")
                                ));
                            }
                            if let Some(lane) =
                                scope.get("lane").and_then(serde_json::Value::as_str)
                            {
                                ui.small(format!(
                                    "{}: {lane}",
                                    language::text(language, "agent_chat_durable_status_lane")
                                ));
                            }
                        }
                        if let Some(revision) = control.get("revision") {
                            ui.label(format!(
                                "{}: {revision}",
                                language::text(language, "agent_chat_durable_status_revision")
                            ));
                        }
                        ui.strong(language::text(
                            language,
                            "agent_chat_durable_status_workflow",
                        ));
                        match control.get("workflow") {
                            Some(workflow) if workflow.is_object() => {
                                if let Some(name) =
                                    workflow.get("name").and_then(serde_json::Value::as_str)
                                {
                                    ui.label(name);
                                }
                                if let Some(status) =
                                    workflow.get("status").and_then(serde_json::Value::as_str)
                                {
                                    ui.small(durable_status_label(language, status));
                                }
                                if let Some(reason) =
                                    workflow.get("reason").and_then(serde_json::Value::as_str)
                                {
                                    ui.label(reason);
                                }
                                let steps =
                                    workflow.get("steps").and_then(serde_json::Value::as_array);
                                if let Some(steps) = steps {
                                    for step in steps {
                                        let title = step
                                            .get("title")
                                            .and_then(serde_json::Value::as_str)
                                            .unwrap_or_default();
                                        let status = step
                                            .get("status")
                                            .and_then(serde_json::Value::as_str)
                                            .unwrap_or_default();
                                        ui.label(format!(
                                            "• {title} — {}",
                                            durable_status_label(language, status)
                                        ));
                                        if let Some(note) =
                                            step.get("note").and_then(serde_json::Value::as_str)
                                        {
                                            ui.small(note);
                                        }
                                    }
                                }
                            }
                            _ => {
                                ui.small(language::text(
                                    language,
                                    "agent_chat_durable_status_no_workflow",
                                ));
                            }
                        }
                        ui.add_space(4.0);
                        ui.strong(language::text(language, "agent_chat_durable_status_queue"));
                        match control.get("queue").and_then(serde_json::Value::as_array) {
                            Some(items) if !items.is_empty() => {
                                for item in items {
                                    let id = item
                                        .get("id")
                                        .and_then(serde_json::Value::as_str)
                                        .unwrap_or_default();
                                    let status = item
                                        .get("status")
                                        .and_then(serde_json::Value::as_str)
                                        .unwrap_or_default();
                                    let content = item
                                        .get("text")
                                        .and_then(serde_json::Value::as_str)
                                        .unwrap_or_default();
                                    ui.label(format!(
                                        "{id} · {}",
                                        durable_status_label(language, status)
                                    ));
                                    ui.small(content);
                                    if let Some(note) = item
                                        .get("note")
                                        .and_then(serde_json::Value::as_str)
                                        .filter(|note| !note.is_empty())
                                    {
                                        ui.small(note);
                                    }
                                }
                            }
                            _ => {
                                ui.small(language::text(
                                    language,
                                    "agent_chat_durable_status_queue_empty",
                                ));
                            }
                        }
                    });
            });
    }

    fn show_durable_history(&mut self, ui: &mut egui::Ui, language: Language, can_change: bool) {
        let mut refresh = false;
        let mut load_more = false;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    can_change && !self.durable_history_busy && self.client.is_some(),
                    egui::Button::new(language::text(
                        language,
                        if self.durable_history_loaded {
                            "agent_chat_durable_history_refresh"
                        } else {
                            "agent_chat_durable_history_load"
                        },
                    )),
                )
                .clicked()
            {
                refresh = true;
            }
            if self.durable_history_loaded
                && self.durable_history_cursor.is_some()
                && ui
                    .add_enabled(
                        can_change && !self.durable_history_busy && self.client.is_some(),
                        egui::Button::new(language::text(
                            language,
                            "agent_chat_durable_history_load_more",
                        )),
                    )
                    .clicked()
            {
                load_more = true;
            }
            if self.durable_history_busy {
                ui.spinner();
                ui.weak(language::text(
                    language,
                    "agent_chat_durable_history_loading",
                ));
            }
            if self.durable_history_error {
                ui.colored_label(
                    app_material::warning(),
                    language::text(language, "agent_chat_durable_history_error"),
                );
            }
        });
        ui.small(language::text(language, "agent_chat_durable_history_hint"));

        if refresh {
            self.invalidate_durable_history();
            self.durable_history_busy = self.client.as_ref().is_some_and(|client| {
                client.load_durable_runs(self.durable_history_generation, None)
            });
            self.durable_history_error = !self.durable_history_busy;
        } else if load_more {
            let cursor = self.durable_history_cursor.clone();
            self.durable_history_generation = self.durable_history_generation.wrapping_add(1);
            self.durable_history_error = false;
            self.durable_history_busy = self.client.as_ref().is_some_and(|client| {
                client.load_durable_runs(self.durable_history_generation, cursor)
            });
            self.durable_history_error = !self.durable_history_busy;
        }

        if !self.durable_history_loaded {
            return;
        }
        egui::CollapsingHeader::new(language::text(language, "agent_chat_durable_history_title"))
            .default_open(true)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(220.0)
                    .show(ui, |ui| {
                        ui.small(
                            language::text(language, "agent_chat_durable_history_scanned").replace(
                                "{count}",
                                &self.durable_history_scanned_records.to_string(),
                            ),
                        );
                        if self.durable_history_unavailable_runs > 0 {
                            ui.colored_label(
                                app_material::warning(),
                                language::text(language, "agent_chat_durable_history_unavailable")
                                    .replace(
                                        "{count}",
                                        &self.durable_history_unavailable_runs.to_string(),
                                    ),
                            );
                        }
                        if self.durable_history.is_empty() {
                            ui.small(language::text(
                                language,
                                "agent_chat_durable_history_no_runs",
                            ));
                        }
                        for run in &self.durable_history {
                            let id = run
                                .get("id")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or_default();
                            let status = run
                                .get("status")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or_default();
                            ui.label(format!("{id} · {}", durable_status_label(language, status)));
                            if let Some(sequence) = run.get("startedSeq") {
                                ui.small(
                                    language::text(language, "agent_chat_durable_history_started")
                                        .replace("{seq}", &sequence.to_string()),
                                );
                            }
                            if let Some(sequence) = run.get("finishedSeq").filter(|v| !v.is_null())
                            {
                                ui.small(
                                    language::text(language, "agent_chat_durable_history_finished")
                                        .replace("{seq}", &sequence.to_string()),
                                );
                            }
                        }
                    });
            });
    }

    fn invalidate_durable_status(&mut self) {
        self.durable_status_generation = self.durable_status_generation.wrapping_add(1);
        self.durable_status = None;
        self.durable_status_busy = false;
        self.durable_status_error = false;
    }

    fn invalidate_durable_history(&mut self) {
        self.durable_history_generation = self.durable_history_generation.wrapping_add(1);
        self.durable_history.clear();
        self.durable_history_cursor = None;
        self.durable_history_scanned_records = 0;
        self.durable_history_unavailable_runs = 0;
        self.durable_history_loaded = false;
        self.durable_history_busy = false;
        self.durable_history_error = false;
    }

    fn clear_durable_views(&mut self) {
        self.invalidate_durable_status();
        self.invalidate_durable_history();
    }

    fn choose_project_resource_files(&mut self, kind: ProjectResourceKind) {
        let Some(workspace) = self.workspace.clone() else {
            self.error = Some(ChatFailure::Startup);
            return;
        };
        let picker = rfd::FileDialog::new()
            .add_filter("Markdown", &["md"])
            .set_directory(&workspace);
        let Some(paths) = picker.pick_files() else {
            return;
        };
        let mut skill_paths = self.project_skill_paths.clone();
        let mut template_paths = self.project_template_paths.clone();
        let mut context_paths = self.project_context_paths.clone();
        match kind {
            ProjectResourceKind::Skill => skill_paths.extend(paths),
            ProjectResourceKind::Template => template_paths.extend(paths),
            ProjectResourceKind::Context => context_paths.extend(paths),
        }
        match app_agent::validate_project_resource_paths_with_context(
            &workspace,
            &skill_paths,
            &template_paths,
            &context_paths,
        ) {
            Ok((skill_paths, template_paths, context_paths)) => {
                self.project_skill_paths = skill_paths;
                self.project_template_paths = template_paths;
                self.project_context_paths = context_paths;
                self.restart_client();
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn show_tool_approvals(&mut self, ui: &mut egui::Ui, theme: ThemeMode, language: Language) {
        if self.tool_approvals.is_empty() {
            return;
        }
        let approvals = self.tool_approvals.clone();
        let mut decisions = Vec::new();
        super::material_card(ui, theme, |ui| {
            ui.label(
                RichText::new(language::text(language, "agent_chat_tool_approval_title")).strong(),
            );
            for approval in &approvals {
                ui.separator();
                let tool_label = if approval.tool_name == "durable_history" {
                    language::text(language, "agent_chat_durable_history_approval_name")
                } else {
                    &approval.tool_name
                };
                ui.label(
                    language::text(language, "agent_chat_tool_approval_operation")
                        .replace("{tool}", tool_label),
                );
                ui.small(
                    language::text(language, "agent_chat_tool_approval_target")
                        .replace("{path}", &approval.target_path),
                );
                let impact_key = match approval.tool_name.as_str() {
                    "write" => Some("agent_chat_tool_approval_write_impact"),
                    "edit" => Some("agent_chat_tool_approval_edit_impact"),
                    "bash" => Some("agent_chat_tool_approval_bash_impact"),
                    "powershell" => Some("agent_chat_tool_approval_powershell_impact"),
                    "durable" => Some("agent_chat_tool_approval_durable_impact"),
                    "durable_history" => Some("agent_chat_tool_approval_durable_history_impact"),
                    "docs" => Some("agent_chat_tool_approval_docs_impact"),
                    _ => Some("agent_chat_tool_approval_extension_impact"),
                };
                if let Some(impact_key) = impact_key {
                    ui.small(language::text(language, impact_key));
                }
                egui::ScrollArea::vertical()
                    .id_salt(("agent_chat_tool_approval", &approval.id))
                    .max_height(96.0)
                    .show(ui, |ui| {
                        ui.monospace(&approval.arguments);
                    });
                ui.horizontal(|ui| {
                    if ui
                        .button(language::text(language, "agent_chat_tool_approval_allow"))
                        .clicked()
                    {
                        decisions.push((approval.id.clone(), true));
                    }
                    if ui
                        .button(language::text(language, "agent_chat_tool_approval_deny"))
                        .clicked()
                    {
                        decisions.push((approval.id.clone(), false));
                    }
                });
            }
        });
        for (id, approved) in decisions {
            if self
                .client
                .as_ref()
                .is_some_and(|client| client.resolve_tool_approval(id.clone(), approved))
            {
                self.tool_approvals.retain(|request| request.id != id);
            }
        }
    }

    fn show_queue_panel(&mut self, ui: &mut egui::Ui, theme: ThemeMode, language: Language) {
        if self.queued_messages.is_empty()
            && !self.queue_clear_pending
            && !self.queue_restore_pending
            && self.queue_restore_notice.is_none()
        {
            return;
        }
        let mut clear_clicked = false;
        let mut restore_clicked = false;
        let can_clear = !self.queued_messages.is_empty()
            && self.pending_queue_submission.is_none()
            && !self.queue_clear_pending
            && !self.queue_restore_pending
            && self.oauth_busy.is_none();
        let can_restore = !self.queued_messages.is_empty()
            && self.pending_queue_submission.is_none()
            && !self.queue_clear_pending
            && !self.queue_restore_pending
            && self.oauth_busy.is_none()
            && self.external_editor_task.is_none();
        super::material_card(ui, theme, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(language::text(language, "agent_chat_queue_title")).strong(),
                );
                if ui
                    .add_enabled(
                        can_restore,
                        egui::Button::new(language::text(language, "agent_chat_queue_restore")),
                    )
                    .clicked()
                {
                    restore_clicked = true;
                }
                if ui
                    .add_enabled(
                        can_clear,
                        egui::Button::new(language::text(language, "agent_chat_queue_clear")),
                    )
                    .clicked()
                {
                    clear_clicked = true;
                }
                if self.queue_clear_pending {
                    ui.spinner();
                    ui.weak(language::text(language, "agent_chat_queue_clearing"));
                }
                if self.queue_restore_pending {
                    ui.spinner();
                    ui.weak(language::text(language, "agent_chat_queue_restoring"));
                }
            });
            if let Some(notice) = self.queue_restore_notice {
                match notice {
                    QueueRestoreNotice::Empty => {
                        ui.weak(language::text(language, "agent_chat_queue_restore_empty"));
                    }
                    QueueRestoreNotice::Restored(count) => {
                        ui.weak(
                            language::text(language, "agent_chat_queue_restore_complete")
                                .replace("{count}", &count.to_string()),
                        );
                    }
                }
            }
            egui::ScrollArea::vertical()
                .id_salt("agent_chat_pending_queue")
                .max_height(96.0)
                .show(ui, |ui| {
                    for message in &self.queued_messages {
                        let kind_key = match message.kind {
                            app_agent::ChatQueueKind::Steering => "agent_chat_queue_steering",
                            app_agent::ChatQueueKind::FollowUp => "agent_chat_queue_follow_up",
                        };
                        ui.horizontal_wrapped(|ui| {
                            ui.weak(language::text(language, kind_key));
                            if message.text.trim().is_empty() {
                                ui.label(language::text(
                                    language,
                                    "agent_chat_queue_attachment_only",
                                ));
                            } else {
                                ui.label(&message.text);
                            }
                            if message.image_count > 0 {
                                ui.weak(
                                    language::text(language, "agent_chat_queue_images")
                                        .replace("{count}", &message.image_count.to_string()),
                                );
                            }
                        });
                    }
                });
        });
        if restore_clicked {
            self.request_queue_restore();
        }
        if clear_clicked {
            if self
                .client
                .as_ref()
                .is_some_and(|client| client.clear_queue())
            {
                self.queue_clear_pending = true;
                self.queue_restore_notice = None;
                self.error = None;
            } else {
                self.error = Some(ChatFailure::Runtime);
            }
        }
    }

    fn request_queue_restore(&mut self) {
        if self.queue_restore_pending
            || self.queue_clear_pending
            || self.pending_queue_submission.is_some()
            || self.oauth_busy.is_some()
            || self.external_editor_task.is_some()
        {
            return;
        }
        if self
            .client
            .as_ref()
            .is_some_and(|client| client.dequeue_queue())
        {
            self.queue_restore_pending = true;
            self.queue_restore_notice = None;
            self.error = None;
        } else {
            self.error = Some(ChatFailure::Runtime);
        }
    }

    fn image_attachments_fit_limits(&self) -> bool {
        self.attachments.len() <= MAX_CHAT_IMAGES
            && self
                .attachments
                .iter()
                .all(|attachment| attachment.bytes_len <= MAX_CHAT_IMAGE_BYTES)
            && self
                .attachments
                .iter()
                .map(|attachment| attachment.bytes_len)
                .fold(0_usize, usize::saturating_add)
                <= MAX_CHAT_IMAGE_TOTAL_BYTES
    }

    fn queue_message(&mut self, kind: app_agent::ChatQueueKind, language: Language) {
        if self.pending_queue_submission.is_some() {
            return;
        }
        if !self.image_attachments_fit_limits() {
            self.error = Some(ChatFailure::Attachment);
            return;
        }
        self.extension_auto_send = None;
        self.queue_restore_notice = None;
        let draft_text = self.input.trim().to_owned();
        if draft_text.is_empty() && self.attachments.is_empty() && self.text_attachments.is_empty()
        {
            return;
        }
        if !self.attachments.is_empty() || !self.text_attachments.is_empty() {
            if let Some(command @ (ChatSlashCommand::Login(_) | ChatSlashCommand::Logout(_))) =
                chat_slash_command_invocation(
                    &self.input,
                    &self.extension_commands,
                    &self.resources,
                )
            {
                self.command_notice = None;
                self.command_notice_detail = None;
                self.command_markdown = None;
                self.dispatch_chat_slash_command(command, language);
                self.input.clear();
                self.sync_editor_change(false);
                self.reset_prompt_history_navigation();
                return;
            }
        }
        if self.attachments.is_empty() && self.text_attachments.is_empty() {
            if let Some(
                command @ (ChatSlashCommand::Tools
                | ChatSlashCommand::Images
                | ChatSlashCommand::Theme(_)
                | ChatSlashCommand::UnknownTheme(_)
                | ChatSlashCommand::Trust(_)
                | ChatSlashCommand::InvalidTrust
                | ChatSlashCommand::Login(_)
                | ChatSlashCommand::Logout(_)
                | ChatSlashCommand::Skills
                | ChatSlashCommand::UnknownSkill(_)
                | ChatSlashCommand::Skill { .. }
                | ChatSlashCommand::Help
                | ChatSlashCommand::Hotkeys
                | ChatSlashCommand::ScopedModels
                | ChatSlashCommand::History(_)
                | ChatSlashCommand::InvalidHistoryArguments),
            ) = chat_slash_command_invocation(
                &self.input,
                &self.extension_commands,
                &self.resources,
            ) {
                self.extension_editor_notice = None;
                self.command_notice = None;
                self.command_notice_detail = None;
                self.command_markdown = None;
                self.dispatch_chat_slash_command(command, language);
                self.input.clear();
                self.sync_editor_change(true);
                self.reset_prompt_history_navigation();
                return;
            }
        }
        let text = prompt_with_text_attachments(&draft_text, &self.text_attachments);
        let images = self
            .attachments
            .iter()
            .map(|attachment| attachment.image.clone())
            .collect();
        let sent = self.client.as_ref().is_some_and(|client| match kind {
            app_agent::ChatQueueKind::Steering => client.steer(text.clone(), images),
            app_agent::ChatQueueKind::FollowUp => client.follow_up(text.clone(), images),
        });
        if sent {
            self.extension_editor_notice = None;
            self.pending_queue_submission = Some(PendingQueueSubmission {
                kind,
                submitted_text: text,
                draft_text,
            });
            self.error = None;
        } else {
            self.error = Some(ChatFailure::Runtime);
        }
    }

    fn show_tree_controls(&mut self, ui: &mut egui::Ui, language: Language, can_manage: bool) {
        let has_turn = self
            .messages
            .iter()
            .any(|message| message.role == ChatRole::User);
        let button_label = if self.tree_visible {
            "agent_chat_tree_hide"
        } else {
            "agent_chat_tree_browse"
        };
        if ui
            .add_enabled(
                can_manage && has_turn,
                egui::Button::new(language::text(language, button_label)),
            )
            .clicked()
        {
            if self.tree_loaded {
                self.tree_visible = !self.tree_visible;
            } else {
                self.request_tree_open();
            }
        }

        if self.tree_loading || self.navigating_tree {
            ui.horizontal(|ui| {
                ui.spinner();
                let status = if self.navigating_tree {
                    "agent_chat_tree_navigating"
                } else {
                    "agent_chat_tree_loading"
                };
                ui.weak(language::text(language, status));
            });
        }

        if !self.tree_visible || !self.tree_loaded {
            return;
        }

        ui.small(language::text(language, "agent_chat_tree_hint"));
        let filter = self.tree_filter.trim().to_lowercase();
        let options: Vec<(String, String)> = self
            .tree_targets
            .iter()
            .filter(|target| {
                filter.is_empty()
                    || target.label.to_lowercase().contains(&filter)
                    || target.id.to_lowercase().contains(&filter)
            })
            .map(|target| (target.id.clone(), target.label.clone()))
            .collect();
        let current_id = self.current_tree_entry_id.clone();
        let mut selected = self.tree_selected.clone();
        let mut navigate = false;
        ui.add_enabled_ui(
            !self.tree_loading && !self.navigating_tree && !self.tree_label_saving,
            |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.tree_filter)
                            .desired_width(150.0)
                            .hint_text(language::text(language, "agent_chat_tree_filter")),
                    );
                    let selected_label = selected
                        .as_ref()
                        .and_then(|id| options.iter().find(|(target_id, _)| target_id == id))
                        .map(|(_, label)| {
                            if current_id.as_deref() == selected.as_deref() {
                                format!(
                                    "{label} · {}",
                                    language::text(language, "agent_chat_tree_current")
                                )
                            } else {
                                label.clone()
                            }
                        })
                        .unwrap_or_else(|| {
                            language::text(language, "agent_chat_tree_select").to_owned()
                        });
                    egui::ComboBox::from_id_salt("agent_chat_tree_selector")
                        .selected_text(selected_label)
                        .show_ui(ui, |ui| {
                            for (target_id, label) in &options {
                                let label = if current_id.as_deref() == Some(target_id.as_str()) {
                                    format!(
                                        "{label} · {}",
                                        language::text(language, "agent_chat_tree_current")
                                    )
                                } else {
                                    label.clone()
                                };
                                ui.selectable_value(&mut selected, Some(target_id.clone()), label);
                            }
                        });
                    let can_navigate = can_manage
                        && selected
                            .as_deref()
                            .is_some_and(|id| current_id.as_deref() != Some(id));
                    if ui
                        .add_enabled(
                            can_navigate,
                            egui::Button::new(language::text(language, "agent_chat_tree_navigate")),
                        )
                        .clicked()
                    {
                        navigate = true;
                    }
                })
            },
        );
        if selected != self.tree_selected {
            self.tree_selected = selected.clone();
            self.tree_label_entry_id = selected.clone();
            self.tree_label_draft = selected
                .as_ref()
                .and_then(|id| self.tree_targets.iter().find(|target| &target.id == id))
                .and_then(|target| target.entry_label.clone())
                .unwrap_or_default();
        }
        let selected_entry_label = selected
            .as_ref()
            .and_then(|id| self.tree_targets.iter().find(|target| &target.id == id))
            .and_then(|target| target.entry_label.clone())
            .unwrap_or_default();
        ui.horizontal_wrapped(|ui| {
            ui.label(language::text(language, "agent_chat_tree_label"));
            ui.add_enabled(
                !self.tree_loading && !self.navigating_tree && !self.tree_label_saving,
                egui::TextEdit::singleline(&mut self.tree_label_draft)
                    .desired_width(220.0)
                    .char_limit(128)
                    .hint_text(language::text(language, "agent_chat_tree_label_hint")),
            );
            let label = self.tree_label_draft.trim().to_owned();
            if ui
                .add_enabled(
                    can_manage
                        && !self.tree_loading
                        && !self.navigating_tree
                        && !self.tree_label_saving
                        && selected.is_some()
                        && self.tree_label_entry_id == selected
                        && label != selected_entry_label,
                    egui::Button::new(language::text(language, "agent_chat_tree_label_save")),
                )
                .clicked()
            {
                let label = (!label.is_empty()).then_some(label);
                if self.client.as_ref().is_some_and(|client| {
                    selected
                        .as_ref()
                        .is_some_and(|entry_id| client.set_entry_label(entry_id.clone(), label))
                }) {
                    self.tree_label_saving = true;
                    self.tree_loading = true;
                    self.error = None;
                } else {
                    self.error = Some(ChatFailure::Runtime);
                }
            }
            if self.tree_label_saving {
                ui.spinner();
            }
        });
        if navigate {
            if let Some(entry_id) = selected {
                if self
                    .client
                    .as_ref()
                    .is_some_and(|client| client.navigate_tree(entry_id))
                {
                    self.navigating_tree = true;
                    self.error = None;
                } else {
                    self.error = Some(ChatFailure::Runtime);
                }
            }
        }
        if options.is_empty() {
            ui.weak(language::text(language, "agent_chat_tree_empty"));
        }
    }

    fn show_extension_dialog(&mut self, ui: &mut egui::Ui, theme: ThemeMode, language: Language) {
        let Some(dialog) = self.extension_dialog.as_mut() else {
            return;
        };
        let mut resolution = None;
        let request_id = dialog.request_id.clone();
        let multiple = dialog.allow_multiple && dialog.kind != "confirm";
        let input_mode = dialog.kind == "input" || dialog.options.is_empty();
        let mut submit = false;
        let mut cancel = false;
        super::material_card(ui, theme, |ui| {
            ui.label(
                RichText::new(language::text(
                    language,
                    "agent_chat_extension_dialog_title",
                ))
                .strong(),
            );
            if let Some(header) = dialog.header.as_deref() {
                ui.strong(header);
            }
            if !dialog.question.is_empty() {
                ui.label(&dialog.question);
            }
            if let Some(context) = dialog.context.as_deref() {
                ui.small(context);
            }
            ui.colored_label(
                app_material::warning(),
                language::text(language, "agent_chat_extension_dialog_impact"),
            );
            if dialog.options_truncated {
                ui.colored_label(
                    app_material::warning(),
                    language::text(language, "agent_chat_extension_dialog_options_truncated"),
                );
            }
            if input_mode || dialog.freeform_selected {
                ui.add(
                    egui::TextEdit::singleline(&mut dialog.answer)
                        .hint_text(dialog.suggest.as_deref().unwrap_or_else(|| {
                            language::text(language, "agent_chat_extension_dialog_answer_hint")
                        }))
                        .desired_width(f32::INFINITY),
                );
            } else {
                egui::ScrollArea::vertical()
                    .id_salt(("agent_chat_extension_dialog", &dialog.request_id))
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for option in &dialog.options {
                            let display_title = match (dialog.kind.as_str(), option.title.as_str())
                            {
                                ("confirm", "Yes") => {
                                    language::text(language, "agent_chat_extension_dialog_yes")
                                }
                                ("confirm", "No") => {
                                    language::text(language, "agent_chat_extension_dialog_no")
                                }
                                _ => &option.title,
                            };
                            if multiple {
                                let mut selected = dialog.selected_many.contains(&option.title);
                                if ui.checkbox(&mut selected, display_title).changed() {
                                    if selected {
                                        dialog.selected_many.insert(option.title.clone());
                                    } else {
                                        dialog.selected_many.remove(&option.title);
                                    }
                                }
                            } else {
                                ui.radio_value(
                                    &mut dialog.selected,
                                    Some(option.title.clone()),
                                    display_title,
                                );
                            }
                            if let Some(description) = option.description.as_deref() {
                                ui.small(description);
                            }
                        }
                    });
                if dialog.allow_freeform && !multiple && dialog.kind != "confirm" {
                    ui.checkbox(
                        &mut dialog.freeform_selected,
                        language::text(language, "agent_chat_extension_dialog_custom_answer"),
                    );
                    if dialog.freeform_selected {
                        ui.add(
                            egui::TextEdit::singleline(&mut dialog.answer)
                                .hint_text(language::text(
                                    language,
                                    "agent_chat_extension_dialog_answer_hint",
                                ))
                                .desired_width(f32::INFINITY),
                        );
                    }
                }
            }
            let can_submit = !dialog.options_truncated
                && (input_mode
                    || dialog.freeform_selected
                    || if multiple {
                        !dialog.selected_many.is_empty()
                    } else {
                        dialog.selected.is_some()
                    });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        can_submit,
                        egui::Button::new(language::text(
                            language,
                            "agent_chat_extension_dialog_submit",
                        )),
                    )
                    .clicked()
                {
                    submit = true;
                }
                if ui
                    .button(language::text(
                        language,
                        "agent_chat_extension_dialog_cancel",
                    ))
                    .clicked()
                {
                    cancel = true;
                }
            });
        });
        if submit {
            let values = if input_mode || dialog.freeform_selected {
                vec![dialog.answer.clone()]
            } else if multiple {
                dialog.selected_many.iter().cloned().collect()
            } else {
                dialog.selected.iter().cloned().collect()
            };
            let answer = if input_mode || dialog.freeform_selected {
                serde_json::json!({
                    "values": values,
                    "value": dialog.answer,
                    "text": dialog.answer,
                    "kind": "input",
                })
            } else {
                serde_json::json!({"values": values, "kind": "selector"})
            };
            resolution = Some((request_id, Some(answer)));
        } else if cancel {
            resolution = Some((request_id, None));
        }
        if let Some((request_id, answer)) = resolution {
            if self
                .client
                .as_ref()
                .is_some_and(|client| client.resolve_extension_dialog(request_id, answer))
            {
                self.extension_dialog = None;
            } else {
                self.error = Some(ChatFailure::Runtime);
            }
        }
    }

    fn show_extension_commands(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        can_run: bool,
    ) {
        if self.extension_commands.is_empty()
            && self.extension_command_flow.is_none()
            && self.extension_command_output.is_none()
            && self.extension_command_markdown.is_none()
        {
            return;
        }
        let mut dispatch = None;
        if !self.extension_commands.is_empty() {
            let commands = self.extension_commands.clone();
            super::material_card(ui, theme, |ui| {
                ui.label(
                    RichText::new(language::text(
                        language,
                        "agent_chat_extension_commands_title",
                    ))
                    .strong(),
                );
                ui.small(language::text(
                    language,
                    "agent_chat_extension_commands_impact",
                ));
                ui.add(
                    egui::TextEdit::singleline(&mut self.extension_command_args)
                        .hint_text(language::text(
                            language,
                            "agent_chat_extension_commands_args_hint",
                        ))
                        .desired_width(f32::INFINITY),
                );
                for command in &commands {
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(format!("/{}", command.name.trim_start_matches('/')));
                        if !command.description.is_empty() {
                            ui.label(&command.description);
                        }
                        if ui
                            .add_enabled(
                                can_run && !self.extension_command_running,
                                egui::Button::new(language::text(
                                    language,
                                    "agent_chat_extension_commands_run",
                                )),
                            )
                            .clicked()
                        {
                            let payload = serde_json::json!({
                                "args": self.extension_command_args,
                                "command": command.name,
                            });
                            dispatch = Some((
                                command.name.clone(),
                                serde_json::to_string(&payload).unwrap_or_default(),
                            ));
                        }
                    });
                }
                if self.extension_command_running {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak(language::text(
                            language,
                            "agent_chat_extension_commands_running",
                        ));
                    });
                }
            });
        }
        if let Some((name, callback_args)) = dispatch {
            self.dispatch_extension_command(name, callback_args);
        }

        let mut continuation = None;
        if let Some(flow) = self.extension_command_flow.as_mut() {
            let mut submit = false;
            let mut cancel = false;
            super::material_card(ui, theme, |ui| {
                ui.label(
                    RichText::new(if flow.title.is_empty() {
                        language::text(language, "agent_chat_extension_command_interaction")
                    } else {
                        &flow.title
                    })
                    .strong(),
                );
                if flow.options_truncated {
                    ui.colored_label(
                        app_material::warning(),
                        language::text(language, "agent_chat_extension_dialog_options_truncated"),
                    );
                }
                match flow.kind.as_str() {
                    "selector" => {
                        let page_count = flow.options.len().div_ceil(100).max(1);
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    flow.page > 0,
                                    egui::Button::new(language::text(
                                        language,
                                        "agent_chat_extension_command_previous",
                                    )),
                                )
                                .clicked()
                            {
                                flow.page -= 1;
                            }
                            ui.small(format!("{} / {}", flow.page + 1, page_count));
                            if ui
                                .add_enabled(
                                    flow.page + 1 < page_count,
                                    egui::Button::new(language::text(
                                        language,
                                        "agent_chat_extension_command_next",
                                    )),
                                )
                                .clicked()
                            {
                                flow.page += 1;
                            }
                        });
                        if flow.options.is_empty() {
                            ui.weak(language::text(
                                language,
                                "agent_chat_extension_command_no_options",
                            ));
                        }
                        egui::ScrollArea::vertical()
                            .id_salt(("agent_chat_extension_command", &flow.name))
                            .max_height(180.0)
                            .show(ui, |ui| {
                                let start = flow.page.saturating_mul(100);
                                let end = (start + 100).min(flow.options.len());
                                for option in &flow.options[start..end] {
                                    ui.radio_value(
                                        &mut flow.selected,
                                        Some(option.value.clone()),
                                        &option.label,
                                    );
                                    if let Some(description) = option.description.as_deref() {
                                        ui.small(description);
                                    }
                                }
                            });
                    }
                    "input" => {
                        ui.add(
                            egui::TextEdit::singleline(&mut flow.input)
                                .hint_text(flow.placeholder.as_deref().unwrap_or_else(|| {
                                    language::text(
                                        language,
                                        "agent_chat_extension_dialog_answer_hint",
                                    )
                                }))
                                .desired_width(f32::INFINITY),
                        );
                    }
                    "editor" => {
                        ui.add(
                            egui::TextEdit::multiline(&mut flow.input)
                                .desired_rows(6)
                                .hint_text(flow.placeholder.as_deref().unwrap_or("")),
                        );
                    }
                    _ => {}
                }
                let can_submit = flow.kind != "selector"
                    || (!flow.options.is_empty() && flow.selected.is_some());
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            can_submit,
                            egui::Button::new(language::text(
                                language,
                                "agent_chat_extension_command_continue",
                            )),
                        )
                        .clicked()
                    {
                        submit = true;
                    }
                    if ui
                        .button(language::text(
                            language,
                            "agent_chat_extension_dialog_cancel",
                        ))
                        .clicked()
                    {
                        cancel = true;
                    }
                });
            });
            if submit {
                let payload = match flow.kind.as_str() {
                    "selector" => serde_json::json!({
                        "action": "select",
                        "value": flow.selected,
                    }),
                    "input" => serde_json::json!({
                        "action": "input",
                        "value": flow.input,
                        "text": flow.input,
                    }),
                    "editor" => serde_json::json!({
                        "action": "edit",
                        "text": flow.input,
                    }),
                    _ => serde_json::Value::Null,
                };
                continuation = Some((
                    flow.name.clone(),
                    serde_json::to_string(&payload).unwrap_or_default(),
                ));
            } else if cancel {
                let payload = serde_json::json!({"action": "cancel"});
                continuation = Some((
                    flow.name.clone(),
                    serde_json::to_string(&payload).unwrap_or_default(),
                ));
            }
        }
        if let Some((name, callback_args)) = continuation {
            self.dispatch_extension_command(name, callback_args);
        }

        if let Some(output) = self.extension_command_output.as_deref() {
            super::material_card(ui, theme, |ui| {
                ui.label(output);
            });
        }
        if let Some(markdown) = self.extension_command_markdown.as_ref() {
            super::material_card(ui, theme, |ui| markdown.show(ui, language));
        }
    }

    fn dispatch_provider_command(&mut self, query: String) -> bool {
        if !self.can_manage_turn() {
            self.error = Some(ChatFailure::Runtime);
            return true;
        }
        let query = query.trim();
        if query.is_empty() {
            if self.available_models.is_empty() {
                self.settings_view_requested = true;
                self.command_notice = Some("agent_chat_command_provider_settings");
                self.command_notice_detail = None;
                self.provider_selection_mode = false;
                self.provider_switch_persist = false;
                self.error = None;
                if let Some(context) = self.egui_context.as_ref() {
                    context.request_repaint();
                }
                return true;
            }
            self.provider_selection_mode = true;
            self.provider_switch_persist = false;
            self.model_picker_filter.clear();
            self.model_picker_requested = true;
            if let Some(context) = self.egui_context.as_ref() {
                context.request_repaint();
            }
            self.error = None;
            return true;
        }

        let (action, argument) = query
            .split_once(char::is_whitespace)
            .map(|(action, argument)| (action, argument.trim()))
            .unwrap_or((query, ""));
        let action_lowercase = action.to_ascii_lowercase();
        let open_settings = match action_lowercase.as_str() {
            "add" | "new" => argument.is_empty(),
            "remove" => !argument.is_empty(),
            _ => false,
        };
        if open_settings {
            self.settings_view_requested = true;
            self.settings_provider_target =
                (action_lowercase == "remove").then(|| argument.to_owned());
            self.command_notice = Some("agent_chat_command_provider_settings");
            self.command_notice_detail = None;
            self.provider_switch_persist = false;
            self.provider_selection_mode = false;
            self.error = None;
            if let Some(context) = self.egui_context.as_ref() {
                context.request_repaint();
            }
            return true;
        }
        if matches!(action_lowercase.as_str(), "add" | "new" | "remove") {
            self.command_notice = Some("agent_chat_command_provider_usage");
            self.command_notice_detail = None;
            self.provider_switch_persist = false;
            self.provider_selection_mode = false;
            self.error = None;
            return true;
        }
        let configured_providers = app_agent::load_configured_providers().unwrap_or_default();
        let provider_id =
            match resolve_provider_alias(query, &self.available_models, &configured_providers) {
                Ok(provider_id) => provider_id,
                Err(ProviderAliasError::Ambiguous(provider_ids)) => {
                    self.command_notice = Some("agent_chat_command_provider_ambiguous");
                    self.command_notice_detail = Some(safe_provider_candidates(&provider_ids));
                    self.provider_switch_persist = false;
                    self.provider_selection_mode = false;
                    self.error = None;
                    return true;
                }
                Err(ProviderAliasError::NotFound) => query.to_owned(),
            };
        let Some(model) = preferred_provider_model(
            &self.available_models,
            self.model.as_ref(),
            &provider_id,
            &configured_providers,
        ) else {
            self.command_notice = Some("agent_chat_command_provider_unavailable");
            self.command_notice_detail = Some(safe_provider_label(&provider_id));
            self.provider_switch_persist = false;
            self.error = None;
            return true;
        };
        if self
            .client
            .as_ref()
            .is_some_and(|client| client.set_model(model.clone()))
        {
            self.pending_model = Some(model_key(&model));
            self.provider_switch_persist = true;
            self.provider_selection_mode = false;
            self.command_notice = None;
            self.command_notice_detail = None;
            self.error = None;
        } else {
            self.provider_switch_persist = false;
            self.error = Some(ChatFailure::Runtime);
        }
        true
    }

    fn dispatch_chat_slash_command(
        &mut self,
        command: ChatSlashCommand,
        language: Language,
    ) -> bool {
        self.command_notice = None;
        self.command_notice_detail = None;
        self.command_markdown = None;
        match command {
            ChatSlashCommand::Clear => {
                self.switch_session(app_agent::ChatSessionTarget::New);
                true
            }
            ChatSlashCommand::Exit => {
                let Some(context) = self.egui_context.as_ref() else {
                    return false;
                };
                context.send_viewport_cmd(egui::ViewportCommand::Close);
                true
            }
            ChatSlashCommand::Settings => {
                self.settings_view_requested = true;
                if let Some(context) = self.egui_context.as_ref() {
                    context.request_repaint();
                }
                true
            }
            ChatSlashCommand::Images => {
                self.image_preview_selector_selection = self.image_previews_visible.unwrap_or(true);
                self.image_preview_selector_open = true;
                if let Some(context) = self.egui_context.as_ref() {
                    context.request_repaint();
                }
                true
            }
            ChatSlashCommand::Tools => {
                self.tools_selector.open();
                let requested = self
                    .client
                    .as_ref()
                    .is_some_and(app_agent::ChatClient::load_active_tools);
                if !requested {
                    self.tools_selector.load_failed();
                }
                if let Some(context) = self.egui_context.as_ref() {
                    context.request_repaint();
                }
                true
            }
            ChatSlashCommand::Hotkeys => {
                let bindings = self
                    .chat_key_bindings
                    .get_or_insert_with(ChatKeyBindings::load);
                let disabled = language::text(language, "agent_chat_model_cycle_binding_disabled");
                let select = bindings
                    .model_select_label()
                    .unwrap_or_else(|| disabled.to_owned());
                let forward = bindings
                    .model_forward_label()
                    .unwrap_or_else(|| disabled.to_owned());
                let backward = bindings
                    .model_backward_label()
                    .unwrap_or_else(|| disabled.to_owned());
                let thinking_cycle = bindings
                    .thinking_cycle_label()
                    .unwrap_or_else(|| disabled.to_owned());
                let thinking_toggle = bindings
                    .thinking_toggle_label()
                    .unwrap_or_else(|| disabled.to_owned());
                let clipboard_paste_image = bindings
                    .clipboard_paste_image_label()
                    .unwrap_or_else(|| disabled.to_owned());
                let external_editor = bindings
                    .external_editor_label()
                    .unwrap_or_else(|| disabled.to_owned());
                let follow_up = bindings
                    .message_follow_up_label()
                    .unwrap_or_else(|| disabled.to_owned());
                let dequeue = bindings
                    .message_dequeue_label()
                    .unwrap_or_else(|| disabled.to_owned());
                let copy = bindings
                    .message_copy_label()
                    .unwrap_or_else(|| disabled.to_owned());
                let tool_outputs_expand = bindings
                    .tool_outputs_expand_label()
                    .unwrap_or_else(|| disabled.to_owned());
                let model_cycle_hint =
                    language::text(language, "agent_chat_model_cycle_shortcut_hint")
                        .replace("{forward}", &forward)
                        .replace("{backward}", &backward);
                let model_select_hint =
                    language::text(language, "agent_chat_model_select_shortcut_hint")
                        .replace("{select}", &select);
                let thinking_cycle_hint =
                    language::text(language, "agent_chat_thinking_cycle_shortcut_hint")
                        .replace("{cycle}", &thinking_cycle);
                let thinking_toggle_hint =
                    language::text(language, "agent_chat_thinking_toggle_shortcut_hint")
                        .replace("{toggle}", &thinking_toggle);
                let clipboard_paste_image_hint =
                    language::text(language, "agent_chat_clipboard_paste_image_shortcut_hint")
                        .replace("{paste}", &clipboard_paste_image);
                let external_editor_hint =
                    language::text(language, "agent_chat_external_editor_shortcut_hint")
                        .replace("{edit}", &external_editor);
                let follow_up_hint =
                    language::text(language, "agent_chat_message_follow_up_shortcut_hint")
                        .replace("{follow_up}", &follow_up);
                let dequeue_hint =
                    language::text(language, "agent_chat_message_dequeue_shortcut_hint")
                        .replace("{dequeue}", &dequeue);
                let copy_hint = language::text(language, "agent_chat_message_copy_shortcut_hint")
                    .replace("{copy}", &copy);
                let tool_outputs_hint =
                    language::text(language, "agent_chat_tool_output_shortcut_hint")
                        .replace("{expand}", &tool_outputs_expand);
                let markdown = format!(
                    "- {}\n\n- {}\n\n- {}\n\n- {}\n\n- {}\n\n- {}\n\n- {}\n\n- {}\n\n- {}\n\n- {}\n\n- {}\n\n- {}\n\n- {}\n\n- {}",
                    language::text(language, "agent_chat_send_shortcut_hint"),
                    language::text(language, "agent_chat_editor_shortcut_hint"),
                    language::text(language, "agent_chat_command_autocomplete_hint"),
                    language::text(language, "agent_chat_autocomplete_hint"),
                    model_select_hint,
                    model_cycle_hint,
                    thinking_cycle_hint,
                    thinking_toggle_hint,
                    clipboard_paste_image_hint,
                    external_editor_hint,
                    follow_up_hint,
                    dequeue_hint,
                    copy_hint,
                    tool_outputs_hint
                );
                let mut rendered = MarkdownMessage::new();
                rendered.set_content(&markdown);
                self.command_notice = Some("agent_chat_command_hotkeys_title");
                self.command_markdown = Some(rendered);
                self.error = None;
                true
            }
            ChatSlashCommand::ScopedModels => {
                self.scoped_models_selector.open(&self.available_models);
                if let Some(context) = self.egui_context.as_ref() {
                    context.request_repaint();
                }
                self.error = None;
                true
            }
            ChatSlashCommand::History(navigation) => {
                self.navigate_transcript_history(navigation, language);
                if let Some(context) = self.egui_context.as_ref() {
                    context.request_repaint();
                }
                self.error = None;
                true
            }
            ChatSlashCommand::InvalidHistoryArguments => {
                self.command_notice = Some("agent_chat_command_history_usage");
                self.error = None;
                true
            }
            ChatSlashCommand::Provider(query) => self.dispatch_provider_command(query),
            ChatSlashCommand::Model(query) => {
                if !self.can_manage_turn() {
                    self.error = Some(ChatFailure::Runtime);
                    return true;
                }
                if query.is_empty() {
                    if self.available_models.is_empty() {
                        self.error = Some(ChatFailure::Runtime);
                    } else {
                        self.model_picker_filter.clear();
                        self.model_picker_requested = true;
                        if let Some(context) = self.egui_context.as_ref() {
                            context.request_repaint();
                        }
                        self.error = None;
                    }
                    return true;
                }
                let Some(model) = resolve_chat_model(&self.available_models, &query).cloned()
                else {
                    // pi-rust opens its searchable picker with the unmatched
                    // query prefilled; the Material popup applies the same query.
                    self.model_picker_filter = query;
                    self.model_picker_requested = true;
                    if let Some(context) = self.egui_context.as_ref() {
                        context.request_repaint();
                    }
                    self.error = None;
                    return true;
                };
                self.model_picker_filter.clear();
                if self
                    .client
                    .as_ref()
                    .is_some_and(|client| client.set_model(model.clone()))
                {
                    self.pending_model = Some(model_key(&model));
                    self.error = None;
                } else {
                    self.error = Some(ChatFailure::Runtime);
                }
                true
            }
            ChatSlashCommand::Thinking(query) => {
                if !self.can_manage_turn() {
                    self.error = Some(ChatFailure::Runtime);
                    return true;
                }
                if query.is_empty() {
                    let has_supported_levels = self
                        .model
                        .as_ref()
                        .is_some_and(|model| !model.supported_thinking_levels().is_empty());
                    if !has_supported_levels {
                        self.command_notice = Some("agent_chat_command_thinking_unavailable");
                        self.error = None;
                    } else {
                        self.thinking_picker_requested = true;
                        if let Some(context) = self.egui_context.as_ref() {
                            context.request_repaint();
                        }
                        self.error = None;
                    }
                    return true;
                }
                let Some(level) = parse_chat_thinking_level(&query) else {
                    self.command_notice = Some("agent_chat_command_thinking_unknown");
                    self.error = None;
                    return true;
                };
                if self
                    .client
                    .as_ref()
                    .is_some_and(|client| client.set_thinking_level(level))
                {
                    self.pending_thinking_level = Some(level);
                    self.error = None;
                } else {
                    self.error = Some(ChatFailure::Runtime);
                }
                true
            }
            ChatSlashCommand::Usage => {
                self.error = None;
                if self.usage.is_none() {
                    self.command_notice = Some("agent_chat_command_usage_unavailable");
                } else if self.is_ephemeral_session() {
                    self.command_notice = Some("agent_chat_command_usage_ephemeral");
                } else {
                    self.usage_details_open_requested = true;
                    if let Some(context) = self.egui_context.as_ref() {
                        context.request_repaint();
                    }
                }
                true
            }
            ChatSlashCommand::Export(format) => {
                if !self.can_manage_turn() {
                    self.error = Some(ChatFailure::Runtime);
                    return true;
                }
                self.export_format = format;
                self.export_picker_requested = true;
                if let Some(context) = self.egui_context.as_ref() {
                    context.request_repaint();
                }
                self.error = None;
                true
            }
            ChatSlashCommand::Share => {
                if !self.ready {
                    self.command_notice = Some("agent_chat_share_not_ready");
                    self.error = None;
                    return true;
                }
                if !self.can_manage_turn()
                    || self.oauth_prompt.is_some()
                    || self.extension_dialog.is_some()
                    || self.extension_command_flow.is_some()
                    || !self.tool_approvals.is_empty()
                    || self.sharing.is_busy()
                {
                    self.command_notice = Some("agent_chat_share_busy");
                    self.error = None;
                    return true;
                }
                if !self.attachments.is_empty() || !self.text_attachments.is_empty() {
                    self.command_notice = Some("agent_chat_share_attachments");
                    self.error = None;
                    return true;
                }
                let started = self
                    .client
                    .as_ref()
                    .is_some_and(|client| self.sharing.begin(client));
                if started {
                    self.command_notice = None;
                    self.error = None;
                } else {
                    self.error = Some(ChatFailure::Runtime);
                }
                true
            }
            ChatSlashCommand::Import(arguments) => {
                if !self.can_manage_turn()
                    || self.extension_dialog.is_some()
                    || self.extension_command_flow.is_some()
                {
                    self.command_notice = Some("agent_chat_command_import_busy");
                    self.error = None;
                    return true;
                }
                if !self.attachments.is_empty() || !self.text_attachments.is_empty() {
                    self.command_notice = Some("agent_chat_command_import_attachments");
                    self.error = None;
                    return true;
                }
                if !self.ready {
                    self.command_notice = Some("agent_chat_command_import_not_ready");
                    self.error = None;
                    return true;
                }
                if let Some(path) = parse_import_session_path(&arguments) {
                    self.request_session_import(path);
                } else {
                    self.open_import_picker(language);
                }
                true
            }
            ChatSlashCommand::InvalidExportFormat => {
                self.command_notice = Some("agent_chat_command_export_format_unknown");
                self.error = None;
                true
            }
            ChatSlashCommand::Copy => {
                self.error = None;
                let reply = self
                    .messages
                    .iter()
                    .rev()
                    .find(|message| message.role == ChatRole::Assistant && !message.text.is_empty())
                    .map(|message| message.text.clone());
                match (reply, self.egui_context.as_ref()) {
                    (Some(reply), Some(context)) => {
                        context.copy_text(reply);
                        self.command_notice = Some("agent_chat_command_copy_requested");
                    }
                    (None, _) => {
                        self.command_notice = Some("agent_chat_command_copy_empty");
                    }
                    (Some(_), None) => {
                        self.command_notice = Some("agent_chat_command_copy_unavailable");
                    }
                }
                true
            }
            ChatSlashCommand::Name(name) => {
                self.error = None;
                if name.is_empty() {
                    self.command_notice = Some("agent_chat_command_name_usage");
                    return true;
                }
                if self.is_ephemeral_session() {
                    self.command_notice = Some("agent_chat_command_name_ephemeral");
                    return true;
                }
                if self.session_name_saving || !self.can_manage_session() {
                    self.error = Some(ChatFailure::Runtime);
                    return true;
                }
                if self
                    .client
                    .as_ref()
                    .is_some_and(|client| client.set_session_name(Some(name.clone())))
                {
                    self.session_name = name;
                    self.session_name_saving = true;
                } else {
                    self.error = Some(ChatFailure::Runtime);
                }
                true
            }
            ChatSlashCommand::Compact => {
                let has_turn = self
                    .messages
                    .iter()
                    .any(|message| message.role == ChatRole::User);
                if !self.can_manage_turn() || !has_turn {
                    self.error = Some(ChatFailure::Runtime);
                    return true;
                }
                if self
                    .client
                    .as_ref()
                    .is_some_and(app_agent::ChatClient::compact)
                {
                    self.compacting = true;
                    self.error = None;
                } else {
                    self.error = Some(ChatFailure::Runtime);
                }
                true
            }
            ChatSlashCommand::Context => {
                self.resources_open_requested = true;
                if let Some(context) = self.egui_context.as_ref() {
                    context.request_repaint();
                }
                true
            }
            ChatSlashCommand::Fork => {
                let has_turn = self
                    .messages
                    .iter()
                    .any(|message| message.role == ChatRole::User);
                if !self.can_manage_session() || self.is_ephemeral_session() || !has_turn {
                    self.error = Some(ChatFailure::Runtime);
                    return true;
                }
                self.request_fork_current_session();
                true
            }
            ChatSlashCommand::Session => {
                if !self.can_manage_session() {
                    self.error = Some(ChatFailure::Runtime);
                    return true;
                }
                self.session_picker_requested = true;
                if let Some(context) = self.egui_context.as_ref() {
                    context.request_repaint();
                }
                self.error = None;
                true
            }
            ChatSlashCommand::Tree => {
                let has_turn = self
                    .messages
                    .iter()
                    .any(|message| message.role == ChatRole::User);
                if !self.can_manage_turn() || !has_turn {
                    self.error = Some(ChatFailure::Runtime);
                    return true;
                }
                self.request_tree_open();
                true
            }
            ChatSlashCommand::Version => {
                self.command_notice = Some("agent_chat_command_version");
                self.command_notice_detail = Some(format!("v{}", app_agent::cli::VERSION));
                true
            }
            ChatSlashCommand::Changelog { all } => {
                let entries = app_agent::cli::changelog::bundled_entries();
                let entries = if all {
                    entries
                } else {
                    app_agent::cli::changelog::latest_release(&entries, app_agent::cli::VERSION)
                };
                let markdown = app_agent::cli::changelog::format_entries(&entries);
                if markdown.is_empty() {
                    self.command_notice = Some("agent_chat_command_changelog_empty");
                } else {
                    let mut rendered = MarkdownMessage::new();
                    rendered.set_content(&markdown);
                    self.command_notice = Some("agent_chat_command_changelog");
                    self.command_markdown = Some(rendered);
                }
                true
            }
            ChatSlashCommand::InvalidChangelogArguments => {
                self.command_notice = Some("agent_chat_command_changelog_usage");
                true
            }
            ChatSlashCommand::Theme(choice) => {
                if let Some(choice) = choice {
                    self.theme_choice_requested = Some(choice);
                } else {
                    self.theme_choice_selector_open = true;
                }
                if let Some(context) = self.egui_context.as_ref() {
                    context.request_repaint();
                }
                self.error = None;
                true
            }
            ChatSlashCommand::UnknownTheme(name) => {
                let name = name
                    .chars()
                    .filter(|character| !character.is_control())
                    .take(128)
                    .collect::<String>();
                self.command_notice = Some("agent_chat_command_theme_unknown");
                self.command_notice_detail = Some(
                    language::text(language, "agent_chat_command_theme_unknown_detail")
                        .replace("{name}", &name),
                );
                self.error = None;
                true
            }
            ChatSlashCommand::Trust(decision) => {
                if !self.can_manage_turn() {
                    self.command_notice = Some("agent_chat_command_trust_busy");
                    self.error = None;
                    return true;
                }
                let Some(workspace) = self.workspace.clone() else {
                    self.command_notice = Some("agent_chat_command_trust_workspace_unavailable");
                    self.error = None;
                    return true;
                };
                let previous_trust = self.project_trusted;
                let next_trust = decision.unwrap_or(false);
                match app_agent::set_workspace_trust_decision(&workspace, decision) {
                    Ok(()) => {
                        self.project_trusted = next_trust;
                        self.command_notice = Some(match decision {
                            Some(true) => "agent_chat_command_trust_enabled",
                            Some(false) => "agent_chat_command_trust_disabled",
                            None => "agent_chat_command_trust_cleared",
                        });
                        self.error = None;
                        if previous_trust != next_trust {
                            self.restart_client();
                        }
                    }
                    Err(error) => {
                        self.session_errors.push(("Save workspace trust", error));
                        self.error = Some(ChatFailure::Configuration);
                    }
                }
                true
            }
            ChatSlashCommand::InvalidTrust => {
                self.command_notice = Some("agent_chat_command_trust_usage");
                self.error = None;
                true
            }
            ChatSlashCommand::Login(arguments) => {
                self.command_notice = None;
                self.command_notice_detail = None;
                self.oauth_login_requested = None;
                self.settings_credential_removal_target = None;
                let arguments = arguments.split_whitespace().collect::<Vec<_>>();
                match arguments.as_slice() {
                    [] => {
                        self.settings_view_requested = true;
                        self.settings_credential_provider_target = None;
                        self.error = None;
                    }
                    [_, _, ..] => {
                        self.command_notice = Some("agent_chat_command_login_key_in_command");
                        self.error = None;
                    }
                    [requested] => {
                        if !self.can_manage_turn() {
                            self.command_notice = Some("agent_chat_command_login_busy");
                            self.error = None;
                            return true;
                        }
                        if !self.ready {
                            self.settings_view_requested = true;
                            self.settings_credential_provider_target = None;
                            self.error = None;
                            return true;
                        }
                        if self.oauth_prompt.is_some() {
                            self.command_notice = Some("agent_chat_command_login_busy");
                            self.error = None;
                            return true;
                        }
                        if let Some(provider) = self
                            .oauth_providers
                            .iter()
                            .find(|provider| provider.id.eq_ignore_ascii_case(requested))
                        {
                            self.oauth_login_requested = Some(provider.id.clone());
                            self.command_notice = Some("agent_chat_command_login_oauth_started");
                            self.command_notice_detail = Some(
                                language::text(
                                    language,
                                    "agent_chat_command_login_oauth_started_detail",
                                )
                                .replace("{provider}", &safe_provider_label(&provider.id)),
                            );
                            self.error = None;
                        } else if let Some(provider_id) = self
                            .available_models
                            .iter()
                            .find(|model| model.provider.eq_ignore_ascii_case(requested))
                            .map(|model| model.provider.clone())
                        {
                            self.settings_view_requested = true;
                            self.settings_credential_provider_target = Some(provider_id);
                            self.error = None;
                        } else {
                            self.command_notice =
                                Some("agent_chat_command_login_provider_unavailable");
                            self.error = None;
                        }
                    }
                }
                true
            }
            ChatSlashCommand::Logout(arguments) => {
                self.command_notice = None;
                self.command_notice_detail = None;
                self.oauth_login_requested = None;
                self.settings_credential_provider_target = None;
                self.settings_credential_removal_target = None;
                let arguments = arguments.split_whitespace().collect::<Vec<_>>();
                match arguments.as_slice() {
                    [] => {
                        self.settings_view_requested = true;
                        self.settings_credential_provider_target = None;
                        self.settings_credential_removal_target = None;
                        self.error = None;
                    }
                    [_, _, ..] => {
                        self.command_notice = Some("agent_chat_command_logout_usage");
                        self.error = None;
                    }
                    [requested] => {
                        if !self.can_manage_turn() || self.oauth_prompt.is_some() {
                            self.command_notice = Some("agent_chat_command_logout_busy");
                            self.error = None;
                            return true;
                        }
                        if let Some(provider) = self.oauth_providers.iter().find(|provider| {
                            provider.connected && provider.id.eq_ignore_ascii_case(requested)
                        }) {
                            self.oauth_revoke_confirmation = Some(provider.id.clone());
                            self.command_notice = Some("agent_chat_command_logout_oauth_confirm");
                            self.error = None;
                        } else {
                            self.settings_view_requested = true;
                            self.settings_credential_provider_target = None;
                            self.settings_credential_removal_target = Some((*requested).to_owned());
                            self.error = None;
                        }
                    }
                }
                true
            }
            ChatSlashCommand::Skills => {
                self.resources_open_requested = true;
                if let Some(context) = self.egui_context.as_ref() {
                    context.request_repaint();
                }
                self.error = None;
                true
            }
            ChatSlashCommand::UnknownSkill(name) => {
                let name = name
                    .chars()
                    .filter(|character| !character.is_control())
                    .take(128)
                    .collect::<String>();
                self.command_notice = Some("agent_chat_command_skill_unknown");
                self.command_notice_detail = Some(
                    language::text(language, "agent_chat_command_skill_unknown_detail")
                        .replace("{name}", &name),
                );
                self.error = None;
                true
            }
            ChatSlashCommand::Help => {
                let markdown =
                    help::build_help_markdown(language, &self.extension_commands, &self.resources);
                let mut rendered = MarkdownMessage::new();
                rendered.set_content(&markdown);
                self.command_notice = Some("agent_chat_command_help");
                self.command_markdown = Some(rendered);
                self.error = None;
                true
            }
            ChatSlashCommand::Reload => {
                self.resources_open_requested = true;
                if self.resources_reloading {
                    self.resource_reload_rejected = false;
                    self.error = None;
                } else {
                    self.request_resource_reload();
                }
                if let Some(context) = self.egui_context.as_ref() {
                    context.request_repaint();
                }
                true
            }
            ChatSlashCommand::UnsupportedBuiltin => {
                self.command_notice = Some("agent_chat_command_unavailable");
                self.error = None;
                true
            }
            ChatSlashCommand::Skill { name, instructions } => {
                if !self.can_manage_turn() {
                    self.command_notice = Some("agent_chat_command_skill_busy");
                    self.error = None;
                    return true;
                }
                if self
                    .client
                    .as_ref()
                    .is_some_and(|client| client.invoke_skill(name, instructions))
                {
                    self.running = true;
                    self.streaming_index = None;
                    self.retry_available = false;
                    self.error = None;
                } else {
                    self.error = Some(ChatFailure::Runtime);
                }
                true
            }
            ChatSlashCommand::Template { name, arguments } => {
                if !self.can_manage_turn() {
                    self.error = Some(ChatFailure::Runtime);
                    return true;
                }
                if self
                    .client
                    .as_ref()
                    .is_some_and(|client| client.invoke_template(name, arguments))
                {
                    self.running = true;
                    self.streaming_index = None;
                    self.retry_available = false;
                    self.error = None;
                } else {
                    self.error = Some(ChatFailure::Runtime);
                }
                true
            }
            ChatSlashCommand::Extension { name, arguments } => {
                let callback_args = serde_json::to_string(&serde_json::json!({
                    "args": arguments,
                    "command": &name,
                }))
                .unwrap_or_default();
                self.dispatch_extension_command(name, callback_args)
            }
        }
    }

    fn dispatch_extension_command(&mut self, name: String, callback_args: String) -> bool {
        let dispatched = self
            .client
            .as_ref()
            .is_some_and(|client| client.invoke_extension_command(name, callback_args));
        if dispatched {
            self.extension_command_running = true;
            self.extension_command_flow = None;
            self.extension_command_output = None;
            self.extension_command_markdown = None;
            self.error = None;
        } else {
            self.error = Some(ChatFailure::Runtime);
        }
        dispatched
    }

    fn show_extension_capabilities(&self, ui: &mut egui::Ui, theme: ThemeMode, language: Language) {
        if !self.ready {
            return;
        }
        let summary = &self.extension_capabilities;
        egui::CollapsingHeader::new(language::text(
            language,
            "agent_chat_extension_capabilities_title",
        ))
        .default_open(false)
        .show(ui, |ui| {
            super::material_card(ui, theme, |ui| {
                ui.small(language::text(
                    language,
                    "agent_chat_extension_capabilities_description",
                ));
                if summary.loaded_extension_count == 0 {
                    ui.weak(language::text(
                        language,
                        "agent_chat_extension_capabilities_empty",
                    ));
                    return;
                }
                ui.label(format!(
                    "{}: {}",
                    language::text(language, "agent_chat_extension_capabilities_loaded"),
                    summary.loaded_extension_count
                ));
                for name in &summary.loaded_extension_names {
                    ui.small(format!("• {name}"));
                }
                if summary.loaded_extension_count > summary.loaded_extension_names.len() {
                    ui.small(
                        language::text(language, "agent_chat_extension_capabilities_more").replace(
                            "{count}",
                            &(summary.loaded_extension_count
                                - summary.loaded_extension_names.len())
                            .to_string(),
                        ),
                    );
                }
                for (key, count) in [
                    ("agent_chat_extension_capabilities_tools", summary.tools),
                    (
                        "agent_chat_extension_capabilities_commands",
                        summary.commands,
                    ),
                    ("agent_chat_extension_capabilities_flags", summary.flags),
                    (
                        "agent_chat_extension_capabilities_shortcuts",
                        summary.shortcuts,
                    ),
                    (
                        "agent_chat_extension_capabilities_events",
                        summary.event_handlers,
                    ),
                    (
                        "agent_chat_extension_capabilities_resources",
                        summary.resource_discovery_hooks,
                    ),
                    (
                        "agent_chat_extension_capabilities_prompt_transforms",
                        summary.prompt_transformers,
                    ),
                    (
                        "agent_chat_extension_capabilities_result_transforms",
                        summary.tool_result_transformers,
                    ),
                    (
                        "agent_chat_extension_capabilities_providers",
                        summary.providers,
                    ),
                    (
                        "agent_chat_extension_capabilities_oauth",
                        summary.oauth_providers,
                    ),
                    (
                        "agent_chat_extension_capabilities_renderers",
                        summary.renderers,
                    ),
                ] {
                    ui.small(format!("{}: {count}", language::text(language, key)));
                }
            });
        });
    }

    fn show_extension_activity(&self, ui: &mut egui::Ui, theme: ThemeMode, language: Language) {
        if !self.ready {
            return;
        }
        egui::CollapsingHeader::new(language::text(
            language,
            "agent_chat_extension_activity_title",
        ))
        .default_open(false)
        .show(ui, |ui| {
            super::material_card(ui, theme, |ui| {
                ui.small(language::text(
                    language,
                    "agent_chat_extension_activity_description",
                ));
                if self.extension_tool_activity.is_empty()
                    && self.extension_command_activity.is_empty()
                {
                    ui.weak(language::text(
                        language,
                        "agent_chat_extension_activity_empty",
                    ));
                    return;
                }
                for activity in self.extension_tool_activity.iter().rev() {
                    let state_key = match activity.state {
                        app_agent::ExtensionToolActivityState::ApprovalPending => {
                            "agent_chat_extension_activity_pending"
                        }
                        app_agent::ExtensionToolActivityState::Running => {
                            "agent_chat_extension_activity_running"
                        }
                        app_agent::ExtensionToolActivityState::Denied => {
                            "agent_chat_extension_activity_denied"
                        }
                        app_agent::ExtensionToolActivityState::Cancelled => {
                            "agent_chat_extension_activity_cancelled"
                        }
                        app_agent::ExtensionToolActivityState::Succeeded => {
                            "agent_chat_extension_activity_succeeded"
                        }
                        app_agent::ExtensionToolActivityState::Failed => {
                            "agent_chat_extension_activity_failed"
                        }
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(&activity.tool_name);
                        ui.label(language::text(
                            language,
                            "agent_chat_extension_activity_tool",
                        ));
                        ui.label(language::text(language, state_key));
                        if let Some(milliseconds) = activity.execution_ms {
                            ui.weak(
                                language::text(language, "agent_chat_extension_activity_duration")
                                    .replace("{ms}", &milliseconds.to_string()),
                            );
                        }
                    });
                }
                for activity in self.extension_command_activity.iter().rev() {
                    let state_key = match activity.state {
                        app_agent::ChatExtensionCommandActivityState::Succeeded => {
                            "agent_chat_extension_activity_succeeded"
                        }
                        app_agent::ChatExtensionCommandActivityState::Failed => {
                            "agent_chat_extension_activity_failed"
                        }
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(&activity.name);
                        ui.label(language::text(
                            language,
                            "agent_chat_extension_activity_command",
                        ));
                        ui.label(language::text(language, state_key));
                        ui.weak(
                            language::text(language, "agent_chat_extension_activity_duration")
                                .replace("{ms}", &activity.execution_ms.to_string()),
                        );
                    });
                }
            });
        });
    }

    fn replace_extension_themes(
        &mut self,
        themes: Vec<app_agent::ChatExtensionTheme>,
        diagnostics: Vec<String>,
    ) {
        self.extension_themes = themes;
        self.extension_theme_diagnostics = diagnostics;
        if self
            .selected_extension_theme
            .as_ref()
            .is_some_and(|selected| {
                !self
                    .extension_themes
                    .iter()
                    .any(|theme| &theme.name == selected)
            })
        {
            self.selected_extension_theme = None;
        }
        self.extension_theme_dirty = true;
        self.extension_theme_error = None;
    }

    fn show_extension_themes(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        preferences: &mut crate::user_preferences::UserPreferences,
    ) {
        if !self.ready {
            return;
        }
        let names = self
            .extension_themes
            .iter()
            .map(|theme| theme.name.clone())
            .collect::<Vec<_>>();
        let mut selected = self.selected_extension_theme.clone();
        egui::CollapsingHeader::new(language::text(language, "agent_chat_pi_themes_title"))
            .default_open(false)
            .show(ui, |ui| {
                super::material_card(ui, theme, |ui| {
                    ui.small(language::text(language, "agent_chat_pi_themes_description"));
                    egui::ComboBox::from_id_salt("agent_chat_pi_theme_picker")
                        .selected_text(selected.as_deref().unwrap_or_else(|| {
                            language::text(language, "agent_chat_pi_themes_material")
                        }))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut selected,
                                None,
                                language::text(language, "agent_chat_pi_themes_material"),
                            );
                            for name in &names {
                                ui.selectable_value(&mut selected, Some(name.clone()), name);
                            }
                        });
                    if names.is_empty() {
                        ui.weak(language::text(language, "agent_chat_pi_themes_empty"));
                    }
                    if !self.extension_theme_diagnostics.is_empty() {
                        ui.colored_label(
                            app_material::warning(),
                            language::text(language, "agent_chat_pi_themes_diagnostics"),
                        );
                        for diagnostic in &self.extension_theme_diagnostics {
                            ui.small(diagnostic);
                        }
                    }
                    if preferences
                        .pi_markdown_theme
                        .as_ref()
                        .is_some_and(|saved| !names.iter().any(|name| name == saved))
                    {
                        ui.colored_label(
                            app_material::warning(),
                            language::text(language, "agent_chat_pi_themes_unavailable"),
                        );
                    }
                    if let Some(error) = self.extension_theme_error.as_deref() {
                        ui.colored_label(
                            app_material::warning(),
                            language::text(language, "agent_chat_pi_themes_invalid")
                                .replace("{error}", error),
                        );
                    }
                    if self.extension_theme_save_error {
                        ui.colored_label(
                            app_material::warning(),
                            language::text(language, "agent_chat_pi_themes_save_failed"),
                        );
                    }
                });
            });
        if selected != self.selected_extension_theme {
            self.selected_extension_theme = selected.clone();
            preferences.pi_markdown_theme = selected;
            match preferences.save() {
                Ok(()) => self.extension_theme_save_error = false,
                Err(error) => {
                    self.extension_theme_save_error = true;
                    self.session_errors
                        .push(("Save Agent extension theme preference", error));
                }
            }
            self.extension_theme_dirty = true;
            self.extension_theme_error = None;
        }
    }

    fn show_extension_oauth(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        can_manage: bool,
    ) {
        if self.oauth_providers.is_empty()
            && self.oauth_prompt.is_none()
            && self.oauth_busy.is_none()
            && self.oauth_notice.is_none()
        {
            return;
        }

        let providers = self.oauth_providers.clone();
        let mut dispatch = self.oauth_login_requested.take().and_then(|requested| {
            providers
                .iter()
                .find(|provider| provider.id == requested)
                .map(|provider| (provider.id.clone(), OAuthUiAction::Begin))
        });
        if dispatch.is_some() && (!can_manage || self.oauth_prompt.is_some()) {
            dispatch = None;
            self.command_notice = Some("agent_chat_command_login_busy");
            self.command_notice_detail = None;
        }
        let mut confirm_revoke = None;
        let mut cancel_prompt = false;
        super::material_card(ui, theme, |ui| {
            ui.label(
                RichText::new(language::text(language, "agent_chat_extension_oauth_title"))
                    .strong(),
            );
            ui.small(language::text(
                language,
                "agent_chat_extension_oauth_impact",
            ));
            for provider in &providers {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.strong(if provider.name.is_empty() {
                        provider.id.clone()
                    } else {
                        format!("{} · {}", provider.name, provider.id)
                    });
                    ui.weak(format!(
                        "{} · {}",
                        provider.plugin,
                        if provider.connected {
                            language::text(language, "agent_chat_extension_oauth_connected")
                        } else {
                            language::text(language, "agent_chat_extension_oauth_not_connected")
                        }
                    ));
                });
                if !provider.description.is_empty() {
                    ui.small(&provider.description);
                }
                ui.horizontal_wrapped(|ui| {
                    if provider.connected {
                        if ui
                            .add_enabled(
                                can_manage
                                    && self.oauth_busy.is_none()
                                    && self.oauth_prompt.is_none(),
                                egui::Button::new(language::text(
                                    language,
                                    "agent_chat_extension_oauth_refresh",
                                )),
                            )
                            .clicked()
                        {
                            dispatch = Some((provider.id.clone(), OAuthUiAction::Refresh));
                        }
                        if ui
                            .add_enabled(
                                can_manage
                                    && self.oauth_busy.is_none()
                                    && self.oauth_prompt.is_none(),
                                egui::Button::new(language::text(
                                    language,
                                    "agent_chat_extension_oauth_disconnect",
                                )),
                            )
                            .clicked()
                        {
                            confirm_revoke = Some(provider.id.clone());
                        }
                    } else if ui
                        .add_enabled(
                            can_manage && self.oauth_busy.is_none() && self.oauth_prompt.is_none(),
                            egui::Button::new(language::text(
                                language,
                                "agent_chat_extension_oauth_connect",
                            )),
                        )
                        .clicked()
                    {
                        dispatch = Some((provider.id.clone(), OAuthUiAction::Begin));
                    }
                });
            }

            // Keep the current login interaction bound to its provider until
            // the user submits or cancels it.
            if let Some(provider) = self.oauth_revoke_confirmation.as_deref() {
                ui.add_space(4.0);
                ui.colored_label(
                    app_material::warning(),
                    language::text(language, "agent_chat_extension_oauth_revoke_confirm")
                        .replace("{provider}", provider),
                );
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            can_manage && self.oauth_busy.is_none() && self.oauth_prompt.is_none(),
                            egui::Button::new(language::text(
                                language,
                                "agent_chat_extension_oauth_revoke_confirm_button",
                            )),
                        )
                        .clicked()
                    {
                        dispatch = Some((provider.to_owned(), OAuthUiAction::Revoke));
                    }
                    if ui
                        .button(language::text(
                            language,
                            "agent_chat_extension_oauth_cancel",
                        ))
                        .clicked()
                    {
                        confirm_revoke = Some(String::new());
                    }
                });
            }

            if let Some(prompt) = self.oauth_prompt.as_mut() {
                ui.separator();
                ui.strong(&prompt.prompt.title);
                if let Some(url) = prompt.prompt.url.as_deref() {
                    ui.hyperlink_to(
                        language::text(language, "agent_chat_extension_oauth_open_url"),
                        url,
                    );
                }
                for instruction in &prompt.prompt.instructions {
                    ui.label(instruction);
                }
                if prompt.prompt.instructions.is_empty() {
                    ui.small(language::text(
                        language,
                        "agent_chat_extension_oauth_input_instructions",
                    ));
                }
                ui.add(
                    egui::TextEdit::singleline(&mut prompt.input)
                        .password(true)
                        .hint_text(language::text(
                            language,
                            "agent_chat_extension_oauth_input_hint",
                        ))
                        .desired_width(f32::INFINITY),
                );
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            can_manage
                                && self.oauth_busy.is_none()
                                && !prompt.input.trim().is_empty(),
                            egui::Button::new(language::text(
                                language,
                                "agent_chat_extension_oauth_continue",
                            )),
                        )
                        .clicked()
                    {
                        dispatch = Some((
                            prompt.provider.clone(),
                            OAuthUiAction::Exchange(prompt.input.trim().to_owned()),
                        ));
                    }
                    if ui
                        .button(language::text(
                            language,
                            "agent_chat_extension_oauth_cancel",
                        ))
                        .clicked()
                    {
                        cancel_prompt = true;
                    }
                });
            }

            if let Some(provider) = self.oauth_busy.as_deref() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak(
                        language::text(language, "agent_chat_extension_oauth_running")
                            .replace("{provider}", provider),
                    );
                    if ui
                        .button(language::text(
                            language,
                            "agent_chat_extension_oauth_cancel",
                        ))
                        .clicked()
                    {
                        dispatch = Some((provider.to_owned(), OAuthUiAction::Cancel));
                    }
                });
            }

            if let Some((provider, result)) = self.oauth_notice.as_ref() {
                match result {
                    Ok(()) => {
                        let connected = self
                            .oauth_providers
                            .iter()
                            .find(|item| &item.id == provider)
                            .is_some_and(|item| item.connected);
                        ui.label(
                            language::text(
                                language,
                                if connected {
                                    "agent_chat_extension_oauth_connected_notice"
                                } else {
                                    "agent_chat_extension_oauth_disconnected_notice"
                                },
                            )
                            .replace("{provider}", provider),
                        );
                    }
                    Err(failure) => {
                        ui.colored_label(
                            app_material::warning(),
                            language::text(language, oauth_failure_key(*failure)),
                        );
                    }
                }
            }
        });

        if let Some(provider) = confirm_revoke {
            self.oauth_revoke_confirmation = (!provider.is_empty()).then_some(provider);
        }
        if cancel_prompt {
            self.oauth_prompt = None;
        }
        if let Some((provider, action)) = dispatch {
            let accepted = match &action {
                OAuthUiAction::Begin => self
                    .client
                    .as_ref()
                    .is_some_and(|client| client.begin_oauth(provider.clone())),
                OAuthUiAction::Exchange(value) => self
                    .client
                    .as_ref()
                    .is_some_and(|client| client.exchange_oauth(provider.clone(), value.clone())),
                OAuthUiAction::Refresh => self
                    .client
                    .as_ref()
                    .is_some_and(|client| client.refresh_oauth(provider.clone())),
                OAuthUiAction::Revoke => self
                    .client
                    .as_ref()
                    .is_some_and(|client| client.revoke_oauth(provider.clone())),
                OAuthUiAction::Cancel => self
                    .client
                    .as_ref()
                    .is_some_and(app_agent::ChatClient::cancel_oauth),
            };
            if accepted {
                match action {
                    OAuthUiAction::Cancel => {
                        self.oauth_busy = None;
                        self.oauth_prompt = None;
                    }
                    _ => {
                        self.oauth_busy = Some(provider);
                        self.oauth_notice = None;
                        self.oauth_revoke_confirmation = None;
                    }
                }
            } else {
                self.error = Some(ChatFailure::Runtime);
            }
        }
        if self.oauth_busy.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    fn show_export_controls(&mut self, ui: &mut egui::Ui, language: Language, can_export: bool) {
        let mut open_picker = std::mem::take(&mut self.export_picker_requested);
        ui.horizontal(|ui| {
            ui.label(language::text(language, "agent_chat_export_format"));
            ui.add_enabled_ui(can_export, |ui| {
                egui::ComboBox::from_id_salt("agent_chat_export_format")
                    .selected_text(export_format_label(self.export_format, language))
                    .show_ui(ui, |ui| {
                        for format in [
                            app_agent::ChatExportFormat::Markdown,
                            app_agent::ChatExportFormat::Html,
                            app_agent::ChatExportFormat::Jsonl,
                        ] {
                            ui.selectable_value(
                                &mut self.export_format,
                                format,
                                export_format_label(format, language),
                            );
                        }
                    });
            });
            if ui
                .add_enabled(
                    can_export && !self.exporting,
                    egui::Button::new(language::text(language, "agent_chat_export")),
                )
                .clicked()
            {
                open_picker = true;
            }
        });
        if open_picker && can_export && !self.exporting {
            self.open_export_picker(language);
        }
        ui.small(language::text(language, "agent_chat_export_hint"));
        if let Some(path) = &self.exported_path {
            ui.weak(language::text(language, "agent_chat_exported").replace("{path}", path));
        }
        if self.exporting {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak(language::text(language, "agent_chat_exporting"));
            });
        }
    }

    fn open_export_picker(&mut self, language: Language) {
        let format = self.export_format;
        let extension = format.extension();
        let default_name = self
            .current_session_id
            .as_deref()
            .map(short_session_label)
            .map(|id| format!("session-{id}.{extension}"))
            .unwrap_or_else(|| format!("session.{extension}"));
        let selected_path = rfd::FileDialog::new()
            .add_filter(export_filter_label(format, language), &[extension])
            .set_file_name(&default_name)
            .save_file();
        if let Some(path) = selected_path {
            let path = with_export_extension(path, extension);
            if self
                .client
                .as_ref()
                .is_some_and(|client| client.export(format, path))
            {
                self.exporting = true;
                self.exported_path = None;
                self.error = None;
            } else {
                self.error = Some(ChatFailure::Runtime);
            }
        }
    }

    fn request_session_import(&mut self, path: PathBuf) {
        if self
            .client
            .as_ref()
            .is_some_and(|client| client.import_session(path))
        {
            self.importing = true;
            self.error = None;
        } else {
            self.error = Some(ChatFailure::Runtime);
        }
    }

    fn open_import_picker(&mut self, language: Language) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(
                language::text(language, "agent_chat_import_filter"),
                &["jsonl"],
            )
            .pick_file()
        {
            self.request_session_import(path);
        }
    }

    fn poll_clipboard_paste(&mut self, ui: &egui::Ui) {
        let Some(receiver) = self.clipboard_paste_receiver.as_ref() else {
            return;
        };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
                return;
            }
            Err(TryRecvError::Disconnected) => ClipboardPasteResult::default(),
        };
        self.clipboard_paste_receiver = None;
        let target_session = self.clipboard_paste_session_id.take();
        let fallback_text = self.clipboard_paste_fallback_text.take();
        if target_session
            .as_ref()
            .is_some_and(|session_id| session_id != &self.current_session_id)
        {
            return;
        }

        let mut attachment_rejected = result.image_rejected;
        let fallback_text = result.text.or(fallback_text);
        if result.attachments.is_empty() {
            if let Some(text) = fallback_text {
                let composer_id = egui::Id::new("agent-chat-prompt-composer");
                if self.prompt_editor.insert_paste_at_cursor(
                    ui,
                    composer_id,
                    &mut self.input,
                    &text,
                ) {
                    self.reset_prompt_history_navigation();
                    self.sync_editor_change(false);
                }
            }
        } else {
            let existing_bytes = self
                .attachments
                .iter()
                .map(|attachment| attachment.bytes_len)
                .sum::<usize>();
            let incoming_bytes = result
                .attachments
                .iter()
                .map(|attachment| attachment.bytes_len)
                .sum::<usize>();
            let fits = self.attachments.len() + result.attachments.len() <= MAX_CHAT_IMAGES
                && result
                    .attachments
                    .iter()
                    .all(|attachment| attachment.bytes_len <= MAX_CHAT_IMAGE_BYTES)
                && existing_bytes.saturating_add(incoming_bytes) <= MAX_CHAT_IMAGE_TOTAL_BYTES;
            if fits {
                self.attachments.extend(result.attachments);
            } else {
                attachment_rejected = true;
                if let Some(text) = fallback_text {
                    let composer_id = egui::Id::new("agent-chat-prompt-composer");
                    if self.prompt_editor.insert_paste_at_cursor(
                        ui,
                        composer_id,
                        &mut self.input,
                        &text,
                    ) {
                        self.reset_prompt_history_navigation();
                        self.sync_editor_change(false);
                    }
                }
            }
        }
        if attachment_rejected {
            self.error = Some(ChatFailure::Attachment);
        }
    }

    fn poll_external_editor(&mut self) {
        let Some(result) = self
            .external_editor_task
            .as_ref()
            .and_then(ExternalEditorTask::try_recv)
        else {
            return;
        };
        let Some(task) = self.external_editor_task.take() else {
            return;
        };
        self.command_notice_detail = None;
        self.error = None;
        match result {
            Ok(edited)
                if task.session_id == self.current_session_id
                    && task.original_draft == self.input =>
            {
                self.input = edited;
                self.reset_prompt_history_navigation();
                self.sync_editor_change(true);
                self.command_notice = Some("agent_chat_external_editor_applied");
            }
            Ok(_) => {
                self.command_notice = Some("agent_chat_external_editor_stale");
            }
            Err(error) => {
                self.command_notice = Some("agent_chat_external_editor_failed");
                self.command_notice_detail = Some(safe_external_editor_detail(&error));
            }
        }
    }

    fn poll(&mut self, ui: &egui::Ui, language: Language) {
        let mut imported_session_to_open = None;
        loop {
            let received = match self.client.as_ref() {
                Some(client) => client.try_recv(),
                None => return,
            };
            match received {
                Ok(ChatEvent::Ready {
                    history,
                    tool_outputs_expanded,
                    model,
                    models,
                    session_id,
                    session_hide_thinking,
                    session_name,
                    sessions,
                    usage,
                    retry_supported,
                    thinking_level,
                    plan_todo_state,
                    queued_messages,
                    resources,
                    extension_commands,
                    extension_capabilities,
                    themes,
                    theme_diagnostics,
                    extension_diagnostics,
                    oauth_providers,
                }) => {
                    self.clear_usage_details();
                    self.tools_selector.reset();
                    self.scoped_models_selector.reset();
                    self.retry_available = retry_supported;
                    self.extension_dialog = None;
                    self.resources_reloading = false;
                    self.resource_reload_rejected = false;
                    self.resource_reload_result = None;
                    self.clear_durable_views();
                    self.extension_commands = extension_commands;
                    self.extension_capabilities = extension_capabilities;
                    self.extension_loader_diagnostics = extension_diagnostics;
                    self.last_editor_change_text.clone_from(&self.input);
                    self.extension_tool_activity.clear();
                    self.extension_command_activity.clear();
                    self.extension_status.clear();
                    self.extension_pet_status = None;
                    self.extension_panels.clear();
                    self.extension_panels_omitted = 0;
                    self.replace_extension_themes(themes, theme_diagnostics);
                    self.oauth_providers = oauth_providers;
                    self.oauth_busy = None;
                    self.oauth_prompt = None;
                    self.oauth_revoke_confirmation = None;
                    self.oauth_notice = None;
                    self.extension_command_running = false;
                    self.extension_command_flow = None;
                    self.extension_command_output = None;
                    self.extension_command_markdown = None;
                    self.reset_prompt_history_navigation();
                    self.messages = history;
                    self.tool_outputs_expanded = tool_outputs_expanded;
                    self.plan_todo_panel.set_state(plan_todo_state);
                    self.tool_outputs_expansion_pending = None;
                    self.show_latest_transcript();
                    self.model = Some(model);
                    self.available_models = models;
                    self.pending_model = None;
                    self.provider_selection_mode = false;
                    self.provider_switch_persist = false;
                    self.pending_thinking_level = None;
                    self.thinking_level = Some(thinking_level);
                    self.session_hide_thinking = session_hide_thinking;
                    self.thinking_visibility_override_pending = false;
                    self.clear_tree();
                    if !matches!(&self.target, app_agent::ChatSessionTarget::Ephemeral) {
                        self.target = app_agent::ChatSessionTarget::Resume(session_id.clone());
                    }
                    self.current_session_id = Some(session_id);
                    self.session_name = session_name.clone().unwrap_or_default();
                    self.saved_session_name = session_name.unwrap_or_default();
                    self.session_name_saving = false;
                    self.reset_extension_rendering();
                    self.sessions = sessions;
                    self.usage = usage;
                    self.queued_messages = queued_messages;
                    self.resources = resources;
                    self.pending_queue_submission = None;
                    self.queue_clear_pending = false;
                    self.queue_restore_pending = false;
                    self.queue_restore_notice = None;
                    self.ready = true;
                    self.error = None;
                }
                Ok(ChatEvent::ModelChanged {
                    model,
                    thinking_level,
                }) => {
                    let persist_provider_switch = std::mem::take(&mut self.provider_switch_persist);
                    self.model = Some(model.clone());
                    self.pending_model = None;
                    self.thinking_level = Some(thinking_level);
                    self.error = None;
                    if persist_provider_switch {
                        if persist_provider_model_default(&model) {
                            self.command_notice = Some("agent_chat_command_provider_switched");
                            self.command_notice_detail =
                                Some(format!("{} · {}", model.provider, model.id));
                        } else {
                            self.command_notice =
                                Some("agent_chat_command_provider_default_save_failed");
                            self.command_notice_detail = None;
                        }
                    }
                }
                Ok(ChatEvent::ThinkingLevelChanged(level)) => {
                    self.thinking_level = Some(level);
                    self.pending_thinking_level = None;
                    self.error = None;
                }
                Ok(ChatEvent::ThinkingVisibilityOverrideChanged(result)) => {
                    self.thinking_visibility_override_pending = false;
                    match result {
                        Ok(hidden) => {
                            self.session_hide_thinking = hidden;
                            self.error = None;
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
                Ok(ChatEvent::ToolOutputsExpanded(result)) => {
                    match result {
                        Ok(expanded) => {
                            self.tool_outputs_expanded = expanded;
                            self.error = None;
                        }
                        Err(error) => {
                            if let Some(requested) = self.tool_outputs_expansion_pending {
                                self.tool_outputs_expanded = !requested;
                            }
                            self.command_notice = Some("agent_chat_tool_output_save_failed");
                            self.error = Some(error);
                        }
                    }
                    self.tool_outputs_expansion_pending = None;
                }
                Ok(ChatEvent::QueueUpdated(messages)) => {
                    self.queued_messages = messages;
                }
                Ok(ChatEvent::QueueRestored(result)) => {
                    self.queue_restore_pending = false;
                    match result {
                        Ok(messages) if messages.is_empty() => {
                            self.queued_messages.clear();
                            self.queue_restore_notice = Some(QueueRestoreNotice::Empty);
                            self.error = None;
                        }
                        Ok(messages) => {
                            self.queued_messages.clear();
                            let count = messages.len();
                            let queued_text = messages
                                .iter()
                                .map(|message| message.text.as_str())
                                .collect::<Vec<_>>()
                                .join("\n\n");
                            let merged = merge_queue_text_into_draft(&queued_text, &self.input);
                            self.prompt_editor.set_text_at_end(
                                ui,
                                egui::Id::new("agent-chat-prompt-composer"),
                                &mut self.input,
                                merged,
                            );
                            self.reset_prompt_history_navigation();
                            for message in messages {
                                for image in message.images {
                                    let bytes_len = standard_base64_decoded_len(&image.data)
                                        .unwrap_or(MAX_CHAT_IMAGE_BYTES.saturating_add(1));
                                    let index = self.attachments.len() + 1;
                                    let name =
                                        language::text(language, "agent_chat_queue_image_name")
                                            .replace("{index}", &index.to_string());
                                    self.attachments.push(ChatAttachment {
                                        name,
                                        image,
                                        bytes_len,
                                    });
                                }
                            }
                            self.sync_editor_change(false);
                            self.queue_restore_notice = Some(QueueRestoreNotice::Restored(count));
                            self.error = None;
                        }
                        Err(error) => {
                            self.queue_restore_notice = None;
                            self.error = Some(error);
                        }
                    }
                }
                Ok(ChatEvent::QueueAccepted { kind, text }) => {
                    let accepted_draft = self
                        .pending_queue_submission
                        .as_ref()
                        .filter(|pending| pending.kind == kind && pending.submitted_text == text)
                        .map(|pending| pending.draft_text.clone());
                    if let Some(draft_text) = accepted_draft {
                        self.pending_queue_submission = None;
                        if self.input.trim() == draft_text {
                            self.input.clear();
                            self.sync_editor_change(true);
                            self.attachments.clear();
                            self.text_attachments.clear();
                            self.text_attachment_error = false;
                        }
                        self.error = None;
                    }
                }
                Ok(ChatEvent::QueueCleared) => {
                    self.queued_messages.clear();
                    self.queue_clear_pending = false;
                    self.queue_restore_notice = None;
                }
                Ok(ChatEvent::Usage(usage)) => {
                    self.usage = Some(usage);
                    self.clear_usage_details();
                }
                Ok(ChatEvent::UsageDetails { request_id, result }) => {
                    if request_id == self.usage_details_generation {
                        self.usage_details_busy = false;
                        match result {
                            Ok(details) => {
                                self.usage_details = Some(details);
                                self.usage_details_error = false;
                            }
                            Err(_) => {
                                self.usage_details = None;
                                self.usage_details_error = true;
                            }
                        }
                    }
                }
                Ok(ChatEvent::Compacted {
                    history,
                    sessions,
                    usage,
                    retry_supported,
                    plan_todo_state,
                }) => {
                    self.clear_durable_views();
                    self.clear_usage_details();
                    self.messages = history;
                    self.plan_todo_panel.set_state(plan_todo_state);
                    self.show_latest_transcript();
                    self.sessions = sessions;
                    if usage.is_some() {
                        self.usage = usage;
                    }
                    self.retry_available = retry_supported;
                    self.compacting = false;
                    self.clear_tree();
                    self.error = None;
                }
                Ok(ChatEvent::TreeLoaded {
                    targets,
                    current_entry_id,
                }) => {
                    let previous_selection = self.tree_selected.clone();
                    let preserve_selection = self.tree_loaded
                        && previous_selection.as_ref().is_some_and(|selected| {
                            targets.iter().any(|target| &target.id == selected)
                        });
                    self.tree_targets = targets;
                    self.current_tree_entry_id = current_entry_id.clone();
                    self.tree_selected = if preserve_selection {
                        previous_selection
                    } else {
                        current_entry_id
                    };
                    self.tree_label_saving = false;
                    self.tree_label_entry_id = self.tree_selected.clone();
                    self.tree_label_draft = self
                        .tree_selected
                        .as_ref()
                        .and_then(|id| self.tree_targets.iter().find(|target| &target.id == id))
                        .and_then(|target| target.entry_label.clone())
                        .unwrap_or_default();
                    self.tree_loading = false;
                    self.tree_loaded = true;
                    self.tree_visible = true;
                    self.error = None;
                }
                Ok(ChatEvent::Navigated {
                    history,
                    current_entry_id,
                    usage,
                    retry_supported,
                    plan_todo_state,
                }) => {
                    self.clear_durable_views();
                    self.clear_usage_details();
                    if let Some(history) = history {
                        self.messages = history;
                        self.show_latest_transcript();
                    }
                    self.plan_todo_panel.set_state(plan_todo_state);
                    self.current_tree_entry_id = current_entry_id.clone();
                    self.tree_selected = current_entry_id.clone();
                    self.tree_label_entry_id = current_entry_id.clone();
                    self.tree_label_draft = current_entry_id
                        .as_ref()
                        .and_then(|id| self.tree_targets.iter().find(|target| &target.id == id))
                        .and_then(|target| target.entry_label.clone())
                        .unwrap_or_default();
                    if usage.is_some() {
                        self.usage = usage;
                    }
                    self.retry_available = retry_supported;
                    self.navigating_tree = false;
                    self.error = None;
                }
                Ok(ChatEvent::Exported { path }) => {
                    self.exporting = false;
                    self.exported_path = Some(path.to_string_lossy().into_owned());
                    self.error = None;
                }
                Ok(ChatEvent::ShareTranscript(result)) => {
                    self.sharing.set_transcript(result);
                }
                Ok(ChatEvent::ToolsLoaded(result)) => match result {
                    Ok(state) => self.tools_selector.loaded(state),
                    Err(_) => self.tools_selector.load_failed(),
                },
                Ok(ChatEvent::ToolsUpdated(result)) => match result {
                    Ok(state) => {
                        self.tools_selector.save_succeeded(state);
                        self.command_notice = Some("agent_chat_command_tools_updated");
                        self.command_notice_detail = None;
                        self.error = None;
                    }
                    Err(_) => self.tools_selector.save_failed(),
                },
                Ok(ChatEvent::ToolApprovalRequired(request)) => {
                    if request.tool_name == "durable"
                        && request.id
                            != format!("ui-durable-status-{}", self.durable_status_generation)
                    {
                        self.clear_durable_views();
                    }
                    if !self
                        .tool_approvals
                        .iter()
                        .any(|pending| pending.id == request.id)
                    {
                        self.tool_approvals.push(request);
                    }
                }
                Ok(ChatEvent::ExtensionToolActivity(activity)) => {
                    if let Some(existing) = self
                        .extension_tool_activity
                        .iter_mut()
                        .find(|existing| existing.id == activity.id)
                    {
                        *existing = activity;
                    } else {
                        self.extension_tool_activity.push(activity);
                        if self.extension_tool_activity.len() > 64 {
                            self.extension_tool_activity.remove(0);
                        }
                    }
                }
                Ok(ChatEvent::ExtensionStatus { text, pet }) => {
                    self.extension_status = text;
                    self.extension_pet_status = pet;
                }
                Ok(ChatEvent::ExtensionPanels { panels, omitted }) => {
                    self.extension_panels = panels;
                    self.extension_panels_omitted = omitted;
                }
                Ok(ChatEvent::ExtensionEditorText(edit)) => {
                    self.apply_extension_editor_text(edit);
                }
                Ok(ChatEvent::ExtensionEditorTextRejected) => {
                    self.extension_auto_send = None;
                    self.extension_editor_notice = Some("agent_chat_extension_text_too_long");
                }
                Ok(ChatEvent::DurableStatusResult { request_id, result }) => {
                    if request_id == self.durable_status_generation {
                        self.durable_status_busy = false;
                        match result {
                            Ok(status) => {
                                self.durable_status = Some(status);
                                self.durable_status_error = false;
                            }
                            Err(_) => {
                                self.durable_status = None;
                                self.durable_status_error = true;
                            }
                        }
                    }
                }
                Ok(ChatEvent::DurableRunsPage { request_id, result }) => {
                    if request_id == self.durable_history_generation {
                        self.durable_history_busy = false;
                        match result {
                            Ok(page) => {
                                if let Some(runs) =
                                    page.get("runs").and_then(serde_json::Value::as_array)
                                {
                                    self.durable_history.extend(runs.iter().cloned());
                                    self.durable_history_scanned_records = self
                                        .durable_history_scanned_records
                                        .saturating_add(durable_count(page.get("scannedRecords")));
                                    self.durable_history_unavailable_runs = self
                                        .durable_history_unavailable_runs
                                        .saturating_add(durable_count(page.get("unavailableRuns")));
                                    self.durable_history_cursor = page
                                        .get("next")
                                        .filter(|cursor| !cursor.is_null())
                                        .cloned();
                                    self.durable_history_loaded = true;
                                    self.durable_history_error = false;
                                } else {
                                    self.durable_history_cursor = None;
                                    self.durable_history_error = true;
                                }
                            }
                            Err(_) => {
                                self.durable_history_cursor = None;
                                self.durable_history_error = true;
                            }
                        }
                    }
                }
                Ok(ChatEvent::ExtensionDialogRequested(request)) => {
                    if self
                        .extension_dialog
                        .as_ref()
                        .is_none_or(|pending| pending.request_id != request.request_id)
                    {
                        self.extension_dialog = Some(ExtensionDialogDraft::from_request(request));
                    }
                }
                Ok(ChatEvent::ExtensionDialogClosed) => {
                    self.extension_dialog = None;
                }
                Ok(ChatEvent::ExtensionCommandResult {
                    name,
                    result,
                    execution_ms,
                    plan_todo_state,
                    plan_todo_updated,
                }) => {
                    self.plan_todo_panel.set_state(plan_todo_state);
                    self.extension_command_running = false;
                    self.extension_command_flow = None;
                    self.extension_command_output = None;
                    self.extension_command_markdown = None;
                    self.extension_command_activity
                        .push(app_agent::ChatExtensionCommandActivity {
                            name: bounded_extension_activity_name(&name),
                            state: if result.is_ok() {
                                app_agent::ChatExtensionCommandActivityState::Succeeded
                            } else {
                                app_agent::ChatExtensionCommandActivityState::Failed
                            },
                            execution_ms,
                        });
                    if self.extension_command_activity.len() > 64 {
                        self.extension_command_activity.remove(0);
                    }
                    if plan_todo_updated {
                        continue;
                    }
                    match result {
                        Ok(Some(value)) if value.is_null() => {}
                        Ok(Some(value)) => {
                            if let Some(flow) = ExtensionCommandFlow::from_result(name, &value) {
                                self.extension_command_flow = Some(flow);
                            } else {
                                let fallback = value.to_string();
                                let message = value
                                    .get("text")
                                    .and_then(serde_json::Value::as_str)
                                    .unwrap_or(&fallback);
                                let message = bounded_extension_output(message);
                                if value.get("markdown").and_then(serde_json::Value::as_bool)
                                    == Some(true)
                                    && !message.is_empty()
                                {
                                    let mut markdown = MarkdownMessage::new();
                                    markdown.set_content(&message);
                                    self.extension_command_markdown = Some(markdown);
                                } else if !message.is_empty() {
                                    self.extension_command_output = Some(message);
                                }
                            }
                        }
                        Ok(None) => {}
                        Err(error) => {
                            self.extension_command_output = Some(bounded_dialog_text(&error));
                        }
                    }
                }
                Ok(ChatEvent::ExtensionRenderBatch { batch_id, results }) => {
                    if self.extension_render_batch == Some(batch_id) {
                        self.extension_render_results = results
                            .into_iter()
                            .map(|result| (result.key.clone(), result))
                            .collect();
                    }
                }
                Ok(ChatEvent::OAuthInteraction { provider, prompt }) => {
                    self.oauth_busy = None;
                    self.oauth_prompt = Some(OAuthInteractionDraft {
                        provider,
                        prompt,
                        input: String::new(),
                    });
                    self.oauth_notice = None;
                }
                Ok(ChatEvent::OAuthConnected(provider)) => {
                    self.oauth_busy = None;
                    self.oauth_prompt = None;
                    self.oauth_revoke_confirmation = None;
                    if let Some(item) = self
                        .oauth_providers
                        .iter_mut()
                        .find(|item| item.id == provider)
                    {
                        item.connected = true;
                    }
                    self.oauth_notice = Some((provider, Ok(())));
                }
                Ok(ChatEvent::OAuthDisconnected(provider)) => {
                    self.oauth_busy = None;
                    self.oauth_prompt = None;
                    self.oauth_revoke_confirmation = None;
                    if let Some(item) = self
                        .oauth_providers
                        .iter_mut()
                        .find(|item| item.id == provider)
                    {
                        item.connected = false;
                    }
                    self.oauth_notice = Some((provider, Ok(())));
                }
                Ok(ChatEvent::OAuthFailed { provider, failure }) => {
                    self.oauth_busy = None;
                    self.oauth_notice = Some((provider, Err(failure)));
                }
                Ok(ChatEvent::OAuthCancelled(_)) => {
                    self.oauth_busy = None;
                    self.oauth_prompt = None;
                    self.oauth_notice = None;
                }
                Ok(ChatEvent::SessionNameChanged(result)) => {
                    self.session_name_saving = false;
                    match result {
                        Ok(name) => {
                            let name = name.unwrap_or_default();
                            self.session_name = name.clone();
                            self.saved_session_name = name;
                            self.error = None;
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
                Ok(ChatEvent::SessionImported(session_id)) => {
                    self.importing = false;
                    imported_session_to_open = Some(session_id);
                }
                Ok(ChatEvent::SessionForked {
                    history,
                    tool_outputs_expanded,
                    model,
                    models,
                    session_id,
                    session_hide_thinking,
                    session_name,
                    sessions,
                    usage,
                    retry_supported,
                    thinking_level,
                    plan_todo_state,
                    queued_messages,
                    resources,
                    extension_commands,
                    extension_capabilities,
                    themes,
                    theme_diagnostics,
                    extension_diagnostics,
                    oauth_providers,
                }) => {
                    self.tools_selector.reset();
                    self.scoped_models_selector.reset();
                    self.usage_details_open_requested = false;
                    self.reset_prompt_history_navigation();
                    self.messages = history;
                    self.tool_outputs_expanded = tool_outputs_expanded;
                    self.plan_todo_panel.set_state(plan_todo_state);
                    self.tool_outputs_expansion_pending = None;
                    self.show_latest_transcript();
                    self.clear_durable_views();
                    self.clear_usage_details();
                    self.extension_dialog = None;
                    self.resources_reloading = false;
                    self.resource_reload_rejected = false;
                    self.resource_reload_result = None;
                    self.extension_commands = extension_commands;
                    self.extension_capabilities = extension_capabilities;
                    self.extension_loader_diagnostics = extension_diagnostics;
                    self.extension_tool_activity.clear();
                    self.extension_command_activity.clear();
                    self.extension_status.clear();
                    self.extension_pet_status = None;
                    self.extension_auto_send = None;
                    self.extension_editor_notice = None;
                    self.replace_extension_themes(themes, theme_diagnostics);
                    self.oauth_providers = oauth_providers;
                    self.oauth_busy = None;
                    self.oauth_prompt = None;
                    self.oauth_revoke_confirmation = None;
                    self.oauth_notice = None;
                    self.extension_command_running = false;
                    self.extension_command_flow = None;
                    self.extension_command_output = None;
                    self.extension_command_markdown = None;
                    self.model = Some(model);
                    self.available_models = models;
                    self.pending_model = None;
                    self.pending_thinking_level = None;
                    self.thinking_level = Some(thinking_level);
                    self.session_hide_thinking = session_hide_thinking;
                    self.thinking_visibility_override_pending = false;
                    self.target = app_agent::ChatSessionTarget::Resume(session_id.clone());
                    self.current_session_id = Some(session_id);
                    self.session_name = session_name.clone().unwrap_or_default();
                    self.saved_session_name = session_name.unwrap_or_default();
                    self.session_name_saving = false;
                    self.reset_extension_rendering();
                    self.sessions = sessions;
                    self.usage = usage;
                    self.queued_messages = queued_messages;
                    self.resources = resources;
                    self.pending_queue_submission = None;
                    self.queue_clear_pending = false;
                    self.queue_restore_pending = false;
                    self.queue_restore_notice = None;
                    self.retry_available = retry_supported;
                    self.forking = false;
                    self.exported_path = None;
                    self.clear_tree();
                    self.error = None;
                }
                Ok(ChatEvent::ResourcesReloaded {
                    resources,
                    models,
                    model,
                    thinking_level,
                    extension_commands,
                    extension_capabilities,
                    themes,
                    theme_diagnostics,
                    oauth_providers,
                    result,
                }) => {
                    self.resources_reloading = false;
                    self.resource_reload_rejected = false;
                    self.resource_reload_result = Some(result);
                    self.resources = resources;
                    self.available_models = models;
                    self.model = Some(model);
                    self.thinking_level = Some(thinking_level);
                    self.pending_model = None;
                    self.pending_thinking_level = None;
                    self.extension_commands = extension_commands;
                    self.extension_capabilities = extension_capabilities;
                    self.replace_extension_themes(themes, theme_diagnostics);
                    self.oauth_providers = oauth_providers;
                    self.extension_dialog = None;
                    self.extension_command_flow = None;
                    self.extension_command_output = None;
                    self.extension_command_markdown = None;
                    self.reset_extension_rendering();
                    self.error = None;
                }
                Ok(ChatEvent::ExtensionLoaderDiagnostics(diagnostics)) => {
                    self.extension_loader_diagnostics = diagnostics;
                }
                Ok(ChatEvent::ResourceReloadRejected) => {
                    self.resources_reloading = false;
                    self.resource_reload_rejected = true;
                }
                Ok(ChatEvent::Streaming { text, thinking }) => {
                    if let Some(index) = self.streaming_index {
                        if let Some(message) = self.messages.get_mut(index) {
                            message.text = text;
                            message.thinking = thinking;
                        }
                    }
                }
                Ok(ChatEvent::ToolExecutionUpdated(execution)) => {
                    if let Some(message) = self.messages.iter_mut().find(|message| {
                        message
                            .tool_execution
                            .as_ref()
                            .is_some_and(|current| current.call_id == execution.call_id)
                    }) {
                        let mut execution = execution;
                        if let Some(current) = &mut message.tool_execution {
                            if execution.arguments == "{}" {
                                execution.arguments.clone_from(&current.arguments);
                            }
                            if execution.arguments_summary.is_none() {
                                execution
                                    .arguments_summary
                                    .clone_from(&current.arguments_summary);
                            }
                            if execution.skill_name.is_none() {
                                execution.skill_name.clone_from(&current.skill_name);
                            }
                            if execution.edit_diff.is_none() {
                                execution.edit_diff.clone_from(&current.edit_diff);
                            }
                            if current.output_markdown {
                                execution.output_markdown = true;
                            }
                            if let (Some(current), Some(next)) =
                                (&current.bash_details, &mut execution.bash_details)
                            {
                                if next.exit_code.is_none() {
                                    next.exit_code = current.exit_code;
                                }
                                if next.failure_kind.is_none() {
                                    next.failure_kind = current.failure_kind;
                                }
                                next.output_truncated |= current.output_truncated;
                                if next.full_output_path.is_none() {
                                    next.full_output_path.clone_from(&current.full_output_path);
                                }
                                if next.execution_ms.is_none()
                                    && execution.status != ChatToolExecutionStatus::Running
                                {
                                    next.execution_ms = current.execution_ms;
                                }
                            }
                            let bash_completed_with_streamed_output = current.name == "bash"
                                && execution.name == "bash"
                                && execution.status != ChatToolExecutionStatus::Running
                                && !current.output.is_empty();
                            if bash_completed_with_streamed_output {
                                // Bash updates are complete captured-output snapshots. Keep
                                // the streamed display at completion because the final
                                // context result may be truncated for the model.
                                execution.output.clone_from(&current.output);
                                if execution.images.is_empty() {
                                    execution.images.clone_from(&current.images);
                                }
                            }
                            *current = execution;
                        }
                    } else {
                        self.insert_tool_execution(execution);
                    }
                }
                Ok(ChatEvent::PlanTodoUpdated(state)) => {
                    self.plan_todo_panel.set_state(state);
                }
                Ok(ChatEvent::Finished {
                    final_text,
                    failed,
                    history,
                    retry_supported,
                    plan_todo_state,
                }) => {
                    if let Some(state) = plan_todo_state {
                        self.plan_todo_panel.set_state(state);
                    }
                    if let Some(history) = history {
                        self.messages = history;
                        self.show_latest_transcript();
                    } else if let (Some(index), Some(text)) = (self.streaming_index, final_text) {
                        if let Some(message) = self.messages.get_mut(index) {
                            message.text = text;
                        }
                    }
                    self.running = false;
                    self.tool_approvals.clear();
                    self.streaming_index = None;
                    self.clear_tree();
                    self.retry_available = retry_supported;
                    if failed {
                        self.error = Some(ChatFailure::Request);
                    }
                }
                Ok(ChatEvent::Failed(error)) => {
                    self.resources_reloading = false;
                    self.resource_reload_rejected = false;
                    if error == ChatFailure::Extension {
                        self.extension_dialog = None;
                    }
                    if error != ChatFailure::Queue {
                        self.running = false;
                        self.tool_approvals.clear();
                    }
                    if error == ChatFailure::Compact {
                        self.compacting = false;
                        self.clear_tree();
                    }
                    if error == ChatFailure::Export {
                        self.exporting = false;
                    }
                    if error == ChatFailure::Fork {
                        self.forking = false;
                    }
                    if error == ChatFailure::Import {
                        self.importing = false;
                    }
                    if error == ChatFailure::Thinking {
                        self.pending_thinking_level = None;
                    }
                    if error == ChatFailure::Queue {
                        self.pending_queue_submission = None;
                        self.queue_clear_pending = false;
                        self.queue_restore_pending = false;
                    }
                    if error == ChatFailure::Tree {
                        self.tree_loading = false;
                        self.tree_label_saving = false;
                    }
                    if error == ChatFailure::Navigate {
                        self.navigating_tree = false;
                    }
                    if error == ChatFailure::Request {
                        self.clear_tree();
                        if let Some(index) = self.streaming_index {
                            if self
                                .messages
                                .get(index)
                                .is_some_and(|message| message.text.is_empty())
                            {
                                self.messages.remove(index);
                            }
                        }
                        self.retry_available = false;
                    }
                    self.error = Some(error);
                    if error == ChatFailure::Model {
                        self.pending_model = None;
                        self.provider_switch_persist = false;
                    }
                    if error != ChatFailure::Queue {
                        self.streaming_index = None;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.sharing.client_disconnected();
                    self.running = false;
                    self.resources_reloading = false;
                    self.resource_reload_rejected = false;
                    self.extension_command_running = false;
                    self.compacting = false;
                    self.exporting = false;
                    self.forking = false;
                    self.importing = false;
                    self.pending_thinking_level = None;
                    self.pending_queue_submission = None;
                    self.queue_clear_pending = false;
                    self.queue_restore_pending = false;
                    self.queue_restore_notice = None;
                    self.queued_messages.clear();
                    self.tool_approvals.clear();
                    self.clear_tree();
                    self.ready = false;
                    self.error = Some(ChatFailure::Runtime);
                    break;
                }
            }
        }
        if let Some(session_id) = imported_session_to_open {
            self.switch_session(app_agent::ChatSessionTarget::Resume(session_id));
        }
    }

    fn sync_rendered_messages(&mut self) {
        if !self.running {
            let mut requests = self
                .messages
                .iter()
                .filter_map(|message| message.extension_render.clone())
                .map(|mut request| {
                    request.key =
                        extension_render_key(self.current_session_id.as_deref(), &request.key);
                    request
                })
                .collect::<Vec<_>>();
            if requests.len() > MAX_RENDERED_TRANSCRIPT_ITEMS {
                requests = requests.split_off(requests.len() - MAX_RENDERED_TRANSCRIPT_ITEMS);
            }
            if self.extension_render_requests.as_ref() != Some(&requests) {
                self.extension_render_results.clear();
                self.extension_render_batch = None;
                if requests.is_empty() {
                    self.extension_render_requests = Some(requests);
                } else {
                    self.extension_render_next_batch =
                        self.extension_render_next_batch.wrapping_add(1);
                    let batch_id = self.extension_render_next_batch;
                    if self
                        .client
                        .as_ref()
                        .is_some_and(|client| client.render_extensions(batch_id, requests.clone()))
                    {
                        self.extension_render_batch = Some(batch_id);
                    }
                    self.extension_render_requests = Some(requests);
                }
            }
        }
        self.rendered_messages
            .resize_with(self.messages.len(), MarkdownMessage::new);
        self.rendered_messages.truncate(self.messages.len());
        self.rendered_thinking_messages
            .resize_with(self.messages.len(), MarkdownMessage::new);
        self.rendered_thinking_messages
            .truncate(self.messages.len());
        let streaming_index = self.streaming_index;
        for (index, ((message, rendered), thinking_rendered)) in self
            .messages
            .iter()
            .zip(&mut self.rendered_messages)
            .zip(&mut self.rendered_thinking_messages)
            .enumerate()
        {
            let rendered_text = if let Some(execution) = &message.tool_execution {
                if self.tool_outputs_expanded {
                    if execution.skill_name.is_some() {
                        strip_skill_frontmatter(&execution.output)
                    } else {
                        execution.output.as_str()
                    }
                } else {
                    ""
                }
            } else {
                message
                    .extension_render
                    .as_ref()
                    .and_then(|request| {
                        let key =
                            extension_render_key(self.current_session_id.as_deref(), &request.key);
                        self.extension_render_results
                            .get(&key)
                            .filter(|result| result.markdown)
                            .map(|result| result.text.as_str())
                    })
                    .unwrap_or(&message.text)
            };
            rendered.set_content_with_link_scan(rendered_text, streaming_index != Some(index));
            thinking_rendered
                .set_content_with_link_scan(&message.thinking, streaming_index != Some(index));
        }
    }

    fn reset_extension_rendering(&mut self) {
        self.extension_render_results.clear();
        self.extension_render_requests = None;
        self.extension_render_batch = None;
    }

    fn send(&mut self, language: Language) {
        self.send_with_extension_command(true, language);
    }

    fn send_with_extension_command(&mut self, allow_extension_command: bool, language: Language) {
        self.extension_auto_send = None;
        self.extension_editor_notice = None;
        if !self.image_attachments_fit_limits() {
            self.error = Some(ChatFailure::Attachment);
            return;
        }
        self.queue_restore_notice = None;
        let draft_text = self.input.trim().to_owned();
        if draft_text.is_empty() && self.attachments.is_empty() && self.text_attachments.is_empty()
        {
            return;
        }
        self.command_notice = None;
        self.command_notice_detail = None;
        self.command_markdown = None;

        if allow_extension_command {
            if let Some(command) = chat_slash_command_invocation(
                &self.input,
                &self.extension_commands,
                &self.resources,
            ) {
                let command_accepts_attachments = matches!(
                    command,
                    ChatSlashCommand::Clear
                        | ChatSlashCommand::Exit
                        | ChatSlashCommand::Settings
                        | ChatSlashCommand::Images
                        | ChatSlashCommand::Theme(_)
                        | ChatSlashCommand::UnknownTheme(_)
                        | ChatSlashCommand::Trust(_)
                        | ChatSlashCommand::InvalidTrust
                        | ChatSlashCommand::Login(_)
                        | ChatSlashCommand::Logout(_)
                        | ChatSlashCommand::Tools
                        | ChatSlashCommand::Skills
                        | ChatSlashCommand::UnknownSkill(_)
                        | ChatSlashCommand::Hotkeys
                        | ChatSlashCommand::ScopedModels
                        | ChatSlashCommand::Provider(_)
                        | ChatSlashCommand::Model(_)
                        | ChatSlashCommand::Thinking(_)
                        | ChatSlashCommand::Usage
                        | ChatSlashCommand::Copy
                        | ChatSlashCommand::Share
                        | ChatSlashCommand::Export(_)
                        | ChatSlashCommand::InvalidExportFormat
                        | ChatSlashCommand::Import(_)
                        | ChatSlashCommand::Name(_)
                        | ChatSlashCommand::Compact
                        | ChatSlashCommand::Context
                        | ChatSlashCommand::Version
                        | ChatSlashCommand::Changelog { .. }
                        | ChatSlashCommand::InvalidChangelogArguments
                        | ChatSlashCommand::Fork
                        | ChatSlashCommand::Session
                        | ChatSlashCommand::Tree
                        | ChatSlashCommand::Help
                        | ChatSlashCommand::Reload
                        | ChatSlashCommand::UnsupportedBuiltin
                );
                if command_accepts_attachments
                    || (self.attachments.is_empty() && self.text_attachments.is_empty())
                {
                    if self.dispatch_chat_slash_command(command, language) {
                        self.input.clear();
                        self.sync_editor_change(true);
                        self.reset_prompt_history_navigation();
                    }
                    return;
                }
            }
        }

        let prompt = prompt_with_text_attachments(&draft_text, &self.text_attachments);
        let images = self
            .attachments
            .iter()
            .map(|attachment| attachment.image.clone())
            .collect::<Vec<_>>();
        let sent = self
            .client
            .as_ref()
            .is_some_and(|client| client.send_prompt(prompt.clone(), images.clone()));
        if sent {
            self.messages.push(ChatMessage {
                role: ChatRole::User,
                text: prompt,
                thinking: String::new(),
                images,
                extension_render: None,
                tool_execution: None,
            });
            self.messages.push(ChatMessage {
                role: ChatRole::Assistant,
                text: String::new(),
                thinking: String::new(),
                images: Vec::new(),
                extension_render: None,
                tool_execution: None,
            });
            self.show_latest_transcript();
            self.streaming_index = Some(self.messages.len() - 1);
            self.input.clear();
            self.sync_editor_change(true);
            self.reset_prompt_history_navigation();
            self.attachments.clear();
            self.text_attachments.clear();
            self.text_attachment_error = false;
            self.running = true;
            self.retry_available = false;
            self.error = None;
        } else {
            self.error = Some(ChatFailure::Runtime);
        }
    }

    fn show_latest_transcript(&mut self) {
        self.transcript_history_page = 0;
        self.transcript_scroll_to_latest = true;
    }

    fn insert_tool_execution(&mut self, execution: ChatToolExecution) {
        let Some(streaming_index) = self.streaming_index else {
            self.messages.push(ChatMessage {
                role: ChatRole::Tool,
                text: String::new(),
                thinking: String::new(),
                images: Vec::new(),
                extension_render: None,
                tool_execution: Some(execution),
            });
            self.show_latest_transcript();
            return;
        };
        let Some(streaming_message) = self.messages.get(streaming_index) else {
            self.streaming_index = None;
            self.messages.push(ChatMessage {
                role: ChatRole::Tool,
                text: String::new(),
                thinking: String::new(),
                images: Vec::new(),
                extension_render: None,
                tool_execution: Some(execution),
            });
            self.show_latest_transcript();
            return;
        };
        let empty_streaming_placeholder = streaming_message.role == ChatRole::Assistant
            && streaming_message.text.is_empty()
            && streaming_message.thinking.is_empty()
            && streaming_message.images.is_empty();
        if empty_streaming_placeholder {
            self.messages.remove(streaming_index);
        }
        let tool_index = if empty_streaming_placeholder {
            streaming_index
        } else {
            streaming_index.saturating_add(1).min(self.messages.len())
        };
        self.messages.insert(
            tool_index,
            ChatMessage {
                role: ChatRole::Tool,
                text: String::new(),
                thinking: String::new(),
                images: Vec::new(),
                extension_render: None,
                tool_execution: Some(execution),
            },
        );
        let assistant_index = tool_index.saturating_add(1).min(self.messages.len());
        self.messages.insert(
            assistant_index,
            ChatMessage {
                role: ChatRole::Assistant,
                text: String::new(),
                thinking: String::new(),
                images: Vec::new(),
                extension_render: None,
                tool_execution: None,
            },
        );
        self.streaming_index = Some(assistant_index);
        self.show_latest_transcript();
    }

    fn navigate_transcript_history(
        &mut self,
        navigation: TranscriptPageDirection,
        language: Language,
    ) {
        self.command_notice = None;
        self.command_notice_detail = None;
        self.error = None;
        if !self.can_manage_turn() {
            self.command_notice = Some("agent_chat_command_history_busy");
            return;
        }

        let message_count = self.messages.len();
        if message_count == 0 {
            self.command_notice = Some("agent_chat_history_page_empty");
            return;
        }
        let page_count = message_count.saturating_add(TRANSCRIPT_HISTORY_PAGE_SIZE - 1)
            / TRANSCRIPT_HISTORY_PAGE_SIZE;
        let current_page = self
            .transcript_history_page
            .min(page_count.saturating_sub(1));
        let next_page = match navigation {
            TranscriptPageDirection::Older => (current_page + 1).min(page_count - 1),
            TranscriptPageDirection::Newer => current_page.saturating_sub(1),
            TranscriptPageDirection::Latest => 0,
        };
        if next_page == current_page && !matches!(navigation, TranscriptPageDirection::Latest) {
            self.command_notice = Some(match navigation {
                TranscriptPageDirection::Older => "agent_chat_command_history_oldest",
                TranscriptPageDirection::Newer => "agent_chat_command_history_latest",
                TranscriptPageDirection::Latest => unreachable!(),
            });
            return;
        }

        self.transcript_history_page = next_page;
        self.transcript_scroll_to_latest = true;
        let page_end =
            message_count.saturating_sub(next_page.saturating_mul(TRANSCRIPT_HISTORY_PAGE_SIZE));
        let page_start = page_end.saturating_sub(TRANSCRIPT_HISTORY_PAGE_SIZE);
        self.command_notice = Some("agent_chat_command_history_page");
        self.command_notice_detail = Some(
            language::text(language, "agent_chat_history_page_status")
                .replace("{start}", &(page_start + 1).to_string())
                .replace("{end}", &page_end.to_string())
                .replace("{total}", &message_count.to_string()),
        );
        self.error = None;
    }

    fn reset_prompt_history_navigation(&mut self) {
        self.prompt_history_cursor = None;
        self.prompt_history_draft = None;
    }

    fn navigate_prompt_history(&mut self, previous: bool) {
        let mut history = Vec::with_capacity(MAX_PROMPT_HISTORY_ENTRIES);
        let mut history_bytes = 0_usize;
        for message in self.messages.iter().rev() {
            if message.role != ChatRole::User
                || message.text.trim().is_empty()
                || message.text.len() > MAX_PROMPT_HISTORY_ENTRY_BYTES
            {
                continue;
            }
            let Some(total_bytes) = history_bytes.checked_add(message.text.len()) else {
                break;
            };
            if total_bytes > MAX_PROMPT_HISTORY_TOTAL_BYTES {
                break;
            }
            history_bytes = total_bytes;
            history.push(message.text.clone());
            if history.len() >= MAX_PROMPT_HISTORY_ENTRIES {
                break;
            }
        }
        if history.is_empty() {
            return;
        }

        let cursor = if previous {
            match self.prompt_history_cursor {
                Some(index) if index + 1 < history.len() => index + 1,
                Some(_) => return,
                None if self.input.is_empty() => {
                    self.prompt_history_draft = Some(self.input.clone());
                    0
                }
                None => return,
            }
        } else {
            match self.prompt_history_cursor {
                Some(0) => {
                    self.input = self.prompt_history_draft.take().unwrap_or_default();
                    self.prompt_history_cursor = None;
                    return;
                }
                Some(index) => index - 1,
                None => return,
            }
        };

        self.prompt_history_cursor = Some(cursor);
        self.input = history[cursor].clone();
    }

    fn retry_turn(&mut self) {
        if !self
            .messages
            .iter()
            .any(|message| message.role == ChatRole::User)
        {
            self.retry_available = false;
            return;
        }

        if self.client.as_ref().is_some_and(|client| client.retry()) {
            self.messages.push(ChatMessage {
                role: ChatRole::Assistant,
                text: String::new(),
                thinking: String::new(),
                images: Vec::new(),
                extension_render: None,
                tool_execution: None,
            });
            self.show_latest_transcript();
            self.streaming_index = Some(self.messages.len() - 1);
            self.running = true;
            self.retry_available = false;
            self.error = None;
        } else {
            self.error = Some(ChatFailure::Runtime);
        }
    }

    fn show_theme_choice_selector(
        &mut self,
        context: &egui::Context,
        language: Language,
        preferences: &mut crate::user_preferences::UserPreferences,
    ) {
        if !self.theme_choice_selector_open {
            return;
        }

        let mut open = true;
        let mut selected = false;
        egui::Window::new(language::text(language, "agent_chat_command_theme_title"))
            .id(egui::Id::new("agent_chat_theme_selector"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .open(&mut open)
            .show(context, |ui| {
                ui.label(language::text(
                    language,
                    "agent_chat_command_theme_description",
                ));
                for (choice, key) in [
                    (crate::theme_choice::ThemeChoice::System, "theme_system"),
                    (crate::theme_choice::ThemeChoice::Light, "theme_light"),
                    (crate::theme_choice::ThemeChoice::Dark, "theme_dark"),
                ] {
                    selected |= ui
                        .selectable_value(
                            &mut preferences.theme,
                            choice,
                            language::text(language, key),
                        )
                        .changed();
                }
            });
        self.theme_choice_selector_open = open && !selected;
        if selected {
            context.request_repaint();
        }
    }

    fn show_image_preview_selector(&mut self, context: &egui::Context, language: Language) {
        if !self.image_preview_selector_open {
            return;
        }

        let mut open = true;
        let mut selected = self.image_preview_selector_selection;
        let mut apply = false;
        let mut cancel = false;
        egui::Window::new(language::text(language, "agent_chat_command_images_title"))
            .id(egui::Id::new("agent_chat_images_selector"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .open(&mut open)
            .show(context, |ui| {
                ui.label(language::text(
                    language,
                    "agent_chat_command_images_description",
                ));
                ui.radio_value(
                    &mut selected,
                    true,
                    language::text(language, "agent_chat_command_images_show"),
                );
                ui.radio_value(
                    &mut selected,
                    false,
                    language::text(language, "agent_chat_command_images_hide"),
                );
                ui.horizontal(|ui| {
                    if ui
                        .button(language::text(language, "agent_chat_command_images_apply"))
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui
                        .button(language::text(language, "agent_chat_command_images_cancel"))
                        .clicked()
                    {
                        cancel = true;
                    }
                });
            });

        self.image_preview_selector_selection = selected;
        if apply {
            self.image_previews_visible = Some(selected);
            self.command_notice = Some(if selected {
                "agent_chat_command_images_enabled"
            } else {
                "agent_chat_command_images_hidden"
            });
            self.command_notice_detail = None;
            open = false;
        }
        self.image_preview_selector_open = open && !cancel;
    }

    fn show_tools_selector(&mut self, context: &egui::Context, language: Language) {
        let Some(action) = self.tools_selector.show(context, language) else {
            return;
        };
        let requested = match action {
            ToolsSelectorAction::Retry => self
                .client
                .as_ref()
                .is_some_and(app_agent::ChatClient::load_active_tools),
            ToolsSelectorAction::Apply(names) => self
                .client
                .as_ref()
                .is_some_and(|client| client.set_active_tools(names)),
        };
        if !requested {
            if self.tools_selector.is_loading() {
                self.tools_selector.load_failed();
            } else {
                self.tools_selector.save_failed();
            }
        }
        context.request_repaint();
    }

    fn show_scoped_models_selector(&mut self, context: &egui::Context, language: Language) {
        let Some(action) = self.scoped_models_selector.show(context, language) else {
            return;
        };
        match action {
            ScopedModelsAction::Retry => self.scoped_models_selector.retry_load(),
            ScopedModelsAction::Save(scope) => {
                let Ok(mut settings) = app_agent::cli::settings::load_settings() else {
                    self.scoped_models_selector.save_failed();
                    context.request_repaint();
                    return;
                };
                settings.scoped_models = if scope.is_empty() { None } else { Some(scope) };
                if app_agent::cli::settings::save_settings(&settings).is_ok() {
                    let cleared = settings.scoped_models.is_none();
                    self.scoped_models_selector.save_succeeded();
                    self.command_notice = Some(if cleared {
                        "agent_chat_scoped_models_cleared"
                    } else {
                        "agent_chat_scoped_models_saved"
                    });
                    self.command_notice_detail = None;
                    self.error = None;
                } else {
                    self.scoped_models_selector.save_failed();
                }
            }
        }
        context.request_repaint();
    }

    fn cycle_scoped_model(&mut self, backward: bool) {
        let Ok(settings) = app_agent::cli::settings::load_settings() else {
            self.command_notice = Some("agent_chat_scoped_models_load_failed");
            self.command_notice_detail = None;
            return;
        };
        let scope = settings.scoped_models.unwrap_or_default();
        let mut candidates: Vec<_> = if scope.is_empty() {
            self.available_models.clone()
        } else {
            self.available_models
                .iter()
                .filter(|model| model_matches_scope(model, &scope))
                .cloned()
                .collect()
        };
        if let Some(current) = self.model.as_ref() {
            if !candidates
                .iter()
                .any(|candidate| same_model_identity(candidate, current))
            {
                candidates.push(current.clone());
            }
        }
        if candidates.is_empty() {
            self.command_notice = Some("agent_chat_model_cycle_unavailable");
            self.command_notice_detail = None;
            return;
        }
        let next = if let Some(current) = self.model.as_ref() {
            let Some(index) = candidates
                .iter()
                .position(|candidate| same_model_identity(candidate, current))
            else {
                self.command_notice = Some("agent_chat_model_cycle_unavailable");
                self.command_notice_detail = None;
                return;
            };
            let next_index = if backward {
                (index + candidates.len() - 1) % candidates.len()
            } else {
                (index + 1) % candidates.len()
            };
            candidates[next_index].clone()
        } else {
            candidates[0].clone()
        };
        if self
            .model
            .as_ref()
            .is_some_and(|current| same_model_identity(current, &next))
        {
            self.command_notice = Some("agent_chat_model_cycle_unavailable");
            self.command_notice_detail = None;
            return;
        }
        if self
            .client
            .as_ref()
            .is_some_and(|client| client.set_model(next.clone()))
        {
            self.pending_model = Some(model_key(&next));
            self.command_notice = None;
            self.command_notice_detail = None;
            self.error = None;
        } else {
            self.error = Some(ChatFailure::Runtime);
        }
    }

    fn show_model_selector(&mut self, ui: &mut egui::Ui, language: Language) {
        if self.available_models.is_empty() {
            return;
        }
        let current = self.model.as_ref().map(model_key);
        let displayed = self.pending_model.clone().or_else(|| current.clone());
        let mut selected = displayed.clone();
        let mut provider_picker_open = false;
        let focus_model_search = self.model_picker_requested;
        ui.horizontal(|ui| {
            ui.label(language::text(language, "agent_chat_model"));
            ui.add_enabled_ui(
                !self.running
                    && !self.compacting
                    && !self.exporting
                    && !self.forking
                    && !self.tree_loading
                    && !self.navigating_tree
                    && self.pending_model.is_none()
                    && self.pending_thinking_level.is_none()
                    && !self.extension_command_running
                    && self.oauth_busy.is_none()
                    && self.pending_queue_submission.is_none()
                    && !self.queue_clear_pending,
                |ui| {
                    let popup_id = ui
                        .make_persistent_id(egui::Id::new("agent_chat_model_selector"))
                        .with("popup");
                    if self.model_picker_requested {
                        egui::Popup::open_id(ui.ctx(), popup_id);
                        self.model_picker_requested = false;
                    }
                    egui::ComboBox::from_id_salt("agent_chat_model_selector")
                        .selected_text(
                            displayed
                                .as_ref()
                                .and_then(|key| {
                                    self.available_models
                                        .iter()
                                        .find(|model| model_key(model) == *key)
                                })
                                .map(model_label)
                                .unwrap_or_else(|| "—".to_owned()),
                        )
                        .show_ui(ui, |ui| {
                            let search = ui.add(
                                egui::TextEdit::singleline(&mut self.model_picker_filter)
                                    .hint_text(language::text(
                                        language,
                                        "agent_chat_model_search_hint",
                                    ))
                                    .desired_width(260.0),
                            );
                            if focus_model_search {
                                search.request_focus();
                            }
                            ui.separator();

                            let query = self.model_picker_filter.trim().to_lowercase();
                            let matching_models = self
                                .available_models
                                .iter()
                                .filter(|model| chat_model_matches_search(model, &query))
                                .collect::<Vec<_>>();
                            if matching_models.is_empty() {
                                ui.weak(language::text(language, "agent_chat_model_search_empty"));
                            }
                            for model in matching_models {
                                ui.selectable_value(
                                    &mut selected,
                                    Some(model_key(model)),
                                    model_label(model),
                                );
                            }
                        });
                    provider_picker_open = egui::Popup::is_id_open(ui.ctx(), popup_id);
                },
            );
            if self.pending_model.is_some() {
                ui.spinner();
                ui.weak(language::text(language, "agent_chat_model_changing"));
            }
        });
        if selected != displayed {
            if let Some(model) = selected.as_ref().and_then(|key| {
                self.available_models
                    .iter()
                    .find(|model| model_key(model) == *key)
            }) {
                if self
                    .client
                    .as_ref()
                    .is_some_and(|client| client.set_model(model.clone()))
                {
                    self.model_picker_filter.clear();
                    self.pending_model = selected;
                    self.provider_switch_persist = self.provider_selection_mode;
                    self.provider_selection_mode = false;
                    self.error = None;
                } else {
                    self.provider_selection_mode = false;
                    self.error = Some(ChatFailure::Runtime);
                }
            }
        }
        if self.provider_selection_mode && !provider_picker_open && !self.model_picker_requested {
            self.provider_selection_mode = false;
        }
    }

    fn show_thinking_selector(&mut self, ui: &mut egui::Ui, language: Language) {
        let Some(model) = self.model.as_ref() else {
            self.thinking_picker_requested = false;
            return;
        };
        let levels = model.supported_thinking_levels();
        if levels.is_empty() {
            self.thinking_picker_requested = false;
            return;
        }
        let displayed = self
            .pending_thinking_level
            .or(self.thinking_level)
            .unwrap_or_default();
        let mut selected = displayed;
        ui.horizontal(|ui| {
            ui.label(language::text(language, "agent_chat_thinking_level"))
                .on_hover_text(language::text(language, "agent_chat_thinking_hint"));
            ui.add_enabled_ui(
                !self.running
                    && !self.compacting
                    && !self.exporting
                    && !self.forking
                    && !self.tree_loading
                    && !self.navigating_tree
                    && self.pending_model.is_none()
                    && self.pending_thinking_level.is_none()
                    && !self.extension_command_running
                    && self.pending_queue_submission.is_none()
                    && !self.queue_clear_pending,
                |ui| {
                    if self.thinking_picker_requested {
                        let popup_id = ui
                            .make_persistent_id(egui::Id::new("agent_chat_thinking_level"))
                            .with("popup");
                        egui::Popup::open_id(ui.ctx(), popup_id);
                        self.thinking_picker_requested = false;
                    }
                    egui::ComboBox::from_id_salt("agent_chat_thinking_level")
                        .selected_text(thinking_level_label(displayed, language))
                        .show_ui(ui, |ui| {
                            for level in levels {
                                ui.selectable_value(
                                    &mut selected,
                                    level,
                                    thinking_level_label(level, language),
                                );
                            }
                        });
                },
            );
            if self.pending_thinking_level.is_some() {
                ui.spinner();
                ui.weak(language::text(language, "agent_chat_thinking_changing"));
            }
        });
        if selected != displayed {
            if self
                .client
                .as_ref()
                .is_some_and(|client| client.set_thinking_level(selected))
            {
                self.pending_thinking_level = Some(selected);
                self.error = None;
            } else {
                self.error = Some(ChatFailure::Runtime);
            }
        }
    }

    fn cycle_thinking_level(&mut self) {
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let levels = model.supported_thinking_levels();
        if levels.is_empty() {
            return;
        }
        let current = self
            .pending_thinking_level
            .or(self.thinking_level)
            .unwrap_or_default();
        let next = levels
            .iter()
            .position(|level| *level == current)
            .map(|index| levels[(index + 1) % levels.len()])
            .unwrap_or(levels[0]);
        if next == current {
            return;
        }
        if self
            .client
            .as_ref()
            .is_some_and(|client| client.set_thinking_level(next))
        {
            self.pending_thinking_level = Some(next);
            self.error = None;
        } else {
            self.error = Some(ChatFailure::Runtime);
        }
    }

    fn load_thinking_visibility_if_needed(&mut self) {
        let scope = (self.workspace.clone(), self.project_trusted);
        if self.thinking_visibility_scope.as_ref() == Some(&scope) {
            return;
        }
        let project_hidden = if self.project_trusted {
            self.workspace.as_deref().and_then(|workspace| {
                app_agent::cli::settings::load_project_settings(workspace)
                    .into_iter()
                    .find_map(|settings| settings.hide_thinking_block)
            })
        } else {
            None
        };
        let global_hidden = app_agent::cli::settings::load_settings()
            .ok()
            .and_then(|settings| settings.hide_thinking_block);
        self.thinking_blocks_visible = !project_hidden.or(global_hidden).unwrap_or(false);
        self.thinking_visibility_scope = Some(scope);
    }

    fn effective_thinking_blocks_visible(&self) -> bool {
        self.session_hide_thinking
            .map(|hidden| !hidden)
            .unwrap_or(self.thinking_blocks_visible)
    }

    fn set_session_thinking_visibility_override(&mut self, hidden: Option<bool>) {
        if self.thinking_visibility_override_pending {
            return;
        }
        if self
            .client
            .as_ref()
            .is_some_and(|client| client.set_thinking_visibility_override(hidden))
        {
            self.thinking_visibility_override_pending = true;
            self.error = None;
        } else {
            self.error = Some(ChatFailure::Runtime);
        }
    }

    fn toggle_session_thinking_visibility(&mut self) {
        let currently_hidden = self
            .session_hide_thinking
            .unwrap_or(!self.thinking_blocks_visible);
        self.set_session_thinking_visibility_override(Some(!currently_hidden));
    }

    fn save_thinking_visibility(&self, visible: bool) -> Result<(), String> {
        if self.project_trusted {
            if let Some(workspace) = self.workspace.as_deref() {
                if let Some((_, mut settings)) =
                    app_agent::cli::settings::load_active_project_settings(workspace)
                        .map_err(|error| error.to_string())?
                {
                    if settings.hide_thinking_block.is_some() {
                        settings.hide_thinking_block = Some(!visible);
                        return app_agent::cli::settings::save_project_settings(
                            workspace, &settings,
                        );
                    }
                }
            }
        }
        let mut settings =
            app_agent::cli::settings::load_settings().map_err(|error| error.to_string())?;
        settings.hide_thinking_block = Some(!visible);
        app_agent::cli::settings::save_settings(&settings)
    }

    fn show_thinking_visibility_toggle(&mut self, ui: &mut egui::Ui, language: Language) {
        let mut visible = self.thinking_blocks_visible;
        ui.horizontal(|ui| {
            let response = ui
                .add_enabled(
                    !self.thinking_visibility_override_pending,
                    egui::Checkbox::new(
                        &mut visible,
                        language::text(language, "agent_chat_thinking_blocks_default_visible"),
                    ),
                )
                .on_hover_text(language::text(
                    language,
                    "agent_chat_thinking_blocks_description",
                ));
            if response.changed() {
                match self.save_thinking_visibility(visible) {
                    Ok(()) => {
                        self.thinking_blocks_visible = visible;
                        self.error = None;
                    }
                    Err(_) => self.error = Some(ChatFailure::Configuration),
                }
            }
            if self.session_hide_thinking.is_some() {
                ui.small(language::text(
                    language,
                    "agent_chat_thinking_session_override",
                ));
                if ui
                    .add_enabled(
                        !self.thinking_visibility_override_pending && self.oauth_busy.is_none(),
                        egui::Button::new(language::text(
                            language,
                            "agent_chat_thinking_reset_session_override",
                        )),
                    )
                    .clicked()
                {
                    self.set_session_thinking_visibility_override(None);
                }
            }
            if self.thinking_visibility_override_pending {
                ui.spinner();
            }
        });
        if self.session_hide_thinking.is_some() {
            ui.weak(language::text(
                language,
                "agent_chat_thinking_session_override_hint",
            ));
        }
    }

    fn show_session_selector(&mut self, ui: &mut egui::Ui, language: Language) {
        let current = self.current_session_id.clone();
        let ephemeral = self.is_ephemeral_session();
        let mut selected = current.clone();
        let mut create_new = false;
        let mut create_temporary = false;
        let mut fork_current = false;
        let can_manage_session = self.can_manage_session();
        ui.add_enabled_ui(can_manage_session, |ui| {
            ui.horizontal(|ui| {
                ui.label(language::text(language, "agent_chat_session"));
                let selected_text = if ephemeral {
                    language::text(language, "agent_chat_temporary_session_label").to_owned()
                } else {
                    current
                        .as_deref()
                        .map(short_session_label)
                        .unwrap_or_else(|| {
                            language::text(language, "agent_chat_session_unknown").to_owned()
                        })
                };
                if self.session_picker_requested {
                    let popup_id = ui
                        .make_persistent_id(egui::Id::new("agent_chat_session_selector"))
                        .with("popup");
                    egui::Popup::open_id(ui.ctx(), popup_id);
                    self.session_picker_requested = false;
                }
                egui::ComboBox::from_id_salt("agent_chat_session_selector")
                    .selected_text(selected_text)
                    .show_ui(ui, |ui| {
                        for session in &self.sessions {
                            ui.selectable_value(
                                &mut selected,
                                Some(session.id.clone()),
                                short_session_label(&session.id),
                            );
                        }
                    });
                if ui
                    .button(language::text(language, "agent_chat_new_session"))
                    .clicked()
                {
                    create_new = true;
                }
                if ui
                    .button(language::text(language, "agent_chat_temporary_session"))
                    .clicked()
                {
                    create_temporary = true;
                }
                if ui
                    .add_enabled(
                        !ephemeral
                            && can_manage_session
                            && self
                                .messages
                                .iter()
                                .any(|message| message.role == ChatRole::User),
                        egui::Button::new(language::text(language, "agent_chat_fork_session")),
                    )
                    .on_hover_text(language::text(language, "agent_chat_fork_session_hint"))
                    .clicked()
                {
                    fork_current = true;
                }
            });
            if !ephemeral {
                ui.horizontal_wrapped(|ui| {
                    ui.label(language::text(language, "agent_chat_session_name"));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.session_name)
                            .desired_width(220.0)
                            .char_limit(128)
                            .hint_text(language::text(language, "agent_chat_session_name_hint")),
                    );
                    let name = self.session_name.trim().to_owned();
                    if ui
                        .add_enabled(
                            !self.session_name_saving
                                && name != self.saved_session_name
                                && self.client.is_some(),
                            egui::Button::new(language::text(
                                language,
                                "agent_chat_session_name_save",
                            )),
                        )
                        .clicked()
                    {
                        let name = (!name.is_empty()).then_some(name);
                        if self
                            .client
                            .as_ref()
                            .is_some_and(|client| client.set_session_name(name))
                        {
                            self.session_name_saving = true;
                            self.error = None;
                        } else {
                            self.error = Some(ChatFailure::Runtime);
                        }
                    }
                    if self.session_name_saving {
                        ui.spinner();
                    }
                });
            }
        });
        if create_temporary {
            self.switch_session(app_agent::ChatSessionTarget::Ephemeral);
        } else if create_new {
            self.switch_session(app_agent::ChatSessionTarget::New);
        } else if fork_current {
            self.request_fork_current_session();
        } else if selected != current {
            if let Some(session_id) = selected {
                self.switch_session(app_agent::ChatSessionTarget::Resume(session_id));
            }
        }
    }

    fn switch_session(&mut self, target: app_agent::ChatSessionTarget) {
        self.stop_client();
        self.started = false;
        self.ready = false;
        self.running = false;
        self.compacting = false;
        self.exporting = false;
        self.forking = false;
        self.importing = false;
        self.retry_available = false;
        self.session_name.clear();
        self.saved_session_name.clear();
        self.session_name_saving = false;
        self.model = None;
        self.available_models.clear();
        self.pending_model = None;
        self.model_picker_filter.clear();
        self.model_picker_requested = false;
        self.provider_selection_mode = false;
        self.provider_switch_persist = false;
        self.thinking_picker_requested = false;
        self.session_picker_requested = false;
        self.resources_open_requested = false;
        self.settings_view_requested = false;
        self.settings_provider_target = None;
        self.settings_credential_provider_target = None;
        self.settings_credential_removal_target = None;
        self.oauth_login_requested = None;
        self.tools_selector.reset();
        self.scoped_models_selector.reset();
        self.usage_details_open_requested = false;
        self.command_notice = None;
        self.command_notice_detail = None;
        self.command_markdown = None;
        self.current_session_id = None;
        self.messages.clear();
        self.plan_todo_panel
            .set_state(app_agent::ChatPlanTodoState::default());
        self.show_latest_transcript();
        self.attachments.clear();
        self.text_attachments.clear();
        self.text_attachment_error = false;
        self.queued_messages.clear();
        self.pending_queue_submission = None;
        self.queue_clear_pending = false;
        self.queue_restore_pending = false;
        self.queue_restore_notice = None;
        self.streaming_index = None;
        self.input.clear();
        self.last_editor_change_text.clone_from(&self.input);
        self.reset_prompt_history_navigation();
        self.usage = None;
        self.clear_usage_details();
        self.error = None;
        self.exported_path = None;
        self.thinking_level = None;
        self.pending_thinking_level = None;
        self.clear_tree();
        self.target = target;
        self.ensure_started();
    }

    fn clear_tree(&mut self) {
        self.tree_loading = false;
        self.navigating_tree = false;
        self.tree_visible = false;
        self.tree_loaded = false;
        self.tree_targets.clear();
        self.tree_filter.clear();
        self.tree_selected = None;
        self.current_tree_entry_id = None;
        self.tree_label_draft.clear();
        self.tree_label_entry_id = None;
        self.tree_label_saving = false;
    }

    fn stop_client(&mut self) {
        self.sharing.clear_if_idle();
        self.extension_dialog = None;
        self.extension_status.clear();
        self.extension_pet_status = None;
        self.extension_auto_send = None;
        self.extension_editor_notice = None;
        self.extension_editor_focus_requested = false;
        self.extension_command_running = false;
        self.extension_commands.clear();
        self.extension_command_flow = None;
        self.extension_command_output = None;
        self.extension_command_markdown = None;
        self.oauth_providers.clear();
        self.oauth_busy = None;
        self.oauth_prompt = None;
        self.oauth_revoke_confirmation = None;
        self.oauth_notice = None;
        if let Some(client) = self.client.take() {
            client.shutdown();
        }
    }
}

fn is_reserved_pi_builtin(name: &str) -> bool {
    matches!(
        name,
        "help"
            | "?"
            | "clear"
            | "new"
            | "history"
            | "exit"
            | "quit"
            | "q"
            | "version"
            | "v"
            | "changelog"
            | "model"
            | "m"
            | "provider"
            | "thinking"
            | "think"
            | "tools"
            | "images"
            | "session"
            | "resume"
            | "theme"
            | "compact"
            | "copy"
            | "hotkeys"
            | "context"
            | "skills"
            | "usage"
            | "name"
            | "settings"
            | "scoped-models"
            | "export"
            | "import"
            | "share"
            | "fork"
            | "clone"
            | "tree"
            | "trust"
            | "login"
            | "logout"
            | "reload"
    )
}

fn preferred_provider_model(
    models: &[app_agent::ai::Model],
    current: Option<&app_agent::ai::Model>,
    provider_id: &str,
    configured_providers: &[app_agent::ConfiguredProvider],
) -> Option<app_agent::ai::Model> {
    let exact_candidates = models
        .iter()
        .filter(|model| model.provider == provider_id)
        .collect::<Vec<_>>();
    let candidates = if exact_candidates.is_empty() {
        let case_insensitive_provider_ids = models
            .iter()
            .filter(|model| model.provider.eq_ignore_ascii_case(provider_id))
            .map(|model| model.provider.clone())
            .collect::<BTreeSet<_>>();
        if case_insensitive_provider_ids.len() != 1 {
            return None;
        }
        let canonical_provider_id = case_insensitive_provider_ids.first()?;
        models
            .iter()
            .filter(|model| model.provider == *canonical_provider_id)
            .collect::<Vec<_>>()
    } else {
        exact_candidates
    };
    if candidates.is_empty() {
        return None;
    }
    let canonical_provider_id = candidates.first()?.provider.as_str();
    if let Some(current) = current {
        if let Some(model) = candidates
            .iter()
            .find(|model| model_key(model) == model_key(current))
        {
            return Some((*model).clone());
        }
    }

    let settings = app_agent::cli::settings::load_settings().ok();
    let saved_default = settings.as_ref().and_then(|settings| {
        settings
            .default_provider
            .as_deref()
            .filter(|saved_provider| {
                if *saved_provider == canonical_provider_id {
                    return true;
                }
                let matching_provider_ids = models
                    .iter()
                    .filter(|model| model.provider.eq_ignore_ascii_case(saved_provider))
                    .map(|model| model.provider.clone())
                    .collect::<BTreeSet<_>>();
                matching_provider_ids.len() == 1
                    && matching_provider_ids.contains(canonical_provider_id)
            })
            .and(settings.default_model.as_deref())
    });
    if let Some(model) = saved_default.and_then(|model_id| {
        candidates
            .iter()
            .find(|model| model.id.eq_ignore_ascii_case(model_id))
    }) {
        return Some((*model).clone());
    }

    let configured_matches = configured_providers
        .iter()
        .filter(|provider| provider.id.eq_ignore_ascii_case(canonical_provider_id))
        .collect::<Vec<_>>();
    let configured_default = configured_matches
        .iter()
        .find(|provider| provider.id == canonical_provider_id)
        .copied()
        .or_else(|| (configured_matches.len() == 1).then(|| configured_matches[0]))
        .map(|provider| provider.model_id.clone())
        .filter(|model_id| !model_id.is_empty());
    if let Some(model) = configured_default.and_then(|model_id| {
        candidates
            .iter()
            .find(|model| model.id.eq_ignore_ascii_case(&model_id))
    }) {
        return Some((*model).clone());
    }
    candidates.first().map(|model| (*model).clone())
}

fn persist_provider_model_default(model: &app_agent::ai::Model) -> bool {
    let Ok(mut settings) = app_agent::cli::settings::load_settings() else {
        return false;
    };
    settings.default_provider = Some(model.provider.clone());
    settings.default_model = Some(model.id.clone());
    app_agent::cli::settings::save_settings(&settings).is_ok()
}

fn safe_provider_label(provider_id: &str) -> String {
    provider_id
        .chars()
        .filter(|character| !character.is_control())
        .take(128)
        .collect()
}

fn safe_provider_candidates(provider_ids: &[String]) -> String {
    const MAX_VISIBLE_CANDIDATES: usize = 8;
    let mut labels = provider_ids
        .iter()
        .take(MAX_VISIBLE_CANDIDATES)
        .map(|provider_id| {
            provider_id
                .chars()
                .filter(|character| !character.is_control())
                .take(128)
                .collect::<String>()
        })
        .collect::<Vec<_>>();
    if provider_ids.len() > MAX_VISIBLE_CANDIDATES {
        labels.push("…".to_owned());
    }
    labels.join(", ").chars().take(2048).collect()
}

fn model_key(model: &app_agent::ai::Model) -> (String, String) {
    (model.provider.clone(), model.id.clone())
}

fn model_matches_scope(model: &app_agent::ai::Model, scope: &[String]) -> bool {
    let qualified = scoped_model_key(model);
    scope.iter().any(|entry| {
        entry.eq_ignore_ascii_case(&model.id) || entry.eq_ignore_ascii_case(&qualified)
    })
}

fn same_model_identity(left: &app_agent::ai::Model, right: &app_agent::ai::Model) -> bool {
    left.provider == right.provider
        && left.api == right.api
        && left.id.eq_ignore_ascii_case(&right.id)
}

fn resolve_chat_model<'a>(
    models: &'a [app_agent::ai::Model],
    query: &str,
) -> Option<&'a app_agent::ai::Model> {
    let (provider, id) = query
        .split_once('/')
        .filter(|(provider, id)| !provider.is_empty() && !id.is_empty())
        .map_or((None, query), |(provider, id)| (Some(provider), id));
    let mut matches = models.iter().filter(|model| {
        model.id.eq_ignore_ascii_case(id)
            && provider.map_or(true, |provider| {
                model.provider.eq_ignore_ascii_case(provider)
            })
    });
    let first = matches.next();
    if matches.next().is_none() && first.is_some() {
        return first;
    }
    if provider.is_some() {
        let mut bare_matches = models
            .iter()
            .filter(|model| model.id.eq_ignore_ascii_case(query));
        let first = bare_matches.next();
        if bare_matches.next().is_none() {
            return first;
        }
    }
    None
}

fn parse_chat_thinking_level(name: &str) -> Option<app_agent::ai::types::ThinkingLevel> {
    use app_agent::ai::types::ThinkingLevel;
    match name.to_ascii_lowercase().as_str() {
        "off" => Some(ThinkingLevel::Off),
        "minimal" => Some(ThinkingLevel::Minimal),
        "low" => Some(ThinkingLevel::Low),
        "medium" => Some(ThinkingLevel::Medium),
        "high" => Some(ThinkingLevel::High),
        "xhigh" => Some(ThinkingLevel::Xhigh),
        "max" => Some(ThinkingLevel::Max),
        _ => None,
    }
}

fn model_label(model: &app_agent::ai::Model) -> String {
    format!("{} · {}/{}", model.name, model.provider, model.id)
}

fn chat_model_matches_search(model: &app_agent::ai::Model, query: &str) -> bool {
    query.is_empty() || model_label(model).to_lowercase().contains(query)
}

fn short_session_label(id: &str) -> String {
    id.chars().take(12).collect()
}

fn parse_import_session_path(arguments: &str) -> Option<PathBuf> {
    let trimmed = arguments.trim();
    if trimmed.is_empty() {
        return None;
    }
    let unquoted = trimmed
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
        .or_else(|| {
            trimmed
                .strip_prefix('\'')
                .and_then(|value| value.strip_suffix('\''))
        })
        .unwrap_or(trimmed)
        .trim();
    (!unquoted.is_empty()).then(|| PathBuf::from(unquoted))
}

fn failure_key(failure: ChatFailure) -> &'static str {
    match failure {
        ChatFailure::Configuration => "agent_chat_configuration_error",
        ChatFailure::WorkspaceResources => "agent_chat_project_resource_error",
        ChatFailure::Request => "agent_chat_request_error",
        ChatFailure::Model => "agent_chat_model_error",
        ChatFailure::Thinking => "agent_chat_thinking_error",
        ChatFailure::Queue => "agent_chat_queue_error",
        ChatFailure::Attachment => "agent_chat_attachment_error",
        ChatFailure::Compact => "agent_chat_compact_error",
        ChatFailure::Tree => "agent_chat_tree_error",
        ChatFailure::Navigate => "agent_chat_tree_navigate_error",
        ChatFailure::Fork => "agent_chat_fork_session_error",
        ChatFailure::Export => "agent_chat_export_error",
        ChatFailure::Import => "agent_chat_import_error",
        ChatFailure::Extension => "agent_chat_extension_error",
        ChatFailure::Startup | ChatFailure::Runtime => "agent_chat_start_error",
    }
}

fn oauth_failure_key(failure: app_agent::ChatOAuthFailure) -> &'static str {
    match failure {
        app_agent::ChatOAuthFailure::InvalidInput => "agent_chat_extension_oauth_invalid_input",
        app_agent::ChatOAuthFailure::ProviderUnavailable => {
            "agent_chat_extension_oauth_provider_unavailable"
        }
        app_agent::ChatOAuthFailure::RequestFailed => "agent_chat_extension_oauth_request_failed",
        app_agent::ChatOAuthFailure::InvalidResponse => {
            "agent_chat_extension_oauth_invalid_response"
        }
        app_agent::ChatOAuthFailure::CredentialsUnavailable => {
            "agent_chat_extension_oauth_credentials_unavailable"
        }
        app_agent::ChatOAuthFailure::CredentialChanged => {
            "agent_chat_extension_oauth_credential_changed"
        }
        app_agent::ChatOAuthFailure::CredentialSaveFailed => {
            "agent_chat_extension_oauth_credential_save_failed"
        }
        app_agent::ChatOAuthFailure::CredentialExpired => {
            "agent_chat_extension_oauth_credential_expired"
        }
    }
}

fn export_format_label(format: app_agent::ChatExportFormat, language: Language) -> &'static str {
    let key = match format {
        app_agent::ChatExportFormat::Markdown => "agent_chat_export_markdown",
        app_agent::ChatExportFormat::Html => "agent_chat_export_html",
        app_agent::ChatExportFormat::Jsonl => "agent_chat_export_jsonl",
    };
    language::text(language, key)
}

fn export_filter_label(format: app_agent::ChatExportFormat, language: Language) -> &'static str {
    let key = match format {
        app_agent::ChatExportFormat::Markdown => "agent_chat_export_filter_markdown",
        app_agent::ChatExportFormat::Html => "agent_chat_export_filter_html",
        app_agent::ChatExportFormat::Jsonl => "agent_chat_export_filter_jsonl",
    };
    language::text(language, key)
}

fn with_export_extension(mut path: std::path::PathBuf, extension: &str) -> std::path::PathBuf {
    let has_expected_extension = path
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|current| current.eq_ignore_ascii_case(extension));
    if !has_expected_extension {
        path.set_extension(extension);
    }
    path
}

fn format_bash_execution_elapsed(milliseconds: u64) -> String {
    let duration = std::time::Duration::from_millis(milliseconds);
    let seconds = duration.as_secs_f64();
    if seconds < 60.0 {
        format!("{seconds:.1}s")
    } else {
        let minutes = (seconds / 60.0).floor() as u64;
        let remaining_seconds = (seconds % 60.0).floor() as u64;
        format!("{minutes}m{remaining_seconds}s")
    }
}

fn thinking_level_label(
    level: app_agent::ai::types::ThinkingLevel,
    language: Language,
) -> &'static str {
    let key = match level {
        app_agent::ai::types::ThinkingLevel::Off => "agent_chat_thinking_off",
        app_agent::ai::types::ThinkingLevel::Minimal => "agent_chat_thinking_minimal",
        app_agent::ai::types::ThinkingLevel::Low => "agent_chat_thinking_low",
        app_agent::ai::types::ThinkingLevel::Medium => "agent_chat_thinking_medium",
        app_agent::ai::types::ThinkingLevel::High => "agent_chat_thinking_high",
        app_agent::ai::types::ThinkingLevel::Xhigh => "agent_chat_thinking_xhigh",
        app_agent::ai::types::ThinkingLevel::Max => "agent_chat_thinking_max",
    };
    language::text(language, key)
}
