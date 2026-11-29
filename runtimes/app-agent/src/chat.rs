//! Product chat adapter over pi-rust's persisted AgentSession and event stream.
//!
//! Workspace file operations and shell commands use explicit per-call
//! approval. Shell commands start in the selected workspace but are not
//! sandboxed to it. Project settings and automatic project resources require an
//! explicit workspace trust choice; explicitly selected Markdown resources can
//! be added without trusting the workspace. Native extensions require per-file
//! approval and explicit workspace trust.

use crate::extension_diagnostic::ChatExtensionDiagnostic;
use crate::extension_diagnostic_buffer::ExtensionDiagnosticBuffer;
use crate::native_renderers::{
    ChatExtensionRenderKind, ChatExtensionRenderRequest, ChatExtensionRenderResult,
};
use crate::{
    agent, ai, cli, ChatOAuthFailure, ChatOAuthPrompt, ChatOAuthProvider, ChatPlanTodoItem,
    ChatPlanTodoState, ChatPlanTodoUpdate,
};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use tokio::sync::mpsc as async_mpsc;
use tokio::task::JoinHandle;

use crate::tool_approval::{
    ApprovalReplies, ApprovalTool, ExtensionActivityNotifier, ExtensionToolActivity,
};

const MAX_EXTENSION_RENDER_REQUESTS: usize = 512;
const MAX_EXTENSION_RENDER_BATCH_BYTES: usize = 16 * 1024 * 1024;
const MAX_EXTENSION_RENDER_RESULT_BATCH_BYTES: usize = 16 * 1024 * 1024;
const MAX_CONCURRENT_EXTENSION_RENDER_BATCHES: usize = 2;
const MAX_DURABLE_RUNS_APPROVAL_BYTES: usize = 64 * 1024;
const MAX_SESSION_NAME_CHARS: usize = 128;
const MAX_ENTRY_LABEL_CHARS: usize = 128;
const MAX_EXTENSION_STATUS_CHARS: usize = 1024;
const MAX_EXTENSION_PET_STATUS_BYTES: usize = 16 * 1024;
const MAX_EXTENSION_EDITOR_TEXT_CHARS: usize = 65_536;
const MAX_EXTENSION_EDITOR_EDITS_PER_POLL: usize = 16;
const MAX_EXTENSION_PANELS: usize = 128;
const MAX_EXTENSION_PANEL_BYTES: usize = 1_048_576;
const MAX_ACTIVE_TOOL_NAMES: usize = 1024;
const MAX_ACTIVE_BASH_TOOL_TIMERS: usize = 256;
const MAX_BASH_TOOL_CALL_ID_BYTES: usize = 4096;
const MAX_ACTIVE_TOOL_NAME_BYTES: usize = 256 * 1024;
const MAX_CHAT_THEMES: usize = 32;
const MAX_CHAT_THEME_JSON_BYTES: usize = 128 * 1024;
const MAX_PLAN_TEXT_BYTES: usize = 32 * 1024;
const MAX_PLAN_LINES: usize = 256;
const MAX_TODO_ITEMS: usize = 200;
const MAX_TODO_TEXT_BYTES: usize = 2 * 1024;
const MAX_TODO_STATUS_BYTES: usize = 32;
const MAX_TODO_TOTAL_BYTES: usize = 64 * 1024;
static ACTIVE_EXTENSION_RENDER_BATCHES: AtomicUsize = AtomicUsize::new(0);
static NEXT_CHAT_REGISTRATION_ID: AtomicU64 = AtomicU64::new(1);
static ACTIVE_CHAT_COMMANDS: OnceLock<Mutex<Vec<(u64, async_mpsc::UnboundedSender<ChatCommand>)>>> =
    OnceLock::new();

fn register_chat_command_sender(sender: async_mpsc::UnboundedSender<ChatCommand>) -> u64 {
    let id = NEXT_CHAT_REGISTRATION_ID.fetch_add(1, Ordering::Relaxed);
    ACTIVE_CHAT_COMMANDS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push((id, sender));
    id
}

fn unregister_chat_command_sender(id: u64) {
    if let Some(active) = ACTIVE_CHAT_COMMANDS.get() {
        active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|(registered_id, _)| *registered_id != id);
    }
}

pub(crate) fn notify_native_extension_approval_revoked() {
    let Some(active) = ACTIVE_CHAT_COMMANDS.get() else {
        return;
    };
    let mut active = active
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    active.retain(|(_, sender)| {
        sender
            .send(ChatCommand::ReconcileNativeExtensionApprovals)
            .is_ok()
    });
}

struct ExtensionRenderWorkerPermit;

impl ExtensionRenderWorkerPermit {
    fn acquire() -> Option<Self> {
        loop {
            let active = ACTIVE_EXTENSION_RENDER_BATCHES.load(Ordering::Acquire);
            if active >= MAX_CONCURRENT_EXTENSION_RENDER_BATCHES {
                return None;
            }
            if ACTIVE_EXTENSION_RENDER_BATCHES
                .compare_exchange_weak(active, active + 1, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return Some(Self);
            }
        }
    }
}

impl Drop for ExtensionRenderWorkerPermit {
    fn drop(&mut self) {
        ACTIVE_EXTENSION_RENDER_BATCHES.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatRole {
    User,
    Assistant,
    Tool,
    Extension,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub text: String,
    pub thinking: String,
    pub images: Vec<ai::types::ImageContent>,
    pub extension_render: Option<ChatExtensionRenderRequest>,
    pub tool_execution: Option<ChatToolExecution>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatToolExecutionStatus {
    Running,
    Completed,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatBashFailureKind {
    CommandFailed,
    Cancelled,
    Timeout,
    ToolFailed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatBashToolDetails {
    pub exit_code: Option<i32>,
    pub failure_kind: Option<ChatBashFailureKind>,
    pub output_truncated: bool,
    pub full_output_path: Option<String>,
    pub execution_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatEditDiff {
    pub lines: Vec<String>,
    pub total_lines: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatToolExecution {
    pub call_id: String,
    pub name: String,
    pub arguments: String,
    pub arguments_summary: Option<String>,
    pub skill_name: Option<String>,
    pub edit_diff: Option<ChatEditDiff>,
    pub output: String,
    pub images: Vec<ai::types::ImageContent>,
    pub output_markdown: bool,
    pub bash_details: Option<ChatBashToolDetails>,
    pub status: ChatToolExecutionStatus,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ChatSessionTarget {
    #[default]
    Latest,
    New,
    Ephemeral,
    Resume(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatStartupOptions {
    /// When supplied by a UI, reuse the trust decision it displayed instead of
    /// reading the project trust store a second time during startup.
    pub workspace_trust_decision: Option<bool>,
    pub request_timeout_seconds: Option<u64>,
    pub no_skills: bool,
    pub no_prompt_templates: bool,
    pub no_context_files: bool,
    pub no_themes: bool,
    pub system_prompt_override: Option<String>,
    pub appended_system_prompt: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChatExportFormat {
    #[default]
    Markdown,
    Html,
    Jsonl,
}

impl ChatExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Html => "html",
            Self::Jsonl => "jsonl",
        }
    }

    fn upstream(self) -> cli::export::ExportFormat {
        match self {
            Self::Markdown => cli::export::ExportFormat::Markdown,
            Self::Html => cli::export::ExportFormat::Html,
            Self::Jsonl => cli::export::ExportFormat::Jsonl,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatSessionInfo {
    pub id: String,
    pub modified_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatExtensionCommand {
    pub name: String,
    pub description: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatExtensionCommandActivityState {
    Succeeded,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatExtensionCommandActivity {
    pub name: String,
    pub state: ChatExtensionCommandActivityState,
    pub execution_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatExtensionPetAnimal {
    Cat,
    Bunny,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatExtensionPetMood {
    Listen,
    Think,
    Speak,
    Happy,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatExtensionPetStatus {
    pub name: String,
    pub animal: ChatExtensionPetAnimal,
    pub mood: ChatExtensionPetMood,
    pub work_layout: bool,
    pub caption: String,
    pub speaker_is_user: bool,
    pub hint: String,
    pub auto: bool,
    pub meter: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatExtensionTheme {
    pub name: String,
    pub json: String,
}

const MAX_CHAT_THEME_DIAGNOSTICS: usize = 8;
const MAX_CHAT_THEME_DIAGNOSTIC_CHARS: usize = 512;
const MAX_APP_SYSTEM_PROMPT_BYTES: usize = 4 * 1024;

#[cfg(windows)]
const BUILTIN_CHAT_TOOL_NAMES: &[&str] = &[
    "read",
    "write",
    "edit",
    "bash",
    "powershell",
    "docs",
    "durable",
];
#[cfg(not(windows))]
const BUILTIN_CHAT_TOOL_NAMES: &[&str] = &["read", "write", "edit", "bash", "docs", "durable"];

/// Built-in tools whose default availability can be configured in pi-rust.
pub fn builtin_chat_tool_names() -> &'static [&'static str] {
    BUILTIN_CHAT_TOOL_NAMES
}

fn default_chat_tool_enabled(name: &str, default_tools: Option<&[String]>) -> bool {
    default_tools.is_none_or(|tools| tools.iter().any(|tool| tool == name))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatExtensionCapabilitySummary {
    pub loaded_extension_count: usize,
    pub loaded_extension_names: Vec<String>,
    pub tools: usize,
    pub commands: usize,
    pub flags: usize,
    pub shortcuts: usize,
    pub event_handlers: usize,
    pub editor_change_handlers: usize,
    pub resource_discovery_hooks: usize,
    pub prompt_transformers: usize,
    pub tool_result_transformers: usize,
    pub providers: usize,
    pub oauth_providers: usize,
    pub renderers: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChatOAuthOperation {
    Begin,
    Exchange,
    Refresh,
    Revoke,
}

impl ChatOAuthOperation {
    fn upstream(self) -> crate::native_oauth::OAuthOperation {
        match self {
            Self::Begin => crate::native_oauth::OAuthOperation::Begin,
            Self::Exchange => crate::native_oauth::OAuthOperation::Exchange,
            Self::Refresh => crate::native_oauth::OAuthOperation::Refresh,
            Self::Revoke => crate::native_oauth::OAuthOperation::Revoke,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatTreeTarget {
    pub id: String,
    pub label: String,
    pub entry_label: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatUsage {
    pub message_count: u64,
    pub total_tokens: i64,
    pub cached_tokens: i64,
    pub uncached_tokens: i64,
    pub cost_total: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatUsageDetails {
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub lane: String,
    pub leaf_id: Option<String>,
    pub active_operation: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatResources {
    pub skills: Vec<ChatSkill>,
    pub prompt_templates: Vec<ChatPromptTemplate>,
    pub context_files: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatResourceReloadResult {
    pub extension_count: usize,
    pub skill_count: usize,
    pub template_count: usize,
    pub had_warnings: bool,
    pub had_errors: bool,
    pub details: Vec<String>,
    pub loader_diagnostics: Vec<ChatExtensionDiagnostic>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatSkill {
    pub name: String,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatPromptTemplate {
    pub name: String,
    pub description: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatQueueKind {
    Steering,
    FollowUp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatQueuedMessage {
    pub kind: ChatQueueKind,
    pub text: String,
    pub image_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatQueueRestoreMessage {
    pub kind: ChatQueueKind,
    pub text: String,
    pub images: Vec<ai::types::ImageContent>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatToolState {
    pub available: Vec<String>,
    pub active: Vec<String>,
}

const PI_TOOLS_SELECTOR_NAMES: &[&str] = &["read", "bash", "edit", "write", "docs"];

/// Built-in pi-rust tools exposed by its `/tools` selector.
pub fn pi_tools_selector_names() -> &'static [&'static str] {
    PI_TOOLS_SELECTOR_NAMES
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatFailure {
    Configuration,
    Startup,
    WorkspaceResources,
    Request,
    Model,
    Thinking,
    Queue,
    Attachment,
    Compact,
    Tree,
    Navigate,
    Fork,
    Export,
    Import,
    Extension,
    Runtime,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ChatEvent {
    Ready {
        history: Vec<ChatMessage>,
        tool_outputs_expanded: bool,
        model: ai::Model,
        models: Vec<ai::Model>,
        session_id: String,
        session_hide_thinking: Option<bool>,
        session_name: Option<String>,
        sessions: Vec<ChatSessionInfo>,
        usage: Option<ChatUsage>,
        retry_supported: bool,
        thinking_level: ai::types::ThinkingLevel,
        plan_todo_state: ChatPlanTodoState,
        queued_messages: Vec<ChatQueuedMessage>,
        resources: ChatResources,
        extension_commands: Vec<ChatExtensionCommand>,
        extension_capabilities: ChatExtensionCapabilitySummary,
        themes: Vec<ChatExtensionTheme>,
        theme_diagnostics: Vec<String>,
        extension_diagnostics: Vec<ChatExtensionDiagnostic>,
        oauth_providers: Vec<ChatOAuthProvider>,
    },
    ModelChanged {
        model: ai::Model,
        thinking_level: ai::types::ThinkingLevel,
    },
    ThinkingLevelChanged(ai::types::ThinkingLevel),
    ThinkingVisibilityOverrideChanged(Result<Option<bool>, ChatFailure>),
    ToolOutputsExpanded(Result<bool, ChatFailure>),
    ToolExecutionUpdated(ChatToolExecution),
    PlanTodoUpdated(ChatPlanTodoState),
    QueueUpdated(Vec<ChatQueuedMessage>),
    QueueRestored(Result<Vec<ChatQueueRestoreMessage>, ChatFailure>),
    QueueAccepted {
        kind: ChatQueueKind,
        text: String,
    },
    QueueCleared,
    Compacted {
        history: Vec<ChatMessage>,
        sessions: Vec<ChatSessionInfo>,
        usage: Option<ChatUsage>,
        retry_supported: bool,
        plan_todo_state: ChatPlanTodoState,
    },
    TreeLoaded {
        targets: Vec<ChatTreeTarget>,
        current_entry_id: Option<String>,
    },
    Navigated {
        history: Option<Vec<ChatMessage>>,
        current_entry_id: Option<String>,
        usage: Option<ChatUsage>,
        retry_supported: bool,
        plan_todo_state: ChatPlanTodoState,
    },
    SessionForked {
        history: Vec<ChatMessage>,
        tool_outputs_expanded: bool,
        model: ai::Model,
        models: Vec<ai::Model>,
        session_id: String,
        session_hide_thinking: Option<bool>,
        session_name: Option<String>,
        sessions: Vec<ChatSessionInfo>,
        usage: Option<ChatUsage>,
        retry_supported: bool,
        thinking_level: ai::types::ThinkingLevel,
        plan_todo_state: ChatPlanTodoState,
        queued_messages: Vec<ChatQueuedMessage>,
        resources: ChatResources,
        extension_commands: Vec<ChatExtensionCommand>,
        extension_capabilities: ChatExtensionCapabilitySummary,
        themes: Vec<ChatExtensionTheme>,
        theme_diagnostics: Vec<String>,
        extension_diagnostics: Vec<ChatExtensionDiagnostic>,
        oauth_providers: Vec<ChatOAuthProvider>,
    },
    ResourcesReloaded {
        resources: ChatResources,
        models: Vec<ai::Model>,
        model: ai::Model,
        thinking_level: ai::types::ThinkingLevel,
        extension_commands: Vec<ChatExtensionCommand>,
        extension_capabilities: ChatExtensionCapabilitySummary,
        themes: Vec<ChatExtensionTheme>,
        theme_diagnostics: Vec<String>,
        oauth_providers: Vec<ChatOAuthProvider>,
        result: ChatResourceReloadResult,
    },
    ExtensionLoaderDiagnostics(Vec<ChatExtensionDiagnostic>),
    ResourceReloadRejected,
    DurableStatusResult {
        request_id: u64,
        result: Result<serde_json::Value, ChatFailure>,
    },
    DurableRunsPage {
        request_id: u64,
        result: Result<serde_json::Value, ChatFailure>,
    },
    Exported {
        path: PathBuf,
    },
    ShareTranscript(Result<String, ChatFailure>),
    SessionImported(String),
    ToolsLoaded(Result<ChatToolState, ChatFailure>),
    ToolsUpdated(Result<ChatToolState, ChatFailure>),
    ToolApprovalRequired(crate::ToolApprovalRequest),
    ExtensionToolActivity(ExtensionToolActivity),
    ExtensionStatus {
        text: String,
        pet: Option<ChatExtensionPetStatus>,
    },
    ExtensionPanels {
        panels: Vec<(String, crate::extensions::ExtensionPanel)>,
        omitted: usize,
    },
    ExtensionEditorText(crate::extensions::EditorTextEdit),
    ExtensionEditorTextRejected,
    ExtensionDialogRequested(crate::extensions::UiDialogRequest),
    ExtensionDialogClosed,
    ExtensionCommandResult {
        name: String,
        result: Result<Option<serde_json::Value>, String>,
        execution_ms: u64,
        plan_todo_state: ChatPlanTodoState,
        plan_todo_updated: bool,
    },
    ExtensionRenderBatch {
        batch_id: u64,
        results: Vec<ChatExtensionRenderResult>,
    },
    OAuthInteraction {
        provider: String,
        prompt: ChatOAuthPrompt,
    },
    OAuthConnected(String),
    OAuthDisconnected(String),
    OAuthFailed {
        provider: String,
        failure: ChatOAuthFailure,
    },
    OAuthCancelled(String),
    SessionNameChanged(Result<Option<String>, ChatFailure>),
    Usage(ChatUsage),
    UsageDetails {
        request_id: u64,
        result: Result<ChatUsageDetails, ChatFailure>,
    },
    Streaming {
        text: String,
        thinking: String,
    },
    Finished {
        final_text: Option<String>,
        failed: bool,
        history: Option<Vec<ChatMessage>>,
        retry_supported: bool,
        plan_todo_state: Option<ChatPlanTodoState>,
    },
    Failed(ChatFailure),
}

enum ChatCommand {
    Prompt(String, Vec<ai::types::ImageContent>),
    EditorChange {
        chars: usize,
        empty: bool,
        from_extension: bool,
    },
    InvokeSkill(String, String),
    InvokeTemplate(String, Vec<String>),
    ReloadResources,
    ReconcileNativeExtensionApprovals,
    InspectDurableStatus(u64),
    LoadDurableRuns {
        request_id: u64,
        cursor: Option<serde_json::Value>,
    },
    LoadUsageDetails(u64),
    ResolveToolApproval(String, bool),
    ResolveExtensionDialog(String, Option<serde_json::Value>),
    InvokeExtensionCommand(String, String),
    RenderExtensions(u64, Vec<ChatExtensionRenderRequest>),
    BeginOAuth(String),
    ExchangeOAuth(String, String),
    RefreshOAuth(String),
    RevokeOAuth(String),
    CancelOAuth,
    Retry,
    SetModel(ai::Model),
    SetThinkingLevel(ai::types::ThinkingLevel),
    SetThinkingVisibilityOverride(Option<bool>),
    SetToolOutputsExpanded(bool),
    Steer(String, Vec<ai::types::ImageContent>),
    FollowUp(String, Vec<ai::types::ImageContent>),
    ClearQueue,
    DequeueQueue,
    Compact,
    LoadTree,
    NavigateTree(String),
    SetEntryLabel(String, Option<String>),
    ForkSession,
    SetSessionName(Option<String>),
    Export(ChatExportFormat, PathBuf),
    PrepareShare,
    ImportSession(PathBuf),
    LoadActiveTools,
    SetActiveTools(Vec<String>),
    Abort,
    Shutdown,
}

/// UI-thread handle for a single persistent pi-rust session.
pub struct ChatClient {
    commands: async_mpsc::UnboundedSender<ChatCommand>,
    events: Receiver<ChatEvent>,
    worker: Option<thread::JoinHandle<()>>,
    oauth_cancel: std::sync::Arc<std::sync::Mutex<Option<tokio_util::sync::CancellationToken>>>,
    registration_id: u64,
}

impl ChatClient {
    /// Queue composer metadata for pi extensions without exposing its text.
    pub fn editor_change(&self, chars: usize, empty: bool, from_extension: bool) -> bool {
        self.commands
            .send(ChatCommand::EditorChange {
                chars,
                empty,
                from_extension,
            })
            .is_ok()
    }

    pub fn send_prompt(&self, prompt: String, images: Vec<ai::types::ImageContent>) -> bool {
        self.commands
            .send(ChatCommand::Prompt(prompt, images))
            .is_ok()
    }

    pub fn invoke_skill(&self, name: String, instructions: String) -> bool {
        self.commands
            .send(ChatCommand::InvokeSkill(name, instructions))
            .is_ok()
    }

    pub fn invoke_template(&self, name: String, arguments: Vec<String>) -> bool {
        self.commands
            .send(ChatCommand::InvokeTemplate(name, arguments))
            .is_ok()
    }

    pub fn reload_resources(&self) -> bool {
        self.commands.send(ChatCommand::ReloadResources).is_ok()
    }

    pub fn inspect_durable_status(&self, request_id: u64) -> bool {
        self.commands
            .send(ChatCommand::InspectDurableStatus(request_id))
            .is_ok()
    }

    pub fn load_durable_runs(&self, request_id: u64, cursor: Option<serde_json::Value>) -> bool {
        self.commands
            .send(ChatCommand::LoadDurableRuns { request_id, cursor })
            .is_ok()
    }

    pub fn load_usage_details(&self, request_id: u64) -> bool {
        self.commands
            .send(ChatCommand::LoadUsageDetails(request_id))
            .is_ok()
    }

    pub fn resolve_tool_approval(&self, id: String, approved: bool) -> bool {
        self.commands
            .send(ChatCommand::ResolveToolApproval(id, approved))
            .is_ok()
    }

    pub fn resolve_extension_dialog(
        &self,
        request_id: String,
        answer: Option<serde_json::Value>,
    ) -> bool {
        self.commands
            .send(ChatCommand::ResolveExtensionDialog(request_id, answer))
            .is_ok()
    }

    pub fn invoke_extension_command(&self, name: String, callback_args: String) -> bool {
        self.commands
            .send(ChatCommand::InvokeExtensionCommand(name, callback_args))
            .is_ok()
    }

    pub fn render_extensions(
        &self,
        batch_id: u64,
        requests: Vec<ChatExtensionRenderRequest>,
    ) -> bool {
        if requests.len() > MAX_EXTENSION_RENDER_REQUESTS {
            return false;
        }
        let mut encoded_bytes = 0usize;
        for request in &requests {
            let Ok(payload) = serde_json::to_vec(&request.payload) else {
                return false;
            };
            encoded_bytes = encoded_bytes
                .saturating_add(payload.len())
                .saturating_add(request.key.len());
            if request.key.len() > 512 || encoded_bytes > MAX_EXTENSION_RENDER_BATCH_BYTES {
                return false;
            }
        }
        self.commands
            .send(ChatCommand::RenderExtensions(batch_id, requests))
            .is_ok()
    }

    pub fn begin_oauth(&self, provider: String) -> bool {
        self.commands
            .send(ChatCommand::BeginOAuth(provider))
            .is_ok()
    }

    pub fn exchange_oauth(&self, provider: String, value: String) -> bool {
        self.commands
            .send(ChatCommand::ExchangeOAuth(provider, value))
            .is_ok()
    }

    pub fn refresh_oauth(&self, provider: String) -> bool {
        self.commands
            .send(ChatCommand::RefreshOAuth(provider))
            .is_ok()
    }

    pub fn revoke_oauth(&self, provider: String) -> bool {
        self.commands
            .send(ChatCommand::RevokeOAuth(provider))
            .is_ok()
    }

    pub fn cancel_oauth(&self) -> bool {
        self.cancel_active_oauth();
        self.commands.send(ChatCommand::CancelOAuth).is_ok()
    }

    fn cancel_active_oauth(&self) {
        let mut active = self
            .oauth_cancel
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(cancel) = active.take() {
            cancel.cancel();
        }
    }

    pub fn retry(&self) -> bool {
        self.commands.send(ChatCommand::Retry).is_ok()
    }

    pub fn abort(&self) -> bool {
        self.commands.send(ChatCommand::Abort).is_ok()
    }

    pub fn set_model(&self, model: ai::Model) -> bool {
        self.commands.send(ChatCommand::SetModel(model)).is_ok()
    }

    pub fn set_thinking_level(&self, level: ai::types::ThinkingLevel) -> bool {
        self.commands
            .send(ChatCommand::SetThinkingLevel(level))
            .is_ok()
    }

    pub fn set_thinking_visibility_override(&self, hide: Option<bool>) -> bool {
        self.commands
            .send(ChatCommand::SetThinkingVisibilityOverride(hide))
            .is_ok()
    }

    pub fn set_tool_outputs_expanded(&self, expanded: bool) -> bool {
        self.commands
            .send(ChatCommand::SetToolOutputsExpanded(expanded))
            .is_ok()
    }

    pub fn steer(&self, text: String, images: Vec<ai::types::ImageContent>) -> bool {
        self.commands.send(ChatCommand::Steer(text, images)).is_ok()
    }

    pub fn follow_up(&self, text: String, images: Vec<ai::types::ImageContent>) -> bool {
        self.commands
            .send(ChatCommand::FollowUp(text, images))
            .is_ok()
    }

    pub fn clear_queue(&self) -> bool {
        self.commands.send(ChatCommand::ClearQueue).is_ok()
    }

    pub fn dequeue_queue(&self) -> bool {
        self.commands.send(ChatCommand::DequeueQueue).is_ok()
    }

    pub fn compact(&self) -> bool {
        self.commands.send(ChatCommand::Compact).is_ok()
    }

    pub fn load_tree(&self) -> bool {
        self.commands.send(ChatCommand::LoadTree).is_ok()
    }

    pub fn navigate_tree(&self, entry_id: String) -> bool {
        self.commands
            .send(ChatCommand::NavigateTree(entry_id))
            .is_ok()
    }

    pub fn set_entry_label(&self, entry_id: String, label: Option<String>) -> bool {
        if label.as_ref().is_some_and(|label| {
            label.chars().count() > MAX_ENTRY_LABEL_CHARS || label.chars().any(char::is_control)
        }) {
            return false;
        }
        self.commands
            .send(ChatCommand::SetEntryLabel(entry_id, label))
            .is_ok()
    }

    pub fn fork_session(&self) -> bool {
        self.commands.send(ChatCommand::ForkSession).is_ok()
    }

    pub fn set_session_name(&self, name: Option<String>) -> bool {
        if name.as_ref().is_some_and(|name| {
            name.chars().count() > MAX_SESSION_NAME_CHARS || name.chars().any(char::is_control)
        }) {
            return false;
        }
        self.commands
            .send(ChatCommand::SetSessionName(name))
            .is_ok()
    }

    pub fn export(&self, format: ChatExportFormat, path: PathBuf) -> bool {
        self.commands
            .send(ChatCommand::Export(format, path))
            .is_ok()
    }

    pub fn prepare_share(&self) -> bool {
        self.commands.send(ChatCommand::PrepareShare).is_ok()
    }

    pub fn import_session(&self, path: PathBuf) -> bool {
        self.commands.send(ChatCommand::ImportSession(path)).is_ok()
    }

    pub fn load_active_tools(&self) -> bool {
        self.commands.send(ChatCommand::LoadActiveTools).is_ok()
    }

    pub fn set_active_tools(&self, names: Vec<String>) -> bool {
        if names.len() > MAX_ACTIVE_TOOL_NAMES
            || names
                .iter()
                .fold(0usize, |total, name| total.saturating_add(name.len()))
                > MAX_ACTIVE_TOOL_NAME_BYTES
        {
            return false;
        }
        self.commands
            .send(ChatCommand::SetActiveTools(names))
            .is_ok()
    }

    pub fn try_recv(&self) -> Result<ChatEvent, TryRecvError> {
        self.events.try_recv()
    }

    /// Stops an idle session worker before a reconnect or session switch.
    pub fn shutdown(mut self) {
        unregister_chat_command_sender(self.registration_id);
        self.cancel_active_oauth();
        let _ = self.commands.send(ChatCommand::Shutdown);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for ChatClient {
    fn drop(&mut self) {
        unregister_chat_command_sender(self.registration_id);
        self.cancel_active_oauth();
        let _ = self.commands.send(ChatCommand::Shutdown);
    }
}

async fn load_chat_tool_state(
    session: &cli::agent_session::AgentSession,
) -> Result<ChatToolState, ChatFailure> {
    let tools = session
        .harness()
        .get_tools()
        .await
        .map_err(|_| ChatFailure::Runtime)?;
    let mut seen = HashSet::new();
    let available = tools
        .into_iter()
        .map(|tool| tool.tool.schema().name.clone())
        .filter(|name| seen.insert(name.clone()))
        .collect::<Vec<_>>();
    let available_set = available.iter().cloned().collect::<HashSet<_>>();
    let lane = session.lane();
    let active = lane
        .get_active_tools()
        .await
        .map_err(|_| ChatFailure::Runtime)?;
    let active = if active.is_empty() {
        available.clone()
    } else {
        let mut active_seen = HashSet::new();
        active
            .into_iter()
            .filter(|name| available_set.contains(name) && active_seen.insert(name.clone()))
            .collect()
    };
    Ok(ChatToolState { available, active })
}

async fn update_chat_active_tools(
    session: &cli::agent_session::AgentSession,
    names: Vec<String>,
) -> Result<ChatToolState, ChatFailure> {
    let state = load_chat_tool_state(session).await?;
    let selector_names = PI_TOOLS_SELECTOR_NAMES
        .iter()
        .copied()
        .collect::<HashSet<_>>();
    let current_non_selector = state
        .active
        .iter()
        .filter(|name| !selector_names.contains(name.as_str()))
        .cloned()
        .collect::<HashSet<_>>();
    let requested_non_selector = names
        .iter()
        .filter(|name| !selector_names.contains(name.as_str()))
        .cloned()
        .collect::<HashSet<_>>();
    if current_non_selector != requested_non_selector {
        return Err(ChatFailure::Runtime);
    }
    let available = state.available.into_iter().collect::<HashSet<_>>();
    let mut seen = HashSet::new();
    let mut selected = Vec::new();
    for name in names {
        if !available.contains(&name) {
            return Err(ChatFailure::Runtime);
        }
        if seen.insert(name.clone()) {
            selected.push(name);
        }
    }
    let lane = session.lane();
    lane.set_active_tools(selected)
        .await
        .map_err(|_| ChatFailure::Runtime)?;
    load_chat_tool_state(session).await
}

async fn handle_active_tools_command(
    command: ChatCommand,
    session: &cli::agent_session::AgentSession,
    events: &mpsc::Sender<ChatEvent>,
) {
    match command {
        ChatCommand::LoadActiveTools => {
            let _ = events.send(ChatEvent::ToolsLoaded(load_chat_tool_state(session).await));
        }
        ChatCommand::SetActiveTools(names) => {
            let _ = events.send(ChatEvent::ToolsUpdated(
                update_chat_active_tools(session, names).await,
            ));
        }
        _ => {}
    }
}

struct ExtensionDialogHost {
    mailbox: crate::extensions::UiDialogMailbox,
    generation: u64,
    active_request_id: Option<String>,
}

struct ActiveOAuth {
    provider: String,
    operation: ChatOAuthOperation,
    expected: Option<crate::native_oauth::ExpectedCredential>,
    cancel: tokio_util::sync::CancellationToken,
    result: tokio::sync::oneshot::Receiver<Result<serde_json::Value, ChatOAuthFailure>>,
}

type OAuthCancellationSlot =
    std::sync::Arc<std::sync::Mutex<Option<tokio_util::sync::CancellationToken>>>;

fn set_oauth_cancellation(
    slot: &OAuthCancellationSlot,
    cancel: Option<tokio_util::sync::CancellationToken>,
) {
    *slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = cancel;
}

fn spawn_extension_render_batch(
    extension_session: cli::session::ExtensionSessionCell,
    batch_id: u64,
    requests: Vec<ChatExtensionRenderRequest>,
    events: mpsc::Sender<ChatEvent>,
) {
    let Some(permit) = ExtensionRenderWorkerPermit::acquire() else {
        let _ = events.send(ChatEvent::ExtensionRenderBatch {
            batch_id,
            results: Vec::new(),
        });
        return;
    };
    let result_events = events.clone();
    let worker = thread::Builder::new()
        .name("extension-renderers".to_owned())
        .spawn(move || {
            let _permit = permit;
            let mut result_bytes = 0usize;
            let mut results = Vec::new();
            for request in &requests {
                if let Some(result) =
                    crate::native_renderers::render_extension_request(&extension_session, request)
                {
                    result_bytes = result_bytes
                        .saturating_add(result.key.len())
                        .saturating_add(result.text.len());
                    if result_bytes > MAX_EXTENSION_RENDER_RESULT_BATCH_BYTES {
                        break;
                    }
                    results.push(result);
                }
            }
            let _ = result_events.send(ChatEvent::ExtensionRenderBatch { batch_id, results });
        });
    if worker.is_err() {
        let _ = events.send(ChatEvent::ExtensionRenderBatch {
            batch_id,
            results: Vec::new(),
        });
    }
}

fn start_oauth_operation(
    extension_session: cli::session::ExtensionSessionCell,
    oauth_cancel: &OAuthCancellationSlot,
    provider: String,
    operation: ChatOAuthOperation,
    user_value: Option<String>,
) -> Result<ActiveOAuth, ChatOAuthFailure> {
    let (input, expected) =
        crate::native_oauth::prepare_input(&provider, operation.upstream(), user_value)?;
    let cancel = tokio_util::sync::CancellationToken::new();
    let worker_cancel = cancel.clone();
    let worker_provider = provider.clone();
    let (result_sender, result) = tokio::sync::oneshot::channel();
    thread::Builder::new()
        .name("extension-oauth".to_owned())
        .spawn(move || {
            let result = crate::native_oauth::request(
                extension_session,
                &worker_provider,
                operation.upstream(),
                input,
                &worker_cancel,
            );
            let _ = result_sender.send(result);
        })
        .map_err(|_| ChatOAuthFailure::RequestFailed)?;
    set_oauth_cancellation(oauth_cancel, Some(cancel.clone()));
    Ok(ActiveOAuth {
        provider,
        operation,
        expected,
        cancel,
        result,
    })
}

fn publish_oauth_completion(
    provider: String,
    operation: ChatOAuthOperation,
    expected: Option<crate::native_oauth::ExpectedCredential>,
    result: Result<serde_json::Value, ChatOAuthFailure>,
    oauth_providers: &mut [ChatOAuthProvider],
    events: &mpsc::Sender<ChatEvent>,
) {
    match crate::native_oauth::complete(provider.as_str(), operation.upstream(), expected, result) {
        crate::native_oauth::OAuthCompletion::Interaction(prompt) => {
            let _ = events.send(ChatEvent::OAuthInteraction { provider, prompt });
        }
        crate::native_oauth::OAuthCompletion::Connected => {
            if let Some(item) = oauth_providers.iter_mut().find(|item| item.id == provider) {
                item.connected = true;
            }
            let _ = events.send(ChatEvent::OAuthConnected(provider));
        }
        crate::native_oauth::OAuthCompletion::Disconnected => {
            if let Some(item) = oauth_providers.iter_mut().find(|item| item.id == provider) {
                item.connected = false;
            }
            let _ = events.send(ChatEvent::OAuthDisconnected(provider));
        }
        crate::native_oauth::OAuthCompletion::Failed(failure) => {
            let _ = events.send(ChatEvent::OAuthFailed { provider, failure });
        }
    }
}

fn registered_extension_commands(
    context: &cli::session::ReloadContext,
) -> Vec<ChatExtensionCommand> {
    let Ok(session) = context.extension_session.lock() else {
        return Vec::new();
    };
    let Some(snapshot) = session.snapshot_arc() else {
        return Vec::new();
    };
    snapshot
        .commands()
        .iter()
        .filter(|command| !command.name.is_empty() && command.name.chars().count() <= 256)
        .map(|command| ChatExtensionCommand {
            name: command.name.clone(),
            description: bounded_extension_text(&command.description, 2048),
        })
        .collect()
}

fn registered_extension_capabilities(
    context: &cli::session::ReloadContext,
) -> ChatExtensionCapabilitySummary {
    const EVENT_TAGS: [crate::plugin_sdk::EventTag; crate::plugin_sdk::EVENT_TAG_COUNT] = [
        crate::plugin_sdk::EventTag::ProjectTrust,
        crate::plugin_sdk::EventTag::ResourcesDiscover,
        crate::plugin_sdk::EventTag::SessionStart,
        crate::plugin_sdk::EventTag::SessionInfoChanged,
        crate::plugin_sdk::EventTag::SessionBeforeSwitch,
        crate::plugin_sdk::EventTag::SessionBeforeFork,
        crate::plugin_sdk::EventTag::SessionBeforeCompact,
        crate::plugin_sdk::EventTag::SessionCompact,
        crate::plugin_sdk::EventTag::SessionShutdown,
        crate::plugin_sdk::EventTag::SessionBeforeTree,
        crate::plugin_sdk::EventTag::SessionTree,
        crate::plugin_sdk::EventTag::Context,
        crate::plugin_sdk::EventTag::BeforeProviderRequest,
        crate::plugin_sdk::EventTag::BeforeProviderHeaders,
        crate::plugin_sdk::EventTag::AfterProviderResponse,
        crate::plugin_sdk::EventTag::BeforeAgentStart,
        crate::plugin_sdk::EventTag::AgentStart,
        crate::plugin_sdk::EventTag::AgentEnd,
        crate::plugin_sdk::EventTag::AgentSettled,
        crate::plugin_sdk::EventTag::TurnStart,
        crate::plugin_sdk::EventTag::TurnEnd,
        crate::plugin_sdk::EventTag::MessageStart,
        crate::plugin_sdk::EventTag::MessageUpdate,
        crate::plugin_sdk::EventTag::MessageEnd,
        crate::plugin_sdk::EventTag::ToolExecutionStart,
        crate::plugin_sdk::EventTag::ToolExecutionUpdate,
        crate::plugin_sdk::EventTag::ToolExecutionEnd,
        crate::plugin_sdk::EventTag::ModelSelect,
        crate::plugin_sdk::EventTag::ThinkingLevelSelect,
        crate::plugin_sdk::EventTag::ToolCall,
        crate::plugin_sdk::EventTag::ToolResult,
        crate::plugin_sdk::EventTag::UserBash,
        crate::plugin_sdk::EventTag::Input,
        crate::plugin_sdk::EventTag::BeforeTuiStart,
        crate::plugin_sdk::EventTag::UiPromptStart,
        crate::plugin_sdk::EventTag::UiPromptEnd,
        crate::plugin_sdk::EventTag::EditorChange,
        crate::plugin_sdk::EventTag::TurnEndPayload,
    ];

    let Ok(session) = context.extension_session.lock() else {
        return ChatExtensionCapabilitySummary::default();
    };
    let loaded_extension_names = session
        .loaded_paths()
        .iter()
        .take(32)
        .map(|path| {
            path.file_stem()
                .map(|name| name.to_string_lossy())
                .unwrap_or_default()
                .chars()
                .filter(|character| !character.is_control())
                .take(128)
                .collect::<String>()
        })
        .collect();
    let mut summary = ChatExtensionCapabilitySummary {
        loaded_extension_count: session.loaded_paths().len(),
        loaded_extension_names,
        ..ChatExtensionCapabilitySummary::default()
    };
    let Some(snapshot) = session.snapshot() else {
        return summary;
    };
    summary.tools = snapshot.tools().len();
    summary.commands = snapshot.commands().len();
    summary.flags = snapshot.flags().len();
    summary.shortcuts = snapshot.shortcuts().len();
    summary.event_handlers = EVENT_TAGS
        .iter()
        .map(|tag| snapshot.handlers_for(*tag).len())
        .sum();
    summary.editor_change_handlers = snapshot
        .handlers_for(crate::plugin_sdk::EventTag::EditorChange)
        .len();
    summary.resource_discovery_hooks = snapshot.resources_discover().len();
    summary.prompt_transformers = snapshot.before_agent_start().len();
    summary.tool_result_transformers = snapshot.tool_result().len();
    summary.providers = snapshot.providers().len();
    summary.oauth_providers = snapshot.oauth_providers().len();
    summary.renderers = snapshot.renderers().len();
    summary
}

fn dispatch_editor_change(
    reload_context: &cli::session::ReloadContext,
    chars: usize,
    empty: bool,
    from_extension: bool,
) {
    use crate::plugin_sdk::EventTag;

    let Ok(session) = reload_context.extension_session.lock() else {
        return;
    };
    let Some(snapshot) = session.snapshot() else {
        return;
    };
    if snapshot.handlers_for(EventTag::EditorChange).is_empty() {
        return;
    }
    let payload = serde_json::json!({
        "chars": chars,
        "empty": empty,
        "source": if from_extension { "extension" } else { "user" },
    });
    crate::extensions::dispatch_data_event(&snapshot, EventTag::EditorChange, &payload.to_string());
}

fn discovered_chat_themes(
    context: &cli::session::ReloadContext,
    cwd: &Path,
    project_trusted: bool,
    no_themes: bool,
) -> (Vec<ChatExtensionTheme>, Vec<String>) {
    if no_themes {
        return (Vec::new(), Vec::new());
    }

    let (mut registry, upstream_diagnostics) =
        cli::themes::ThemeRegistry::discover(cwd, project_trusted);
    let mut diagnostics = Vec::new();
    for diagnostic in upstream_diagnostics {
        push_theme_diagnostic(&mut diagnostics, diagnostic);
    }
    let extension_paths = context
        .discovered_theme_paths
        .lock()
        .map(|paths| paths.clone())
        .unwrap_or_default();
    registry.merge_discovered(&extension_paths);

    let mut themes = Vec::new();
    let mut seen_names = HashSet::new();
    for name in registry.names().take(MAX_CHAT_THEMES.saturating_mul(4)) {
        if themes.len() >= MAX_CHAT_THEMES {
            break;
        }
        let display_name = name
            .chars()
            .filter(|character| !character.is_control())
            .take(128)
            .collect::<String>();
        if display_name.is_empty() || !seen_names.insert(display_name.clone()) {
            continue;
        }
        let Some(path) = registry.get(name) else {
            continue;
        };
        let metadata = match std::fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(error) => {
                push_theme_diagnostic(
                    &mut diagnostics,
                    format!("cannot inspect theme {}: {error}", path.display()),
                );
                continue;
            }
        };
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            push_theme_diagnostic(
                &mut diagnostics,
                format!("ignored non-regular theme file {}", path.display()),
            );
            continue;
        }
        if metadata.len() > MAX_CHAT_THEME_JSON_BYTES as u64 {
            push_theme_diagnostic(
                &mut diagnostics,
                format!("theme exceeds the supported size limit: {}", path.display()),
            );
            continue;
        }
        let file = match std::fs::File::open(path) {
            Ok(file) => file,
            Err(error) => {
                push_theme_diagnostic(
                    &mut diagnostics,
                    format!("cannot open theme {}: {error}", path.display()),
                );
                continue;
            }
        };
        let mut json = String::new();
        let bytes_read = match file
            .take((MAX_CHAT_THEME_JSON_BYTES + 1) as u64)
            .read_to_string(&mut json)
        {
            Ok(bytes_read) => bytes_read,
            Err(error) => {
                push_theme_diagnostic(
                    &mut diagnostics,
                    format!("cannot read theme {}: {error}", path.display()),
                );
                continue;
            }
        };
        if bytes_read > MAX_CHAT_THEME_JSON_BYTES {
            push_theme_diagnostic(
                &mut diagnostics,
                format!("theme exceeds the supported size limit: {}", path.display()),
            );
            continue;
        }
        themes.push(ChatExtensionTheme {
            name: display_name,
            json,
        });
    }
    (themes, diagnostics)
}

fn push_theme_diagnostic(diagnostics: &mut Vec<String>, value: impl AsRef<str>) {
    if diagnostics.len() >= MAX_CHAT_THEME_DIAGNOSTICS {
        return;
    }
    let mut chars = value
        .as_ref()
        .chars()
        .filter(|character| !character.is_control());
    let mut text: String = chars
        .by_ref()
        .take(MAX_CHAT_THEME_DIAGNOSTIC_CHARS.saturating_sub(1))
        .collect();
    if chars.next().is_some() {
        text.push('…');
    }
    diagnostics.push(text);
}

fn bounded_extension_text(value: &str, max_chars: usize) -> String {
    let mut chars = value.chars();
    let text: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{text}…")
    } else {
        text
    }
}

fn poll_extension_status(
    reload_context: &cli::session::ReloadContext,
    previous_revision: &mut Option<u64>,
    previous_snapshot: &mut Option<(String, Option<ChatExtensionPetStatus>)>,
    events: &mpsc::Sender<ChatEvent>,
    wake_ui: &dyn Fn(),
) {
    let revision = reload_context.ext_status.revision();
    if *previous_revision == Some(revision) {
        return;
    }
    *previous_revision = Some(revision);

    let pet = extension_pet_status(reload_context);
    let current = if pet.is_some() {
        // Pi's companion JSON is presented by the Material card. Keep other
        // extension statuses, including `voice`, in the generic status row.
        reload_context.ext_status.text_except(&["rpi.pet"])
    } else {
        // Invalid or unknown companion payloads remain visible as legacy text.
        reload_context.ext_status.text()
    };
    let mut text = String::new();
    let mut chars = current.chars().map(|character| {
        if character.is_control() {
            ' '
        } else {
            character
        }
    });
    text.extend(chars.by_ref().take(MAX_EXTENSION_STATUS_CHARS));
    if chars.next().is_some() {
        text.push('…');
    }
    let snapshot = (text, pet);
    if previous_snapshot.as_ref() == Some(&snapshot) {
        return;
    }
    *previous_snapshot = Some(snapshot.clone());
    if events
        .send(ChatEvent::ExtensionStatus {
            text: snapshot.0,
            pet: snapshot.1,
        })
        .is_ok()
    {
        wake_ui();
    }
}

fn sanitize_extension_panel_text(text: &str, max_chars: usize) -> String {
    text.chars()
        .filter(|character| !character.is_control())
        .take(max_chars)
        .collect()
}

fn bounded_pet_text(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars().filter(|character| !character.is_control());
    let mut bounded: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        bounded.push('…');
    }
    bounded
}

fn extension_pet_status(
    reload_context: &cli::session::ReloadContext,
) -> Option<ChatExtensionPetStatus> {
    let raw = reload_context.ext_status.get("rpi.pet")?;
    if raw.len() > MAX_EXTENSION_PET_STATUS_BYTES {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let object = value.as_object()?;
    if object.keys().any(|key| {
        !matches!(
            key.as_str(),
            "version"
                | "name"
                | "animal"
                | "mood"
                | "caption"
                | "speaker"
                | "hint"
                | "auto"
                | "layout"
                | "meter"
        )
    }) || object.get("version")?.as_u64()? != 1
    {
        return None;
    }

    let animal = match object.get("animal")?.as_str()? {
        "cat" => ChatExtensionPetAnimal::Cat,
        "bunny" => ChatExtensionPetAnimal::Bunny,
        _ => return None,
    };
    let mood = match object.get("mood")?.as_str()? {
        "listen" => ChatExtensionPetMood::Listen,
        "think" => ChatExtensionPetMood::Think,
        "speak" => ChatExtensionPetMood::Speak,
        "happy" => ChatExtensionPetMood::Happy,
        "error" => ChatExtensionPetMood::Error,
        _ => return None,
    };
    let speaker_is_user = match object.get("speaker")?.as_str()? {
        "user" => true,
        "pet" => false,
        _ => return None,
    };
    if let Some(layout) = object.get("layout") {
        if !matches!(layout.as_str()?, "" | "work") {
            return None;
        }
    }
    let work_layout = object
        .get("layout")
        .is_some_and(|layout| layout.as_str() == Some("work"));
    let meter = match object.get("meter") {
        Some(value) => value.as_str()?,
        None => "",
    };

    Some(ChatExtensionPetStatus {
        name: bounded_pet_text(object.get("name")?.as_str()?, 48),
        animal,
        mood,
        work_layout,
        caption: bounded_pet_text(object.get("caption")?.as_str()?, 512),
        speaker_is_user,
        hint: bounded_pet_text(object.get("hint")?.as_str()?, 256),
        auto: object.get("auto")?.as_bool()?,
        meter: bounded_pet_text(meter, 32),
    })
}

fn poll_extension_panels(
    reload_context: &cli::session::ReloadContext,
    previous_revision: &mut Option<u64>,
    previous_snapshot: &mut Option<(Vec<(String, crate::extensions::ExtensionPanel)>, usize)>,
    events: &mpsc::Sender<ChatEvent>,
    wake_ui: &dyn Fn(),
) {
    let revision = reload_context.ext_status.revision();
    if *previous_revision == Some(revision) {
        return;
    }
    *previous_revision = Some(revision);

    let mut panels = Vec::new();
    let mut omitted = 0;
    let mut total_bytes = 0usize;
    for (key, mut panel) in reload_context.ext_status.panels() {
        if panel.validate().is_err() || panels.len() >= MAX_EXTENSION_PANELS {
            omitted += 1;
            continue;
        }
        panel.title = sanitize_extension_panel_text(&panel.title, 256);
        for line in &mut panel.lines {
            *line = sanitize_extension_panel_text(line, 2048);
        }
        panel.highlights.retain_mut(|highlight| {
            highlight.text = sanitize_extension_panel_text(&highlight.text, 256);
            !highlight.text.is_empty()
        });
        let panel_bytes = panel.title.len()
            + panel.lines.iter().map(String::len).sum::<usize>()
            + panel
                .highlights
                .iter()
                .map(|highlight| highlight.text.len())
                .sum::<usize>();
        if panel_bytes > MAX_EXTENSION_PANEL_BYTES.saturating_sub(total_bytes) {
            omitted += 1;
            continue;
        }
        total_bytes += panel_bytes;
        panels.push((key, panel));
    }

    let snapshot = (panels, omitted);
    if previous_snapshot.as_ref() == Some(&snapshot) {
        return;
    }
    *previous_snapshot = Some(snapshot.clone());
    if events
        .send(ChatEvent::ExtensionPanels {
            panels: snapshot.0,
            omitted: snapshot.1,
        })
        .is_ok()
    {
        wake_ui();
    }
}

fn poll_extension_editor_text(
    reload_context: &cli::session::ReloadContext,
    events: &mpsc::Sender<ChatEvent>,
    wake_ui: &dyn Fn(),
) {
    let mut sent_event = false;
    let mut rejected_edit = false;
    for _ in 0..MAX_EXTENSION_EDITOR_EDITS_PER_POLL {
        let Some(edit) = reload_context.editor_text.take_pending() else {
            break;
        };
        if edit
            .text
            .chars()
            .take(MAX_EXTENSION_EDITOR_TEXT_CHARS.saturating_add(1))
            .count()
            > MAX_EXTENSION_EDITOR_TEXT_CHARS
        {
            rejected_edit = true;
            continue;
        }
        if events.send(ChatEvent::ExtensionEditorText(edit)).is_err() {
            return;
        }
        sent_event = true;
    }
    if rejected_edit && events.send(ChatEvent::ExtensionEditorTextRejected).is_ok() {
        sent_event = true;
    }
    if sent_event {
        wake_ui();
    }
}

fn invoke_extension_command(
    extension_session: cli::session::ExtensionSessionCell,
    name: &str,
    callback_args: &str,
) -> Result<Option<serde_json::Value>, String> {
    if callback_args.len() > 1024 * 1024 {
        return Err("native extension command arguments exceed 1 MiB".to_owned());
    }
    let command_name = name.trim_start_matches('/');
    let (snapshot, command) = {
        let session = extension_session
            .lock()
            .map_err(|_| "native extension session is unavailable".to_owned())?;
        let snapshot = session
            .snapshot_arc()
            .ok_or_else(|| "native extension registry is unavailable".to_owned())?;
        let command = snapshot
            .commands()
            .iter()
            .find(|command| command.name.trim_start_matches('/') == command_name)
            .cloned()
            .ok_or_else(|| "native extension command is no longer available".to_owned())?;
        (snapshot, command)
    };
    // Keep both the extension session and registry snapshot alive while the
    // callback uses its opaque user_data and native function pointer.
    let _session_keepalive = extension_session;
    let _snapshot_keepalive = snapshot;
    let callback_args = callback_args.to_owned();
    let output = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut out = crate::plugin_sdk::StbString::empty();
        let status = (command.handler)(
            crate::plugin_sdk::StbStringRef::from_str(&callback_args),
            &mut out as *mut crate::plugin_sdk::StbString,
            command.user_data,
        );
        // SAFETY: the extension callback transfers its result buffer to the
        // host allocator, which the pinned SDK releases with host_free_string.
        let out = unsafe {
            crate::plugin_sdk::callbacks::OwnedString::from_raw(
                out,
                Some(crate::extensions::host_free_string),
            )
        };
        if status == 0 {
            Ok(out.to_string_lossy().to_string())
        } else {
            Err("native extension command returned an error".to_owned())
        }
    }))
    .map_err(|_| "native extension command panicked".to_owned())??;
    if output.len() > 1024 * 1024 {
        return Err("native extension command output exceeds 1 MiB".to_owned());
    }
    serde_json::from_str(&output)
        .map(Some)
        .map_err(|_| "native extension command returned invalid JSON".to_owned())
}

impl ExtensionDialogHost {
    fn attach(context: &cli::session::ReloadContext) -> Result<Self, ()> {
        let bridge = context
            .action_bridge
            .lock()
            .map_err(|_| ())?
            .as_ref()
            .cloned()
            .ok_or(())?;
        let mailbox = bridge.ui_dialog_mailbox();
        let generation = mailbox.try_attach_with_generation().ok_or(())?;
        Ok(Self {
            mailbox,
            generation,
            active_request_id: None,
        })
    }

    fn poll(&mut self, events: &mpsc::Sender<ChatEvent>) {
        if let Some(request_id) = self.active_request_id.as_deref() {
            if !self.mailbox.is_pending(request_id) {
                self.active_request_id = None;
                let _ = events.send(ChatEvent::ExtensionDialogClosed);
            }
        }
        if self.active_request_id.is_some() {
            return;
        }
        let request = self
            .mailbox
            .take_pending_unless_external(|request| !self.mailbox.is_reserved(&request.request_id));
        let Some(request) = request else {
            return;
        };
        self.active_request_id = Some(request.request_id.clone());
        if events
            .send(ChatEvent::ExtensionDialogRequested(request.clone()))
            .is_err()
        {
            let _ = self.mailbox.cancel(&request.request_id);
            self.active_request_id = None;
        }
    }

    fn resolve(&mut self, request_id: &str, answer: Option<serde_json::Value>) -> Result<(), ()> {
        if self.active_request_id.as_deref() != Some(request_id) {
            return Err(());
        }
        let result = match answer {
            Some(answer) => self.mailbox.respond(request_id, answer),
            None => self.mailbox.cancel(request_id),
        };
        self.active_request_id = None;
        result.map_err(|_| ())
    }

    fn cancel_local_requests(&mut self) {
        if let Some(request_id) = self.active_request_id.take() {
            let _ = self.mailbox.cancel(&request_id);
        }
        while let Some(request) = self
            .mailbox
            .take_pending_unless_external(|request| !self.mailbox.is_reserved(&request.request_id))
        {
            let _ = self.mailbox.cancel(&request.request_id);
        }
    }
}

impl Drop for ExtensionDialogHost {
    fn drop(&mut self) {
        let _ = self.mailbox.detach_if_generation(self.generation);
    }
}

/// Starts pi-rust on a dedicated runtime thread so configuration reads,
/// session recovery, and provider calls never block the egui frame.
pub fn start_chat(target: ChatSessionTarget) -> Result<ChatClient, ChatFailure> {
    let cwd = std::env::current_dir().map_err(|_| ChatFailure::Startup)?;
    start_chat_in_with_context(target, cwd, Vec::new(), Vec::new(), Vec::new())
}

/// Starts pi-rust in the selected workspace, with bounded approved resource
/// files. File tools are workspace-scoped; shell commands are not sandboxed.
pub fn start_chat_in(
    target: ChatSessionTarget,
    workspace_root: PathBuf,
    project_skill_paths: Vec<PathBuf>,
    project_template_paths: Vec<PathBuf>,
) -> Result<ChatClient, ChatFailure> {
    start_chat_in_with_context(
        target,
        workspace_root,
        project_skill_paths,
        project_template_paths,
        Vec::new(),
    )
}

/// Starts pi-rust with explicitly selected workspace context Markdown files.
/// Their contents are added to the system prompt and sent with model requests;
/// automatic project context discovery follows the workspace trust decision.
pub fn start_chat_in_with_context(
    target: ChatSessionTarget,
    workspace_root: PathBuf,
    project_skill_paths: Vec<PathBuf>,
    project_template_paths: Vec<PathBuf>,
    project_context_paths: Vec<PathBuf>,
) -> Result<ChatClient, ChatFailure> {
    start_chat_in_with_context_and_request_timeout(
        target,
        workspace_root,
        project_skill_paths,
        project_template_paths,
        project_context_paths,
        None,
    )
}

/// Starts pi-rust with an optional per-request deadline, in seconds.
/// `None` preserves the pinned pi-rust default.
pub fn start_chat_in_with_context_and_request_timeout(
    target: ChatSessionTarget,
    workspace_root: PathBuf,
    project_skill_paths: Vec<PathBuf>,
    project_template_paths: Vec<PathBuf>,
    project_context_paths: Vec<PathBuf>,
    request_timeout_seconds: Option<u64>,
) -> Result<ChatClient, ChatFailure> {
    start_chat_in_with_context_and_options(
        target,
        workspace_root,
        project_skill_paths,
        project_template_paths,
        project_context_paths,
        ChatStartupOptions {
            workspace_trust_decision: None,
            request_timeout_seconds,
            no_skills: false,
            no_prompt_templates: false,
            no_context_files: false,
            no_themes: false,
            system_prompt_override: None,
            appended_system_prompt: None,
        },
    )
}

/// Starts pi-rust with application-level request settings. The optional base
/// prompt maps to `Args.system_prompt`; the additional prompt is applied after
/// upstream resource composition so `APPEND_SYSTEM.md` discovery keeps its
/// normal precedence.
pub fn start_chat_in_with_context_and_options(
    target: ChatSessionTarget,
    workspace_root: PathBuf,
    project_skill_paths: Vec<PathBuf>,
    project_template_paths: Vec<PathBuf>,
    project_context_paths: Vec<PathBuf>,
    startup_options: ChatStartupOptions,
) -> Result<ChatClient, ChatFailure> {
    start_chat_in_with_context_and_options_and_waker(
        target,
        workspace_root,
        project_skill_paths,
        project_template_paths,
        project_context_paths,
        startup_options,
        || {},
    )
}

/// Starts pi-rust with an optional callback for waking a UI event loop after
/// background events that may arrive while the UI is otherwise idle.
pub fn start_chat_in_with_context_and_options_and_waker<F>(
    target: ChatSessionTarget,
    workspace_root: PathBuf,
    project_skill_paths: Vec<PathBuf>,
    project_template_paths: Vec<PathBuf>,
    project_context_paths: Vec<PathBuf>,
    startup_options: ChatStartupOptions,
    wake_ui: F,
) -> Result<ChatClient, ChatFailure>
where
    F: Fn() + Send + Sync + 'static,
{
    if startup_options.request_timeout_seconds == Some(0)
        || startup_options
            .system_prompt_override
            .as_ref()
            .is_some_and(|prompt| {
                prompt.len() > MAX_APP_SYSTEM_PROMPT_BYTES || prompt.contains('\0')
            })
        || startup_options
            .appended_system_prompt
            .as_ref()
            .is_some_and(|prompt| {
                prompt.len() > MAX_APP_SYSTEM_PROMPT_BYTES || prompt.contains('\0')
            })
    {
        return Err(ChatFailure::Configuration);
    }
    let workspace_root = std::fs::canonicalize(workspace_root).map_err(|_| ChatFailure::Startup)?;
    if !workspace_root.is_dir() {
        return Err(ChatFailure::Startup);
    }
    let (project_skill_paths, project_template_paths, project_context_paths) =
        validate_project_resource_paths_with_context(
            &workspace_root,
            &project_skill_paths,
            &project_template_paths,
            &project_context_paths,
        )?;
    let (command_sender, command_receiver) = async_mpsc::unbounded_channel();
    let registration_id = register_chat_command_sender(command_sender.clone());
    let worker_command_sender = command_sender.clone();
    let (event_sender, event_receiver) = mpsc::channel();
    let oauth_cancel = OAuthCancellationSlot::default();
    let worker_oauth_cancel = oauth_cancel.clone();
    let worker_wake_ui: Arc<dyn Fn() + Send + Sync> = Arc::new(wake_ui);
    let worker = thread::Builder::new()
        .name("osxutility-pi-rust-chat".to_owned())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build();
            match runtime {
                Ok(runtime) => runtime.block_on(run_chat(
                    command_receiver,
                    worker_command_sender,
                    event_sender.clone(),
                    target,
                    workspace_root,
                    project_skill_paths,
                    project_template_paths,
                    project_context_paths,
                    startup_options,
                    worker_oauth_cancel,
                    worker_wake_ui,
                )),
                Err(_) => {
                    let _ = event_sender.send(ChatEvent::Failed(ChatFailure::Runtime));
                }
            }
        });
    let worker = match worker {
        Ok(worker) => worker,
        Err(_) => {
            unregister_chat_command_sender(registration_id);
            return Err(ChatFailure::Runtime);
        }
    };

    Ok(ChatClient {
        commands: command_sender,
        events: event_receiver,
        worker: Some(worker),
        oauth_cancel,
        registration_id,
    })
}

const MAX_SELECTED_PROJECT_RESOURCE_FILES: usize = 32;
const MAX_PROJECT_RESOURCE_FILE_BYTES: u64 = 1024 * 1024;
const MAX_PROJECT_RESOURCE_TOTAL_BYTES: u64 = 8 * 1024 * 1024;

/// Validate user-selected project skill/template files before passing them to
/// pi-rust's resource loaders. Only Markdown files inside the canonical
/// workspace are accepted, with bounded file count and aggregate size.
pub fn validate_project_resource_paths(
    workspace_root: &Path,
    skill_paths: &[PathBuf],
    template_paths: &[PathBuf],
) -> Result<(Vec<PathBuf>, Vec<PathBuf>), ChatFailure> {
    let (skills, templates, _) = validate_project_resource_paths_with_context(
        workspace_root,
        skill_paths,
        template_paths,
        &[],
    )?;
    Ok((skills, templates))
}

/// Validate selected skills, templates, and context files under one shared
/// file-count and aggregate-size budget.
pub fn validate_project_resource_paths_with_context(
    workspace_root: &Path,
    skill_paths: &[PathBuf],
    template_paths: &[PathBuf],
    context_paths: &[PathBuf],
) -> Result<(Vec<PathBuf>, Vec<PathBuf>, Vec<PathBuf>), ChatFailure> {
    if skill_paths
        .len()
        .saturating_add(template_paths.len())
        .saturating_add(context_paths.len())
        > MAX_SELECTED_PROJECT_RESOURCE_FILES
    {
        return Err(ChatFailure::WorkspaceResources);
    }
    let workspace_root =
        std::fs::canonicalize(workspace_root).map_err(|_| ChatFailure::WorkspaceResources)?;
    let mut seen = HashSet::new();
    let mut total_bytes = 0u64;
    let skills =
        validate_project_resource_group(&workspace_root, skill_paths, &mut seen, &mut total_bytes)?;
    let templates = validate_project_resource_group(
        &workspace_root,
        template_paths,
        &mut seen,
        &mut total_bytes,
    )?;
    let contexts = validate_project_resource_group(
        &workspace_root,
        context_paths,
        &mut seen,
        &mut total_bytes,
    )?;
    Ok((skills, templates, contexts))
}

fn validate_project_resource_group(
    workspace_root: &Path,
    paths: &[PathBuf],
    seen: &mut HashSet<PathBuf>,
    total_bytes: &mut u64,
) -> Result<Vec<PathBuf>, ChatFailure> {
    let mut validated = Vec::new();
    for path in paths {
        let canonical = std::fs::canonicalize(path).map_err(|_| ChatFailure::WorkspaceResources)?;
        if !canonical.starts_with(workspace_root)
            || !canonical
                .extension()
                .is_some_and(|extension| extension.to_string_lossy().eq_ignore_ascii_case("md"))
        {
            return Err(ChatFailure::WorkspaceResources);
        }
        let metadata =
            std::fs::metadata(&canonical).map_err(|_| ChatFailure::WorkspaceResources)?;
        if !metadata.is_file() || metadata.len() > MAX_PROJECT_RESOURCE_FILE_BYTES {
            return Err(ChatFailure::WorkspaceResources);
        }
        if seen.insert(canonical.clone()) {
            *total_bytes = total_bytes.saturating_add(metadata.len());
            if *total_bytes > MAX_PROJECT_RESOURCE_TOTAL_BYTES {
                return Err(ChatFailure::WorkspaceResources);
            }
        }
        if !validated.contains(&canonical) {
            validated.push(canonical);
        }
    }
    Ok(validated)
}

async fn set_thinking_visibility_override(
    session: &cli::agent_session::AgentSession,
    hide: Option<bool>,
) -> Result<Option<bool>, ChatFailure> {
    match hide {
        Some(hidden) => session
            .set_value("display.hide_thinking", serde_json::json!(hidden))
            .await
            .map(|()| Some(hidden))
            .map_err(|_| ChatFailure::Runtime),
        None => {
            let writer =
                rpi_harness::session::SessionValueWriter::new(session.harness().session().clone());
            writer
                .delete("display.hide_thinking")
                .await
                .map(|_| None)
                .map_err(|_| ChatFailure::Runtime)
        }
    }
}

async fn set_tool_outputs_expanded(
    session: &cli::agent_session::AgentSession,
    expanded: bool,
) -> Result<bool, ChatFailure> {
    session
        .set_value("display.tool_outputs_expanded", serde_json::json!(expanded))
        .await
        .map(|()| expanded)
        .map_err(|_| ChatFailure::Runtime)
}

fn chat_tool_execution(
    call_id: String,
    name: String,
    arguments: String,
    content: Vec<ai::types::Content>,
    details: Option<&serde_json::Value>,
    output_markdown: bool,
    status: ChatToolExecutionStatus,
) -> ChatToolExecution {
    let raw_output = ai::types::Content::text_only(&content, "\n");
    let output = crate::tui::ansi::strip_ansi(&raw_output)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\t', "    ")
        .chars()
        .filter(|character| *character == '\n' || !character.is_control())
        .collect();
    let images = content
        .into_iter()
        .filter_map(|block| match block {
            ai::types::Content::Image(image) => Some(image),
            _ => None,
        })
        .collect();
    let skill_name = chat_tool_skill_name(&name, &arguments);
    let edit_diff = chat_tool_edit_diff(&name, details);
    let arguments_summary = skill_name
        .is_none()
        .then(|| chat_tool_arguments_summary(&name, &arguments))
        .flatten();
    let bash_details = parse_bash_tool_details(&name, details);
    ChatToolExecution {
        call_id,
        name,
        arguments,
        arguments_summary,
        output_markdown: output_markdown || skill_name.is_some(),
        skill_name,
        edit_diff,
        output,
        images,
        bash_details,
        status,
    }
}

fn parse_bash_tool_details(
    tool_name: &str,
    details: Option<&serde_json::Value>,
) -> Option<ChatBashToolDetails> {
    if !tool_name.eq_ignore_ascii_case("bash") {
        return None;
    }
    let details = details.and_then(serde_json::Value::as_object);
    let exit_code = details
        .and_then(|details| details.get("exit_code"))
        .and_then(serde_json::Value::as_i64)
        .and_then(|value| i32::try_from(value).ok());
    let failure_kind = details
        .and_then(|details| details.get("failure_kind"))
        .and_then(serde_json::Value::as_str)
        .and_then(|kind| match kind {
            "command_failed" => Some(ChatBashFailureKind::CommandFailed),
            "cancelled" => Some(ChatBashFailureKind::Cancelled),
            "timeout" => Some(ChatBashFailureKind::Timeout),
            "tool_failed" => Some(ChatBashFailureKind::ToolFailed),
            _ => None,
        });
    let truncation = details
        .and_then(|details| details.get("truncation"))
        .and_then(serde_json::Value::as_object);
    let output_truncated = truncation
        .and_then(|truncation| truncation.get("truncated"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let full_output_path = if output_truncated {
        details
            .and_then(|details| details.get("full_output_path"))
            .and_then(serde_json::Value::as_str)
            .map(|path| {
                crate::tui::ansi::strip_ansi(path)
                    .chars()
                    .filter(|character| !character.is_control())
                    .collect::<String>()
                    .trim()
                    .to_owned()
            })
            .filter(|path| !path.is_empty())
    } else {
        None
    };
    Some(ChatBashToolDetails {
        exit_code,
        failure_kind,
        output_truncated,
        full_output_path,
        execution_ms: None,
    })
}

fn chat_tool_arguments_summary(tool_name: &str, arguments_json: &str) -> Option<String> {
    const MAX_ARGUMENT_BYTES: usize = 64 * 1024;
    const MAX_PREVIEW_CHARS: usize = 240;
    if arguments_json.len() > MAX_ARGUMENT_BYTES {
        return None;
    }
    let arguments = serde_json::from_str::<serde_json::Value>(arguments_json).ok()?;
    let object = arguments.as_object()?;
    let normalized_tool_name = tool_name.to_ascii_lowercase();
    let field = |name: &str| {
        object
            .get(name)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
    };
    let summary = match normalized_tool_name.as_str() {
        "read" | "write" | "ls" => field("path").to_owned(),
        "find" => {
            let pattern = field("pattern");
            let path = field("path");
            [pattern, path]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" · ")
        }
        "grep" => {
            let pattern = field("pattern");
            let path = field("path");
            let glob = field("glob");
            let mut parts = Vec::new();
            if !pattern.is_empty() {
                parts.push(pattern.to_owned());
            }
            if !glob.is_empty() {
                parts.push(format!("glob {glob}"));
            }
            if !path.is_empty() {
                parts.push(path.to_owned());
            }
            parts.join(" · ")
        }
        "edit" => {
            let path = field("path");
            match object.get("edits").and_then(serde_json::Value::as_array) {
                Some(edits) if edits.len() != 1 && !path.is_empty() => {
                    format!("{path} ({} edits)", edits.len())
                }
                Some(edits) if edits.len() != 1 => format!("({} edits)", edits.len()),
                _ => path.to_owned(),
            }
        }
        "bash" => field("command").to_owned(),
        _ => return None,
    };
    let sanitized = crate::tui::ansi::strip_ansi(&summary)
        .chars()
        .filter(|character| !character.is_control())
        .collect::<String>();
    let compact = sanitized.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut characters = compact.chars();
    let mut preview = characters
        .by_ref()
        .take(MAX_PREVIEW_CHARS)
        .collect::<String>();
    if characters.next().is_some() {
        preview.push('…');
    }
    let preview = preview.trim().to_owned();
    (!preview.is_empty()).then_some(preview)
}

fn chat_tool_skill_name(tool_name: &str, arguments_json: &str) -> Option<String> {
    const MAX_ARGUMENT_BYTES: usize = 64 * 1024;
    const MAX_SKILL_NAME_CHARS: usize = 128;
    if !tool_name.eq_ignore_ascii_case("read") || arguments_json.len() > MAX_ARGUMENT_BYTES {
        return None;
    }
    let arguments = serde_json::from_str::<serde_json::Value>(arguments_json).ok()?;
    let path = arguments.get("path")?.as_str()?;
    let normalized = path.replace('\\', "/");
    let file_name = normalized.rsplit('/').next()?;
    if !file_name.eq_ignore_ascii_case("SKILL.md") {
        return None;
    }
    let parent = normalized.trim_end_matches('/').rsplit('/').nth(1)?;
    let sanitized = crate::tui::ansi::strip_ansi(parent)
        .chars()
        .filter(|character| !character.is_control())
        .take(MAX_SKILL_NAME_CHARS)
        .collect::<String>();
    let sanitized = sanitized.trim();
    (!sanitized.is_empty()).then(|| sanitized.to_owned())
}

fn chat_tool_edit_diff(
    tool_name: &str,
    details: Option<&serde_json::Value>,
) -> Option<ChatEditDiff> {
    const MAX_DIFF_BYTES: usize = 1024 * 1024;
    const MAX_DIFF_LINES: usize = 40;
    const MAX_DIFF_LINE_CHARS: usize = 300;
    if !tool_name.eq_ignore_ascii_case("edit") {
        return None;
    }
    let diff = details?.get("diff")?.as_str()?;
    if diff.is_empty() || diff.len() > MAX_DIFF_BYTES {
        return None;
    }
    let sanitized = crate::tui::ansi::strip_ansi(diff)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\t', "    ")
        .chars()
        .filter(|character| *character == '\n' || !character.is_control())
        .collect::<String>();
    if sanitized.trim().is_empty() {
        return None;
    }
    let mut total_lines = 0usize;
    let mut lines = Vec::with_capacity(MAX_DIFF_LINES);
    for line in sanitized.split('\n') {
        total_lines = total_lines.saturating_add(1);
        if lines.len() == MAX_DIFF_LINES {
            continue;
        }
        let mut characters = line.chars();
        let mut line = characters
            .by_ref()
            .take(MAX_DIFF_LINE_CHARS)
            .collect::<String>();
        if characters.next().is_some() {
            line.push('…');
        }
        lines.push(line);
    }
    Some(ChatEditDiff { lines, total_lines })
}

async fn run_chat(
    mut commands: async_mpsc::UnboundedReceiver<ChatCommand>,
    commands_sender: async_mpsc::UnboundedSender<ChatCommand>,
    events: mpsc::Sender<ChatEvent>,
    target: ChatSessionTarget,
    cwd: PathBuf,
    project_skill_paths: Vec<PathBuf>,
    project_template_paths: Vec<PathBuf>,
    project_context_paths: Vec<PathBuf>,
    startup_options: ChatStartupOptions,
    oauth_cancel: OAuthCancellationSlot,
    wake_ui: Arc<dyn Fn() + Send + Sync>,
) {
    let agent_home = cli::config::AgentHome::process();
    let session_root = match agent_home.root() {
        Ok(path) => path.join("osxutility-sessions"),
        Err(_) => {
            let _ = events.send(ChatEvent::Failed(ChatFailure::Startup));
            return;
        }
    };
    let listed_sessions = match list_sessions(&cwd, &session_root).await {
        Ok(sessions) => sessions,
        Err(_) if matches!(&target, ChatSessionTarget::Latest) => {
            let _ = events.send(ChatEvent::Failed(ChatFailure::Startup));
            return;
        }
        Err(_) => Vec::new(),
    };

    let project_trusted = match startup_options.workspace_trust_decision {
        Some(decision) => decision,
        None => match cli::config::project_trust_decision(&cwd) {
            Ok(decision) => decision.unwrap_or(false),
            Err(_) => {
                let _ = events.send(ChatEvent::Failed(ChatFailure::Configuration));
                return;
            }
        },
    };
    let mut approved_extensions = if project_trusted {
        app_agent_approved_extensions()
    } else {
        Vec::new()
    };
    let mut args = cli::args::Args::default();
    args.system_prompt = startup_options.system_prompt_override.clone();
    args.timeout = startup_options
        .request_timeout_seconds
        .map(std::time::Duration::from_secs);
    args.no_tools = false;
    args.no_builtin_tools = false;
    args.no_extensions = true;
    args.trust_override = Some(project_trusted);
    args.no_context_files = !project_trusted || startup_options.no_context_files;
    // Project settings and automatic resources require explicit workspace trust.
    args.no_skills = startup_options.no_skills;
    args.no_prompt_templates = startup_options.no_prompt_templates;
    args.no_themes = startup_options.no_themes;
    args.skill = project_skill_paths.clone();
    args.prompt_template = project_template_paths.clone();
    configure_extension_args(&mut args, project_trusted, &approved_extensions);
    let ephemeral = matches!(&target, ChatSessionTarget::Ephemeral);
    match &target {
        ChatSessionTarget::Latest => args.continue_session = !listed_sessions.is_empty(),
        ChatSessionTarget::New => {}
        ChatSessionTarget::Ephemeral => args.no_session = true,
        ChatSessionTarget::Resume(id) => args.session = Some(id.clone()),
    }
    args.native_durable = !ephemeral;
    args.session_dir = Some(session_root.clone());

    let extension_diagnostics = Arc::new(ExtensionDiagnosticBuffer::default());
    let prepared_extensions = match cli::session::prepare_extensions_with_diagnostics(
        &agent_home,
        &args,
        &cwd,
        project_trusted,
        extension_diagnostics.clone(),
    ) {
        Ok(prepared) => prepared,
        Err(_) => {
            let diagnostics = extension_diagnostics.snapshot();
            if !diagnostics.is_empty() {
                let _ = events.send(ChatEvent::ExtensionLoaderDiagnostics(diagnostics));
            }
            let failure = if approved_extensions.is_empty() {
                ChatFailure::Startup
            } else {
                ChatFailure::Extension
            };
            let _ = events.send(ChatEvent::Failed(failure));
            return;
        }
    };
    let startup_diagnostics = extension_diagnostics.snapshot();
    if !startup_diagnostics.is_empty() {
        let _ = events.send(ChatEvent::ExtensionLoaderDiagnostics(startup_diagnostics));
    }
    if validate_extension_session(&prepared_extensions.extension_session, &approved_extensions)
        .is_err()
    {
        let _ = events.send(ChatEvent::Failed(ChatFailure::Extension));
        return;
    }
    let resolved = match cli::provider::resolve_with_extensions(
        &agent_home,
        &args,
        &cwd,
        project_trusted,
        &prepared_extensions.extension_session,
    ) {
        Ok(resolved) => resolved,
        Err(_) => {
            let _ = events.send(ChatEvent::Failed(ChatFailure::Configuration));
            return;
        }
    };
    let (harness, mut upstream_events, mut reload_context) = match cli::session::build_prepared(
        &agent_home,
        &resolved,
        &args,
        &cwd,
        project_trusted,
        prepared_extensions,
    )
    .await
    {
        Ok(session) => session,
        Err(_) => {
            let _ = events.send(ChatEvent::Failed(ChatFailure::Startup));
            return;
        }
    };
    let extension_tool_names =
        match validate_loaded_extensions(&reload_context, &approved_extensions) {
            Ok(names) => names,
            Err(()) => {
                let _ = events.send(ChatEvent::Failed(ChatFailure::Extension));
                return;
            }
        };
    let mut extension_commands = registered_extension_commands(&reload_context);
    let mut extension_capabilities = registered_extension_capabilities(&reload_context);
    let (mut themes, mut theme_diagnostics) =
        discovered_chat_themes(&reload_context, &cwd, project_trusted, args.no_themes);
    let mut oauth_providers = crate::native_oauth::registered_providers(&reload_context);
    let mut project_context_sources =
        match install_selected_project_context(&harness, &cwd, &project_context_paths).await {
            Ok(paths) => paths,
            Err(error) => {
                let _ = events.send(ChatEvent::Failed(error));
                return;
            }
        };
    let approval_replies: ApprovalReplies = Arc::default();
    if install_approved_tools(
        &harness,
        &approved_extensions,
        &extension_tool_names,
        &cwd,
        approval_replies.clone(),
        events.clone(),
    )
    .await
    .is_err()
    {
        let failure = if approved_extensions.is_empty() {
            ChatFailure::Startup
        } else {
            ChatFailure::Extension
        };
        let _ = events.send(ChatEvent::Failed(failure));
        return;
    }
    if append_application_system_prompt(&harness, startup_options.appended_system_prompt.as_deref())
        .await
        .is_err()
    {
        let _ = events.send(ChatEvent::Failed(ChatFailure::Startup));
        return;
    }
    let resources = match harness.get_resources().await {
        Ok(resources) => chat_resources_from_upstream(resources, project_context_sources.clone()),
        Err(_) => {
            let _ = events.send(ChatEvent::Failed(ChatFailure::Startup));
            return;
        }
    };
    let catalog = cli::provider::authenticated_catalog(&resolved);
    let mut session =
        cli::agent_session::AgentSession::new(harness, catalog, Vec::new(), cwd.clone());
    let entries = match session.entries().await {
        Ok(entries) => entries,
        Err(_) => {
            let _ = events.send(ChatEvent::Failed(ChatFailure::Startup));
            return;
        }
    };
    let tip = match session.tip_id().await {
        Ok(tip) => tip,
        Err(_) => {
            let _ = events.send(ChatEvent::Failed(ChatFailure::Startup));
            return;
        }
    };
    let retry_supported = is_retry_supported(&entries, tip.as_deref());
    let mut plan_todo_state = chat_plan_todo_state_from_entries(&entries, tip.as_deref());
    let history = history_from_entries(entries, tip.as_deref());
    let models = session.catalog().to_vec();
    let session_id = session.harness().session_id();
    let session_hide_thinking = session
        .value("display.hide_thinking")
        .await
        .ok()
        .flatten()
        .and_then(|value| value.as_bool());
    let tool_outputs_expanded = session
        .value("display.tool_outputs_expanded")
        .await
        .ok()
        .flatten()
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    let session_name = session.harness().get_name().await.ok().flatten();
    let sessions = list_sessions(&cwd, &session_root).await.unwrap_or_default();
    let usage = session.usage_stats().await.ok().map(usage_from_stats);
    let model = session
        .model()
        .await
        .unwrap_or_else(|_| resolved.model.clone());
    let thinking_level = session.thinking_level().await.unwrap_or_default();
    let queued_messages = queue_snapshot(&session).await.unwrap_or_default();
    let mut extension_dialog_host = match ExtensionDialogHost::attach(&reload_context) {
        Ok(host) => host,
        Err(()) => {
            let _ = events.send(ChatEvent::Failed(ChatFailure::Extension));
            return;
        }
    };
    if events
        .send(ChatEvent::Ready {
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
            plan_todo_state: plan_todo_state.clone(),
            queued_messages,
            resources,
            extension_commands: extension_commands.clone(),
            extension_capabilities: extension_capabilities.clone(),
            themes: themes.clone(),
            theme_diagnostics: theme_diagnostics.clone(),
            extension_diagnostics: extension_diagnostics.snapshot(),
            oauth_providers: oauth_providers.clone(),
        })
        .is_err()
    {
        return;
    }

    let mut active_prompt: Option<
        JoinHandle<Result<crate::harness::agent_harness::RunResult, ()>>,
    > = None;
    let mut active_extension_command: Option<(
        String,
        tokio::sync::oneshot::Receiver<Result<Option<serde_json::Value>, String>>,
        std::time::Instant,
    )> = None;
    let mut active_oauth: Option<ActiveOAuth> = None;
    let mut native_extension_approval_reconciliation_pending = false;
    let mut extension_dialog_poll = tokio::time::interval(std::time::Duration::from_millis(100));
    extension_dialog_poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut extension_status_revision = None;
    let mut extension_status_snapshot = None;
    let mut extension_panels_revision = None;
    let mut extension_panels_snapshot = None;
    let mut bash_tool_started_at = HashMap::<String, std::time::Instant>::new();
    loop {
        if native_extension_approval_reconciliation_pending
            && active_oauth.is_none()
            && active_prompt.is_none()
            && active_extension_command.is_none()
        {
            native_extension_approval_reconciliation_pending = false;
            let mut queued_commands = Vec::new();
            let mut shutdown_requested = false;
            while let Ok(command) = commands.try_recv() {
                match &command {
                    ChatCommand::ReconcileNativeExtensionApprovals => continue,
                    ChatCommand::Shutdown => {
                        shutdown_requested = true;
                        continue;
                    }
                    _ => {}
                }
                queued_commands.push(command);
            }
            if shutdown_requested {
                break;
            }
            let _ = commands_sender.send(ChatCommand::ReloadResources);
            for command in queued_commands {
                let _ = commands_sender.send(command);
            }
        }
        if active_oauth.is_some() {
            let mut active = active_oauth.take().expect("active OAuth operation exists");
            tokio::select! {
                _ = active.cancel.cancelled() => {
                    set_oauth_cancellation(&oauth_cancel, None);
                    let _ = events.send(ChatEvent::OAuthCancelled(active.provider));
                }
                _ = extension_dialog_poll.tick() => {
                    extension_dialog_host.poll(&events);
                    poll_extension_status(
                        &reload_context,
                        &mut extension_status_revision,
                        &mut extension_status_snapshot,
                        &events,
                        wake_ui.as_ref(),
                    );
                    poll_extension_panels(
                        &reload_context,
                        &mut extension_panels_revision,
                        &mut extension_panels_snapshot,
                        &events,
                        wake_ui.as_ref(),
                    );
                    poll_extension_editor_text(&reload_context, &events, wake_ui.as_ref());
                    active_oauth = Some(active);
                }
                command = commands.recv() => match command {
                    Some(ChatCommand::EditorChange { chars, empty, from_extension }) => {
                        dispatch_editor_change(&reload_context, chars, empty, from_extension);
                        active_oauth = Some(active);
                    }
                    Some(ChatCommand::RenderExtensions(batch_id, requests)) => {
                        spawn_extension_render_batch(
                            reload_context.extension_session.clone(),
                            batch_id,
                            requests,
                            events.clone(),
                        );
                        active_oauth = Some(active);
                    }
                    Some(ChatCommand::InspectDurableStatus(request_id)) => {
                        start_durable_status_query(session.harness(), &events, request_id).await;
                        active_oauth = Some(active);
                    }
                    Some(ChatCommand::LoadDurableRuns { request_id, cursor }) => {
                        start_durable_runs_query(
                            session.harness(),
                            &approval_replies,
                            &events,
                            request_id,
                            cursor,
                        )
                        .await;
                        active_oauth = Some(active);
                    }
                    Some(command @ (ChatCommand::LoadActiveTools | ChatCommand::SetActiveTools(_))) => {
                        handle_active_tools_command(command, &session, &events).await;
                        active_oauth = Some(active);
                    }
                    Some(ChatCommand::ResolveToolApproval(id, approved)) => {
                        resolve_tool_approval(&approval_replies, &id, approved).await;
                        active_oauth = Some(active);
                    }
                    Some(ChatCommand::ResolveExtensionDialog(id, answer)) => {
                        if extension_dialog_host.resolve(&id, answer).is_err() {
                            let _ = events.send(ChatEvent::ExtensionDialogClosed);
                        }
                        active_oauth = Some(active);
                    }
                    Some(ChatCommand::ReloadResources) => {
                        let _ = events.send(ChatEvent::ResourceReloadRejected);
                        active_oauth = Some(active);
                    }
                    Some(ChatCommand::ReconcileNativeExtensionApprovals) => {
                        native_extension_approval_reconciliation_pending = true;
                        active.cancel.cancel();
                        set_oauth_cancellation(&oauth_cancel, None);
                        let provider = active.provider.clone();
                        let _ = active.result.await;
                        let _ = events.send(ChatEvent::OAuthCancelled(provider));
                    }
                    Some(ChatCommand::CancelOAuth) | Some(ChatCommand::Abort) => {
                        active.cancel.cancel();
                        set_oauth_cancellation(&oauth_cancel, None);
                        let _ = events.send(ChatEvent::OAuthCancelled(active.provider));
                    }
                    Some(ChatCommand::Shutdown) | None => {
                        active.cancel.cancel();
                        set_oauth_cancellation(&oauth_cancel, None);
                        break;
                    }
                    Some(_) => active_oauth = Some(active),
                },
                result = &mut active.result => {
                    let mut oauth_slot = oauth_cancel
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if active.cancel.is_cancelled() {
                        let _ = events.send(ChatEvent::OAuthCancelled(active.provider));
                    } else {
                        publish_oauth_completion(
                            active.provider,
                            active.operation,
                            active.expected,
                            result.unwrap_or(Err(ChatOAuthFailure::RequestFailed)),
                            &mut oauth_providers,
                            &events,
                        );
                    }
                    *oauth_slot = None;
                },
                event = upstream_events.recv() => match event {
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        active_oauth = Some(active);
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                        let _ = events.send(ChatEvent::Failed(ChatFailure::Runtime));
                        active.cancel.cancel();
                        set_oauth_cancellation(&oauth_cancel, None);
                        break;
                    }
                }
            }
        } else if let Some(active) = active_prompt.as_mut() {
            tokio::select! {
                _ = extension_dialog_poll.tick() => {
                    extension_dialog_host.poll(&events);
                    poll_extension_status(
                        &reload_context,
                        &mut extension_status_revision,
                        &mut extension_status_snapshot,
                        &events,
                        wake_ui.as_ref(),
                    );
                    poll_extension_panels(
                        &reload_context,
                        &mut extension_panels_revision,
                        &mut extension_panels_snapshot,
                        &events,
                        wake_ui.as_ref(),
                    );
                    poll_extension_editor_text(&reload_context, &events, wake_ui.as_ref());
                }
                command = commands.recv() => match command {
                    Some(ChatCommand::Abort) => {
                        let _ = session.abort().await;
                        extension_dialog_host.cancel_local_requests();
                        let _ = events.send(ChatEvent::ExtensionDialogClosed);
                    }
                    Some(ChatCommand::Shutdown) | None => {
                        let _ = session.abort().await;
                        break;
                    }
                    Some(ChatCommand::Steer(text, images)) => {
                        submit_queue_message(&session, &events, ChatQueueKind::Steering, text, images).await;
                    }
                    Some(ChatCommand::FollowUp(text, images)) => {
                        submit_queue_message(&session, &events, ChatQueueKind::FollowUp, text, images).await;
                    }
                    Some(command @ (ChatCommand::LoadActiveTools | ChatCommand::SetActiveTools(_))) => {
                        handle_active_tools_command(command, &session, &events).await;
                    }
                    Some(ChatCommand::ClearQueue) => {
                        match session.lane().clear_queue().await {
                            Ok(_) => {
                                let _ = events.send(ChatEvent::QueueCleared);
                                send_queue_update(&events, &session).await;
                            }
                            Err(_) => {
                                let _ = events.send(ChatEvent::Failed(ChatFailure::Queue));
                            }
                        }
                    }
                    Some(ChatCommand::DequeueQueue) => {
                        restore_queue_to_client(&events, &session).await;
                    }
                    Some(ChatCommand::SetThinkingVisibilityOverride(hide)) => {
                        let result = set_thinking_visibility_override(&session, hide).await;
                        let _ = events.send(ChatEvent::ThinkingVisibilityOverrideChanged(result));
                    }
                    Some(ChatCommand::SetToolOutputsExpanded(expanded)) => {
                        let result = set_tool_outputs_expanded(&session, expanded).await;
                        let _ = events.send(ChatEvent::ToolOutputsExpanded(result));
                    }
                    Some(ChatCommand::ResolveToolApproval(id, approved)) => {
                        resolve_tool_approval(&approval_replies, &id, approved).await;
                    }
                    Some(ChatCommand::InspectDurableStatus(request_id)) => {
                        start_durable_status_query(session.harness(), &events, request_id).await;
                    }
                    Some(ChatCommand::LoadDurableRuns { request_id, cursor }) => {
                        start_durable_runs_query(
                            session.harness(),
                            &approval_replies,
                            &events,
                            request_id,
                            cursor,
                        )
                        .await;
                    }
                    Some(ChatCommand::ResolveExtensionDialog(id, answer)) => {
                        if extension_dialog_host.resolve(&id, answer).is_err() {
                            let _ = events.send(ChatEvent::ExtensionDialogClosed);
                        }
                    }
                    Some(ChatCommand::RenderExtensions(batch_id, requests)) => {
                        spawn_extension_render_batch(
                            reload_context.extension_session.clone(),
                            batch_id,
                            requests,
                            events.clone(),
                        );
                    }
                    Some(ChatCommand::ReloadResources) => {
                        let _ = events.send(ChatEvent::ResourceReloadRejected);
                    }
                    Some(ChatCommand::ReconcileNativeExtensionApprovals) => {
                        native_extension_approval_reconciliation_pending = true;
                        let _ = session.abort().await;
                        extension_dialog_host.cancel_local_requests();
                    }
                    Some(ChatCommand::EditorChange { chars, empty, from_extension }) => {
                        dispatch_editor_change(&reload_context, chars, empty, from_extension);
                    }
                    Some(ChatCommand::PrepareShare) => {
                        let _ = events.send(ChatEvent::ShareTranscript(Err(ChatFailure::Runtime)));
                    }
                    Some(
                        ChatCommand::Prompt(_, _)
                        | ChatCommand::InvokeSkill(_, _)
                        | ChatCommand::InvokeTemplate(_, _)
                        | ChatCommand::InvokeExtensionCommand(_, _)
                        | ChatCommand::BeginOAuth(_)
                        | ChatCommand::ExchangeOAuth(_, _)
                        | ChatCommand::RefreshOAuth(_)
                        | ChatCommand::RevokeOAuth(_)
                        | ChatCommand::CancelOAuth
                        | ChatCommand::Retry
                        | ChatCommand::SetModel(_)
                        | ChatCommand::SetThinkingLevel(_)
                        | ChatCommand::Compact
                        | ChatCommand::LoadUsageDetails(_)
                        | ChatCommand::LoadTree
                        | ChatCommand::NavigateTree(_)
                        | ChatCommand::SetEntryLabel(_, _)
                        | ChatCommand::ForkSession
                        | ChatCommand::SetSessionName(_)
                        | ChatCommand::Export(_, _)
                        | ChatCommand::ImportSession(_),
                    ) => {}
                },
                result = active => {
                    bash_tool_started_at.clear();
                    discard_pending_events(&mut upstream_events);
                    active_prompt = None;
                    reject_pending_tool_approvals(&approval_replies).await;
                    extension_dialog_host.cancel_local_requests();
                    let _ = events.send(ChatEvent::ExtensionDialogClosed);
                    match result {
                        Ok(Ok(result)) => {
                            let (history, retry_supported, refreshed_plan_todo_state) = match (session.entries().await, session.tip_id().await) {
                                (Ok(entries), Ok(tip)) => {
                                    let retry_supported = is_retry_supported(&entries, tip.as_deref());
                                    let state = chat_plan_todo_state_from_entries(&entries, tip.as_deref());
                                    (Some(history_from_entries(entries, tip.as_deref())), retry_supported, Some(state))
                                }
                                _ => (None, false, None),
                            };
                            if let Some(state) = &refreshed_plan_todo_state {
                                plan_todo_state.clone_from(state);
                            }
                            let _ = events.send(completion_event(
                                result,
                                history,
                                retry_supported,
                                refreshed_plan_todo_state,
                            ));
                            if let Ok(usage) = session.usage_stats().await {
                                let _ = events.send(ChatEvent::Usage(usage_from_stats(usage)));
                            }
                            send_queue_update(&events, &session).await;
                        }
                        Ok(Err(())) | Err(_) => {
                            if let (Ok(entries), Ok(tip)) =
                                (session.entries().await, session.tip_id().await)
                            {
                                plan_todo_state =
                                    chat_plan_todo_state_from_entries(&entries, tip.as_deref());
                                let _ = events.send(ChatEvent::PlanTodoUpdated(
                                    plan_todo_state.clone(),
                                ));
                            }
                            let _ = events.send(ChatEvent::Failed(ChatFailure::Request));
                        }
                    }
                },
                event = upstream_events.recv() => match event {
                    Ok(agent::AgentEvent::MessageStart { message: agent::message::AgentMessage::User(_), .. }) => {
                        send_queue_update(&events, &session).await;
                    }
                    Ok(agent::AgentEvent::MessageUpdate { message, .. }) => {
                        let text = ai::types::Content::text_only(&message.content, "\n");
                        let thinking = message
                            .content
                            .iter()
                            .filter_map(|block| match block {
                                ai::types::Content::Thinking(thinking) => {
                                    Some(thinking.thinking.as_str())
                                }
                                _ => None,
                            })
                            .collect::<Vec<_>>()
                            .join("\n\n");
                        let _ = events.send(ChatEvent::Streaming { text, thinking });
                    }
                    Ok(agent::AgentEvent::ToolExecutionStart {
                        tool_call_id,
                        tool_name,
                        args,
                    }) => {
                        if is_plan_todo_tool(&tool_name) {
                            continue;
                        }
                        if tool_name.eq_ignore_ascii_case("bash")
                            && tool_call_id.len() <= MAX_BASH_TOOL_CALL_ID_BYTES
                            && (bash_tool_started_at.len() < MAX_ACTIVE_BASH_TOOL_TIMERS
                                || bash_tool_started_at.contains_key(&tool_call_id))
                        {
                            bash_tool_started_at
                                .insert(tool_call_id.clone(), std::time::Instant::now());
                        }
                        let arguments = serde_json::to_string(&args).unwrap_or_else(|_| "{}".into());
                        let skill_name = chat_tool_skill_name(&tool_name, &arguments);
                        let is_skill = skill_name.is_some();
                        let arguments_summary = if is_skill {
                            None
                        } else {
                            chat_tool_arguments_summary(&tool_name, &arguments)
                        };
                        let bash_details = parse_bash_tool_details(&tool_name, None);
                        let _ = events.send(ChatEvent::ToolExecutionUpdated(ChatToolExecution {
                            call_id: tool_call_id,
                            name: tool_name,
                            arguments,
                            arguments_summary,
                            skill_name,
                            edit_diff: None,
                            output: String::new(),
                            images: Vec::new(),
                            output_markdown: is_skill,
                            bash_details,
                            status: ChatToolExecutionStatus::Running,
                        }));
                    }
                    Ok(agent::AgentEvent::ToolExecutionUpdate {
                        tool_call_id,
                        tool_name,
                        args,
                        partial_result,
                    }) => {
                        if is_plan_todo_tool(&tool_name) {
                            continue;
                        }
                        let content = partial_result
                            .content
                            .iter()
                            .cloned()
                            .map(|block| match block {
                                agent::TextContentOrImage::Text(text) => {
                                    ai::types::Content::Text(text)
                                }
                                agent::TextContentOrImage::Image(image) => {
                                    ai::types::Content::Image(image)
                                }
                            })
                            .collect();
                        let arguments = serde_json::to_string(&args).unwrap_or_else(|_| "{}".into());
                        let output_markdown = partial_result
                            .details
                            .get("markdown")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false);
                        let details = partial_result.details.clone();
                        let execution = chat_tool_execution(
                            tool_call_id,
                            tool_name,
                            arguments,
                            content,
                            Some(&details),
                            output_markdown,
                            ChatToolExecutionStatus::Running,
                        );
                        let _ = events.send(ChatEvent::ToolExecutionUpdated(execution));
                    }
                    Ok(agent::AgentEvent::ToolExecutionEnd {
                        tool_call_id,
                        tool_name,
                        result,
                        is_error,
                    }) => {
                        let started_at = bash_tool_started_at.remove(&tool_call_id);
                        let execution_ms = if tool_name.eq_ignore_ascii_case("bash") {
                            started_at.map(|started| {
                                started.elapsed().as_millis().min(u64::MAX as u128) as u64
                            })
                        } else {
                            None
                        };
                        if !is_error {
                            if let Some(update) = chat_plan_todo_update_from_tool_result(
                                &tool_name,
                                Some(&result.details),
                            ) {
                                update.apply_to(&mut plan_todo_state);
                                let _ = events.send(ChatEvent::PlanTodoUpdated(
                                    plan_todo_state.clone(),
                                ));
                                continue;
                            }
                        }
                        let status = if is_error {
                            ChatToolExecutionStatus::Failed
                        } else {
                            ChatToolExecutionStatus::Completed
                        };
                        let arguments = "{}".to_owned();
                        let output_markdown = result
                            .details
                            .get("markdown")
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false);
                        let details = result.details.clone();
                        let mut execution = chat_tool_execution(
                            tool_call_id,
                            tool_name,
                            arguments,
                            result.into_content(),
                            Some(&details),
                            output_markdown,
                            status,
                        );
                        if let Some(details) = execution.bash_details.as_mut() {
                            details.execution_ms = execution_ms;
                        }
                        let _ = events.send(ChatEvent::ToolExecutionUpdated(execution));
                    }
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                        let _ = events.send(ChatEvent::Failed(ChatFailure::Runtime));
                        break;
                    }
                }
            }
        } else if let Some((command_name, command_worker, command_started)) =
            active_extension_command.as_mut()
        {
            tokio::select! {
                _ = extension_dialog_poll.tick() => {
                    extension_dialog_host.poll(&events);
                    poll_extension_status(
                        &reload_context,
                        &mut extension_status_revision,
                        &mut extension_status_snapshot,
                        &events,
                        wake_ui.as_ref(),
                    );
                    poll_extension_panels(
                        &reload_context,
                        &mut extension_panels_revision,
                        &mut extension_panels_snapshot,
                        &events,
                        wake_ui.as_ref(),
                    );
                    poll_extension_editor_text(&reload_context, &events, wake_ui.as_ref());
                }
                command = commands.recv() => match command {
                    Some(ChatCommand::EditorChange { chars, empty, from_extension }) => {
                        dispatch_editor_change(&reload_context, chars, empty, from_extension);
                    }
                    Some(ChatCommand::RenderExtensions(batch_id, requests)) => {
                        spawn_extension_render_batch(
                            reload_context.extension_session.clone(),
                            batch_id,
                            requests,
                            events.clone(),
                        );
                    }
                    Some(ChatCommand::SetToolOutputsExpanded(expanded)) => {
                        let result = set_tool_outputs_expanded(&session, expanded).await;
                        let _ = events.send(ChatEvent::ToolOutputsExpanded(result));
                    }
                    Some(ChatCommand::InspectDurableStatus(request_id)) => {
                        start_durable_status_query(session.harness(), &events, request_id).await;
                    }
                    Some(ChatCommand::LoadDurableRuns { request_id, cursor }) => {
                        start_durable_runs_query(
                            session.harness(),
                            &approval_replies,
                            &events,
                            request_id,
                            cursor,
                        )
                        .await;
                    }
                    Some(ChatCommand::LoadUsageDetails(request_id)) => {
                        start_usage_details_query(session.clone(), events.clone(), request_id);
                    }
                    Some(command @ (ChatCommand::LoadActiveTools | ChatCommand::SetActiveTools(_))) => {
                        handle_active_tools_command(command, &session, &events).await;
                    }
                    Some(ChatCommand::ResolveToolApproval(id, approved)) => {
                        resolve_tool_approval(&approval_replies, &id, approved).await;
                    }
                    Some(ChatCommand::ResolveExtensionDialog(id, answer)) => {
                        if extension_dialog_host.resolve(&id, answer).is_err() {
                            let _ = events.send(ChatEvent::ExtensionDialogClosed);
                        }
                    }
                    Some(ChatCommand::ReloadResources) => {
                        let _ = events.send(ChatEvent::ResourceReloadRejected);
                    }
                    Some(ChatCommand::ReconcileNativeExtensionApprovals) => {
                        native_extension_approval_reconciliation_pending = true;
                    }
                    Some(ChatCommand::PrepareShare) => {
                        let _ = events.send(ChatEvent::ShareTranscript(Err(ChatFailure::Runtime)));
                    }
                    Some(ChatCommand::Abort) => {
                        extension_dialog_host.cancel_local_requests();
                        let _ = events.send(ChatEvent::ExtensionDialogClosed);
                    }
                    Some(ChatCommand::Shutdown) | None => {
                        extension_dialog_host.cancel_local_requests();
                        break;
                    }
                    _ => {}
                },
                result = command_worker => {
                    let name = command_name.clone();
                    let elapsed_ms = command_started.elapsed().as_millis();
                    let execution_ms = elapsed_ms.min(u64::MAX as u128) as u64;
                    active_extension_command = None;
                    let result = result.unwrap_or_else(|_| {
                        Err("native extension command worker stopped".to_owned())
                    });
                    let update = result
                        .as_ref()
                        .ok()
                        .and_then(Option::as_ref)
                        .and_then(chat_plan_todo_update_from_extension_result);
                    let plan_todo_updated = update.is_some();
                    if let Some(update) = update {
                        update.apply_to(&mut plan_todo_state);
                    }
                    let result = if plan_todo_updated { Ok(None) } else { result };
                    let _ = events.send(ChatEvent::ExtensionCommandResult {
                        name,
                        result,
                        execution_ms,
                        plan_todo_state: plan_todo_state.clone(),
                        plan_todo_updated,
                    });
                },
                event = upstream_events.recv() => match event {
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                        let _ = events.send(ChatEvent::Failed(ChatFailure::Runtime));
                        break;
                    }
                }
            }
        } else {
            tokio::select! {
                _ = extension_dialog_poll.tick() => {
                    extension_dialog_host.poll(&events);
                    poll_extension_status(
                        &reload_context,
                        &mut extension_status_revision,
                        &mut extension_status_snapshot,
                        &events,
                        wake_ui.as_ref(),
                    );
                    poll_extension_panels(
                        &reload_context,
                        &mut extension_panels_revision,
                        &mut extension_panels_snapshot,
                        &events,
                        wake_ui.as_ref(),
                    );
                    poll_extension_editor_text(&reload_context, &events, wake_ui.as_ref());
                }
                command = commands.recv() => match command {
                    Some(ChatCommand::EditorChange { chars, empty, from_extension }) => {
                        dispatch_editor_change(&reload_context, chars, empty, from_extension);
                    }
                    Some(ChatCommand::RenderExtensions(batch_id, requests)) => {
                        spawn_extension_render_batch(
                            reload_context.extension_session.clone(),
                            batch_id,
                            requests,
                            events.clone(),
                        );
                    }
                    Some(ChatCommand::ReloadResources) => {
                        let refreshed_approvals = match current_approved_extensions(project_trusted) {
                            Ok(extensions) => extensions,
                            Err(()) => {
                                let _ = events.send(ChatEvent::Failed(ChatFailure::Extension));
                                if !approved_extensions.is_empty() {
                                    deactivate_revoked_extension_session(&reload_context);
                                    break;
                                }
                                continue;
                            }
                        };
                        let previous_approvals = approved_extensions.clone();
                        let approval_set_removed = previous_approvals.iter().any(|previous| {
                            !refreshed_approvals.iter().any(|current| {
                                current.path == previous.path && current.sha256 == previous.sha256
                            })
                        });
                        approved_extensions = refreshed_approvals;
                        configure_reload_extension_args(
                            &mut reload_context.args,
                            project_trusted,
                            &approved_extensions,
                            &project_skill_paths,
                            &project_template_paths,
                        );
                        // Reload can execute native registration and lifecycle
                        // callbacks, so verify each exact approved binary just
                        // before asking pi-rust to replace the live session.
                        if validate_approved_extension_set(&approved_extensions).is_err() {
                            let _ = events.send(ChatEvent::Failed(ChatFailure::Extension));
                            if approval_set_removed {
                                deactivate_revoked_extension_session(&reload_context);
                                break;
                            }
                            let latest_approvals = match current_approved_extensions(project_trusted) {
                                Ok(extensions) => extensions,
                                Err(()) if !previous_approvals.is_empty() => {
                                    deactivate_revoked_extension_session(&reload_context);
                                    break;
                                }
                                Err(()) => Vec::new(),
                            };
                            let removal_during_validation = previous_approvals.iter().any(
                                |previous| {
                                    !latest_approvals.iter().any(|current| {
                                        current.path == previous.path
                                            && current.sha256 == previous.sha256
                                    })
                                },
                            );
                            if removal_during_validation {
                                approved_extensions = latest_approvals;
                                configure_reload_extension_args(
                                    &mut reload_context.args,
                                    project_trusted,
                                    &approved_extensions,
                                    &project_skill_paths,
                                    &project_template_paths,
                                );
                                invalidate_revoked_extension_routes(&reload_context);
                                native_extension_approval_reconciliation_pending = true;
                                continue;
                            }
                            approved_extensions = previous_approvals;
                            configure_reload_extension_args(
                                &mut reload_context.args,
                                project_trusted,
                                &approved_extensions,
                                &project_skill_paths,
                                &project_template_paths,
                            );
                            continue;
                        }

                        if approval_set_removed {
                            invalidate_revoked_extension_routes(&reload_context);
                        }

                        let loader_diagnostics = Arc::new(ExtensionDiagnosticBuffer::default());
                        let outcome = cli::session::reload_extension_resources_with_diagnostics(
                            session.harness(),
                            &reload_context,
                            loader_diagnostics.clone(),
                        )
                        .await;
                        let loader_diagnostics = loader_diagnostics.snapshot();
                        let resolved_project_trust =
                            outcome.project_trusted.unwrap_or(project_trusted);
                        if outcome.had_errors && approval_set_removed {
                            deactivate_revoked_extension_session(&reload_context);
                            let _ = events.send(ChatEvent::Failed(ChatFailure::Extension));
                            break;
                        }
                        if !outcome.had_errors {
                            let refreshed_tools =
                                match validate_loaded_extensions(&reload_context, &approved_extensions) {
                                    Ok(names) => names,
                                    Err(()) => {
                                        deactivate_revoked_extension_session(&reload_context);
                                        let _ = events.send(ChatEvent::Failed(ChatFailure::Extension));
                                        break;
                                    }
                                };
                            if install_approved_tools(
                                session.harness(),
                                &approved_extensions,
                                &refreshed_tools,
                                &cwd,
                                approval_replies.clone(),
                                events.clone(),
                            )
                            .await
                            .is_err()
                            {
                                let _ = events.send(ChatEvent::Failed(ChatFailure::Extension));
                                break;
                            }
                            extension_commands = registered_extension_commands(&reload_context);
                            extension_capabilities =
                                registered_extension_capabilities(&reload_context);
                            (themes, theme_diagnostics) = discovered_chat_themes(
                                &reload_context,
                                &cwd,
                                resolved_project_trust,
                                reload_context.args.no_themes,
                            );
                            oauth_providers = crate::native_oauth::registered_providers(&reload_context);

                            let models = reload_context
                                .catalog
                                .read()
                                .unwrap_or_else(|error| error.into_inner())
                                .clone();
                            let harness = session.harness().clone();
                            session = cli::agent_session::AgentSession::new(
                                harness,
                                models,
                                Vec::new(),
                                cwd.clone(),
                            );
                            project_context_sources =
                                match install_selected_project_context(
                                    session.harness(),
                                    &cwd,
                                    &project_context_paths,
                                )
                                .await
                                {
                                    Ok(paths) => paths,
                                    Err(error) => {
                                        let _ = events.send(ChatEvent::Failed(error));
                                        break;
                                    }
                                };
                            if append_application_system_prompt(
                                session.harness(),
                                startup_options.appended_system_prompt.as_deref(),
                            )
                            .await
                            .is_err()
                            {
                                let _ = events.send(ChatEvent::Failed(ChatFailure::Startup));
                                break;
                            }
                        }

                        let resources = match session.harness().get_resources().await {
                            Ok(resources) => chat_resources_from_upstream(
                                resources,
                                project_context_sources.clone(),
                            ),
                            Err(_) => {
                                let _ = events.send(ChatEvent::Failed(ChatFailure::Runtime));
                                break;
                            }
                        };
                        let models = session.catalog().to_vec();
                        let model = match session.model().await {
                            Ok(model) => model,
                            Err(_) => {
                                let _ = events.send(ChatEvent::Failed(ChatFailure::Runtime));
                                break;
                            }
                        };
                        let thinking_level = session.thinking_level().await.unwrap_or_default();
                        let extension_count = reload_context
                            .extension_session
                            .lock()
                            .map(|session| session.loaded_paths().len())
                            .unwrap_or_default();
                        let mut details = outcome.details;
                        if outcome.had_warnings || outcome.had_errors {
                            details.insert(0, outcome.summary);
                        }
                        let result = ChatResourceReloadResult {
                            extension_count,
                            skill_count: resources.skills.len(),
                            template_count: resources.prompt_templates.len(),
                            had_warnings: outcome.had_warnings || !loader_diagnostics.is_empty(),
                            had_errors: outcome.had_errors,
                            details: details
                                .into_iter()
                                .take(32)
                                .map(|detail| bounded_extension_text(&detail, 512))
                                .collect(),
                            loader_diagnostics,
                        };
                        let _ = events.send(ChatEvent::ResourcesReloaded {
                            resources,
                            models,
                            model,
                            thinking_level,
                            extension_commands: extension_commands.clone(),
                            extension_capabilities: extension_capabilities.clone(),
                            themes: themes.clone(),
                            theme_diagnostics: theme_diagnostics.clone(),
                            oauth_providers: oauth_providers.clone(),
                            result,
                        });
                    }
                    Some(ChatCommand::ReconcileNativeExtensionApprovals) => {
                        native_extension_approval_reconciliation_pending = true;
                    }
                    Some(ChatCommand::InspectDurableStatus(request_id)) => {
                        start_durable_status_query(session.harness(), &events, request_id).await;
                    }
                    Some(ChatCommand::LoadDurableRuns { request_id, cursor }) => {
                        start_durable_runs_query(
                            session.harness(),
                            &approval_replies,
                            &events,
                            request_id,
                            cursor,
                        )
                        .await;
                    }
                    Some(ChatCommand::LoadUsageDetails(request_id)) => {
                        start_usage_details_query(session.clone(), events.clone(), request_id);
                    }
                    Some(command @ (ChatCommand::LoadActiveTools | ChatCommand::SetActiveTools(_))) => {
                        handle_active_tools_command(command, &session, &events).await;
                    }
                    Some(ChatCommand::Prompt(prompt, images)) => {
                        let active_session = session.clone();
                        active_prompt = Some(tokio::spawn(async move {
                            active_session.prompt(&prompt, images).await.map_err(|_| ())
                        }));
                    }
                    Some(ChatCommand::InvokeSkill(name, instructions)) => {
                        let active_session = session.clone();
                        active_prompt = Some(tokio::spawn(async move {
                            active_session
                                .lane()
                                .skill(&name, Some(&instructions))
                                .await
                                .map_err(|_| ())
                        }));
                    }
                    Some(ChatCommand::InvokeTemplate(name, arguments)) => {
                        let active_session = session.clone();
                        active_prompt = Some(tokio::spawn(async move {
                            active_session
                                .lane()
                                .prompt_from_template(&name, &arguments)
                                .await
                                .map_err(|_| ())
                        }));
                    }
                    Some(ChatCommand::InvokeExtensionCommand(name, callback_args)) => {
                        let extension_session = reload_context.extension_session.clone();
                        let worker_name = name.clone();
                        let (result_sender, result_receiver) = tokio::sync::oneshot::channel();
                        let command_started = std::time::Instant::now();
                        let _ = thread::Builder::new()
                            .name("extension-command".to_owned())
                            .spawn(move || {
                                let result = invoke_extension_command(
                                    extension_session,
                                    &worker_name,
                                    &callback_args,
                                );
                                let _ = result_sender.send(result);
                            });
                        active_extension_command = Some((name, result_receiver, command_started));
                    }
                    Some(ChatCommand::BeginOAuth(provider)) => {
                        match start_oauth_operation(
                            reload_context.extension_session.clone(),
                            &oauth_cancel,
                            provider.clone(),
                            ChatOAuthOperation::Begin,
                            None,
                        ) {
                            Ok(active) => active_oauth = Some(active),
                            Err(failure) => {
                                let _ = events.send(ChatEvent::OAuthFailed { provider, failure });
                            }
                        }
                    }
                    Some(ChatCommand::ExchangeOAuth(provider, value)) => {
                        match start_oauth_operation(
                            reload_context.extension_session.clone(),
                            &oauth_cancel,
                            provider.clone(),
                            ChatOAuthOperation::Exchange,
                            Some(value),
                        ) {
                            Ok(active) => active_oauth = Some(active),
                            Err(failure) => {
                                let _ = events.send(ChatEvent::OAuthFailed { provider, failure });
                            }
                        }
                    }
                    Some(ChatCommand::RefreshOAuth(provider)) => {
                        match start_oauth_operation(
                            reload_context.extension_session.clone(),
                            &oauth_cancel,
                            provider.clone(),
                            ChatOAuthOperation::Refresh,
                            None,
                        ) {
                            Ok(active) => active_oauth = Some(active),
                            Err(failure) => {
                                let _ = events.send(ChatEvent::OAuthFailed { provider, failure });
                            }
                        }
                    }
                    Some(ChatCommand::RevokeOAuth(provider)) => {
                        match start_oauth_operation(
                            reload_context.extension_session.clone(),
                            &oauth_cancel,
                            provider.clone(),
                            ChatOAuthOperation::Revoke,
                            None,
                        ) {
                            Ok(active) => active_oauth = Some(active),
                            Err(failure) => {
                                let _ = events.send(ChatEvent::OAuthFailed { provider, failure });
                            }
                        }
                    }
                    Some(ChatCommand::CancelOAuth) => {}
                    Some(ChatCommand::Retry) => {
                        let active_session = session.clone();
                        active_prompt = Some(tokio::spawn(async move {
                            active_session
                                .retry()
                                .await
                                .map_err(|_| ())?
                                .ok_or(())
                        }));
                    }
                    Some(ChatCommand::SetModel(model)) => {
                        match session.set_model(model.clone()).await {
                            Ok(()) => {
                                let thinking_level = session
                                    .thinking_level()
                                    .await
                                    .unwrap_or_default();
                                let _ = events.send(ChatEvent::ModelChanged {
                                    model,
                                    thinking_level,
                                });
                            }
                            Err(_) => {
                                let _ = events.send(ChatEvent::Failed(ChatFailure::Model));
                            }
                        }
                    }
                    Some(ChatCommand::SetThinkingLevel(level)) => {
                        match session.set_thinking_level(level).await {
                            Ok(()) => {
                                let _ = events.send(ChatEvent::ThinkingLevelChanged(level));
                            }
                            Err(_) => {
                                let _ = events.send(ChatEvent::Failed(ChatFailure::Thinking));
                            }
                        }
                    }
                    Some(ChatCommand::SetThinkingVisibilityOverride(hide)) => {
                        let result = set_thinking_visibility_override(&session, hide).await;
                        let _ = events.send(ChatEvent::ThinkingVisibilityOverrideChanged(result));
                    }
                    Some(ChatCommand::SetToolOutputsExpanded(expanded)) => {
                        let result = set_tool_outputs_expanded(&session, expanded).await;
                        let _ = events.send(ChatEvent::ToolOutputsExpanded(result));
                    }
                    Some(ChatCommand::Steer(text, images)) => {
                        submit_queue_message(&session, &events, ChatQueueKind::Steering, text, images).await;
                    }
                    Some(ChatCommand::FollowUp(text, images)) => {
                        submit_queue_message(&session, &events, ChatQueueKind::FollowUp, text, images).await;
                    }
                    Some(ChatCommand::ClearQueue) => {
                        match session.lane().clear_queue().await {
                            Ok(_) => {
                                let _ = events.send(ChatEvent::QueueCleared);
                                send_queue_update(&events, &session).await;
                            }
                            Err(_) => {
                                let _ = events.send(ChatEvent::Failed(ChatFailure::Queue));
                            }
                        }
                    }
                    Some(ChatCommand::DequeueQueue) => {
                        restore_queue_to_client(&events, &session).await;
                    }
                    Some(ChatCommand::ResolveToolApproval(id, approved)) => {
                        resolve_tool_approval(&approval_replies, &id, approved).await;
                    }
                    Some(ChatCommand::ResolveExtensionDialog(id, answer)) => {
                        if extension_dialog_host.resolve(&id, answer).is_err() {
                            let _ = events.send(ChatEvent::ExtensionDialogClosed);
                        }
                    }
                    Some(ChatCommand::Compact) => match session.compact(None).await {
                        Ok(()) => {
                            match (session.entries().await, session.tip_id().await) {
                                (Ok(entries), Ok(tip)) => {
                                    let retry_supported = is_retry_supported(&entries, tip.as_deref());
                                    plan_todo_state =
                                        chat_plan_todo_state_from_entries(&entries, tip.as_deref());
                                    let history = history_from_entries(entries, tip.as_deref());
                                    let usage = session.usage_stats().await.ok().map(usage_from_stats);
                                    let sessions = list_sessions(&cwd, &session_root).await.unwrap_or_default();
                                    let _ = events.send(ChatEvent::Compacted {
                                        history,
                                        sessions,
                                        usage,
                                        retry_supported,
                                        plan_todo_state: plan_todo_state.clone(),
                                    });
                                }
                                _ => {
                                    let _ = events.send(ChatEvent::Failed(ChatFailure::Compact));
                                }
                            }
                        }
                        Err(_) => {
                            let _ = events.send(ChatEvent::Failed(ChatFailure::Compact));
                        }
                    },
                    Some(ChatCommand::LoadTree) => match list_tree_targets(&session).await {
                        Ok((targets, current_entry_id)) => {
                            let _ = events.send(ChatEvent::TreeLoaded {
                                targets,
                                current_entry_id,
                            });
                        }
                        Err(_) => {
                            let _ = events.send(ChatEvent::Failed(ChatFailure::Tree));
                        }
                    },
                    Some(ChatCommand::NavigateTree(entry_id)) => {
                        let lane = session.lane();
                        match lane.navigate_tree(Some(&entry_id), false, None, None).await {
                            Ok(result) => match result.outcome {
                                crate::harness::agent_harness::NavigationOutcome::Completed {
                                    new_leaf_id,
                                    ..
                                } => {
                                    let (history, retry_supported, next_plan_todo_state) = match (session.entries().await, session.tip_id().await) {
                                        (Ok(entries), Ok(tip)) => {
                                            let retry_supported =
                                                is_retry_supported(&entries, tip.as_deref());
                                            let plan_todo_state =
                                                chat_plan_todo_state_from_entries(&entries, tip.as_deref());
                                            (Some(history_from_entries(entries, tip.as_deref())), retry_supported, plan_todo_state)
                                        }
                                        _ => (None, false, ChatPlanTodoState::default()),
                                    };
                                    plan_todo_state = next_plan_todo_state.clone();
                                    let usage = session.usage_stats().await.ok().map(usage_from_stats);
                                    let _ = events.send(ChatEvent::Navigated {
                                        history,
                                        current_entry_id: new_leaf_id,
                                        usage,
                                        retry_supported,
                                        plan_todo_state: next_plan_todo_state,
                                    });
                                }
                                _ => {
                                    let _ = events.send(ChatEvent::Failed(ChatFailure::Navigate));
                                }
                            },
                            Err(_) => {
                                let _ = events.send(ChatEvent::Failed(ChatFailure::Navigate));
                            }
                        }
                    }
                    Some(ChatCommand::SetEntryLabel(entry_id, label)) => {
                        if session
                            .set_label(&entry_id, label.as_deref())
                            .await
                            .is_err()
                        {
                            let _ = events.send(ChatEvent::Failed(ChatFailure::Tree));
                            continue;
                        }
                        match list_tree_targets(&session).await {
                            Ok((targets, current_entry_id)) => {
                                let _ = events.send(ChatEvent::TreeLoaded {
                                    targets,
                                    current_entry_id,
                                });
                            }
                            Err(()) => {
                                let _ = events.send(ChatEvent::Failed(ChatFailure::Tree));
                            }
                        }
                    }
                    Some(ChatCommand::ForkSession) if ephemeral => {
                        let _ = events.send(ChatEvent::Failed(ChatFailure::Runtime));
                    }
                    Some(ChatCommand::ForkSession) => {
                        let source_session_id = session.harness().session_id();
                        let mut args = cli::args::Args::default();
                        args.system_prompt = startup_options.system_prompt_override.clone();
                        args.timeout = startup_options
                            .request_timeout_seconds
                            .map(std::time::Duration::from_secs);
                        args.fork = Some(source_session_id);
                        if let Ok(current_model) = session.model().await {
                            args.provider = Some(current_model.provider);
                            args.model = Some(current_model.id);
                        }
                        args.no_tools = false;
                        args.no_builtin_tools = false;
                        args.no_extensions = true;
                        args.trust_override = Some(project_trusted);
                        args.no_context_files =
                            !project_trusted || startup_options.no_context_files;
                        args.no_skills = startup_options.no_skills;
                        args.no_prompt_templates = startup_options.no_prompt_templates;
                        args.no_themes = startup_options.no_themes;
                        args.skill = project_skill_paths.clone();
                        args.prompt_template = project_template_paths.clone();
                        configure_extension_args(&mut args, project_trusted, &approved_extensions);
                        args.native_durable = true;
                        args.session_dir = Some(session_root.clone());
                        let next_extension_diagnostics =
                            Arc::new(ExtensionDiagnosticBuffer::default());
                        let prepared_extensions =
                            match cli::session::prepare_extensions_with_diagnostics(
                                &agent_home,
                                &args,
                                &cwd,
                                project_trusted,
                                next_extension_diagnostics.clone(),
                            ) {
                                Ok(prepared) => prepared,
                                Err(_) => {
                                    let diagnostics = next_extension_diagnostics.snapshot();
                                    if !diagnostics.is_empty() {
                                        let _ = events.send(
                                            ChatEvent::ExtensionLoaderDiagnostics(diagnostics),
                                        );
                                    }
                                    let failure = if approved_extensions.is_empty() {
                                        ChatFailure::Fork
                                    } else {
                                        ChatFailure::Extension
                                    };
                                    let _ = events.send(ChatEvent::Failed(failure));
                                    continue;
                                }
                            };
                        let fork_diagnostics = next_extension_diagnostics.snapshot();
                        if !fork_diagnostics.is_empty() {
                            let _ = events.send(ChatEvent::ExtensionLoaderDiagnostics(
                                fork_diagnostics,
                            ));
                        }
                        if validate_extension_session(
                            &prepared_extensions.extension_session,
                            &approved_extensions,
                        )
                        .is_err()
                        {
                            let _ = events.send(ChatEvent::Failed(ChatFailure::Extension));
                            continue;
                        }
                        let fork_resolved = match cli::provider::resolve_with_extensions(
                            &agent_home,
                            &args,
                            &cwd,
                            project_trusted,
                            &prepared_extensions.extension_session,
                        ) {
                            Ok(resolved) => resolved,
                            Err(_) => {
                                let _ = events.send(ChatEvent::Failed(ChatFailure::Fork));
                                continue;
                            }
                        };
                        match cli::session::build_prepared(
                            &agent_home,
                            &fork_resolved,
                            &args,
                            &cwd,
                            project_trusted,
                            prepared_extensions,
                        )
                        .await
                        {
                            Ok((harness, fork_events, fork_reload_context)) => {
                                let next_dialog_host = match ExtensionDialogHost::attach(&fork_reload_context) {
                                    Ok(host) => host,
                                    Err(()) => {
                                        let _ = events.send(ChatEvent::Failed(ChatFailure::Fork));
                                        continue;
                                    }
                                };
                                let extension_tool_names = match validate_loaded_extensions(
                                    &fork_reload_context,
                                    &approved_extensions,
                                ) {
                                    Ok(names) => names,
                                    Err(()) => {
                                        let _ = events.send(ChatEvent::Failed(ChatFailure::Extension));
                                        continue;
                                    }
                                };
                                let extension_commands =
                                    registered_extension_commands(&fork_reload_context);
                                let extension_capabilities =
                                    registered_extension_capabilities(&fork_reload_context);
                                let (themes, theme_diagnostics) = discovered_chat_themes(
                                    &fork_reload_context,
                                    &cwd,
                                    project_trusted,
                                    fork_reload_context.args.no_themes,
                                );
                                let fork_oauth_providers = crate::native_oauth::registered_providers(
                                    &fork_reload_context,
                                );
                                let project_context_sources = match install_selected_project_context(
                                    &harness,
                                    &cwd,
                                    &project_context_paths,
                                )
                                .await
                                {
                                    Ok(paths) => paths,
                                    Err(error) => {
                                        let failure = if error == ChatFailure::WorkspaceResources {
                                            error
                                        } else {
                                            ChatFailure::Fork
                                        };
                                        let _ = events.send(ChatEvent::Failed(failure));
                                        continue;
                                    }
                                };
                                if install_approved_tools(
                                    &harness,
                                    &approved_extensions,
                                    &extension_tool_names,
                                    &cwd,
                                    approval_replies.clone(),
                                    events.clone(),
                                )
                                .await
                                .is_err()
                                {
                                    let failure = if approved_extensions.is_empty() {
                                        ChatFailure::Fork
                                    } else {
                                        ChatFailure::Extension
                                    };
                                    let _ = events.send(ChatEvent::Failed(failure));
                                    continue;
                                }
                                if append_application_system_prompt(
                                    &harness,
                                    startup_options.appended_system_prompt.as_deref(),
                                )
                                .await
                                .is_err()
                                {
                                    let _ = events.send(ChatEvent::Failed(ChatFailure::Fork));
                                    continue;
                                }
                                let forked_session = cli::agent_session::AgentSession::new(
                                    harness,
                                    session.catalog().to_vec(),
                                    Vec::new(),
                                    cwd.clone(),
                                );
                                let (entries, tip) = match (
                                    forked_session.entries().await,
                                    forked_session.tip_id().await,
                                ) {
                                    (Ok(entries), Ok(tip)) => (entries, tip),
                                    _ => {
                                        let _ = events.send(ChatEvent::Failed(ChatFailure::Fork));
                                        continue;
                                    }
                                };
                                let retry_supported =
                                    is_retry_supported(&entries, tip.as_deref());
                                let next_plan_todo_state =
                                    chat_plan_todo_state_from_entries(&entries, tip.as_deref());
                                let history = history_from_entries(entries, tip.as_deref());
                                let model = forked_session
                                    .model()
                                    .await
                                    .unwrap_or_else(|_| resolved.model.clone());
                                let models = forked_session.catalog().to_vec();
                                let thinking_level = forked_session
                                    .thinking_level()
                                    .await
                                    .unwrap_or_default();
                                let session_hide_thinking = forked_session
                                    .value("display.hide_thinking")
                                    .await
                                    .ok()
                                    .flatten()
                                    .and_then(|value| value.as_bool());
                                let tool_outputs_expanded = forked_session
                                    .value("display.tool_outputs_expanded")
                                    .await
                                    .ok()
                                    .flatten()
                                    .and_then(|value| value.as_bool())
                                    .unwrap_or(false);
                                let queued_messages =
                                    queue_snapshot(&forked_session).await.unwrap_or_default();
                                let resources = match forked_session.harness().get_resources().await {
                                    Ok(resources) => chat_resources_from_upstream(
                                        resources,
                                        project_context_sources,
                                    ),
                                    Err(_) => {
                                        let _ = events.send(ChatEvent::Failed(ChatFailure::Fork));
                                        continue;
                                    }
                                };
                                let session_id = forked_session.harness().session_id();
                                let session_name =
                                    forked_session.harness().get_name().await.ok().flatten();
                                let sessions =
                                    list_sessions(&cwd, &session_root).await.unwrap_or_default();
                                let usage = forked_session
                                    .usage_stats()
                                    .await
                                    .ok()
                                    .map(usage_from_stats);
                                session = forked_session;
                                plan_todo_state = next_plan_todo_state.clone();
                                upstream_events = fork_events;
                                let previous_context =
                                    std::mem::replace(&mut reload_context, fork_reload_context);
                                drop(previous_context);
                                extension_status_revision = None;
                                extension_status_snapshot = None;
                                extension_dialog_host = next_dialog_host;
                                let _ = events.send(ChatEvent::ExtensionDialogClosed);
                                let _ = events.send(ChatEvent::SessionForked {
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
                                    plan_todo_state: next_plan_todo_state,
                                    queued_messages,
                                    resources,
                                    extension_commands,
                                    extension_capabilities,
                                    themes,
                                    theme_diagnostics,
                                    extension_diagnostics: next_extension_diagnostics.snapshot(),
                                    oauth_providers: fork_oauth_providers.clone(),
                                });
                                oauth_providers = fork_oauth_providers;
                            }
                            Err(_) => {
                                let _ = events.send(ChatEvent::Failed(ChatFailure::Fork));
                            }
                        }
                    }
                    Some(ChatCommand::SetSessionName(name)) => {
                        let result = session
                            .harness()
                            .set_name(name.as_deref())
                            .await
                            .map(|()| name)
                            .map_err(|_| ChatFailure::Runtime);
                        let _ = events.send(ChatEvent::SessionNameChanged(result));
                    }
                    Some(ChatCommand::Export(format, path)) => {
                        match session.export(format.upstream(), &path).await {
                            Ok(()) => {
                                let _ = events.send(ChatEvent::Exported { path });
                            }
                            Err(_) => {
                                let _ = events.send(ChatEvent::Failed(ChatFailure::Export));
                            }
                        }
                    }
                    Some(ChatCommand::PrepareShare) => {
                        let result = async {
                            let entries = session
                                .entries()
                                .await
                                .map_err(|_| ChatFailure::Export)?;
                            let tip = session
                                .tip_id()
                                .await
                                .map_err(|_| ChatFailure::Export)?;
                            Ok(share_markdown_from_entries(entries, tip.as_deref()))
                        }
                        .await;
                        let _ = events.send(ChatEvent::ShareTranscript(result));
                    }
                    Some(ChatCommand::ImportSession(path)) => {
                        match crate::session_import::import_session_file(
                            &path,
                            &cwd,
                            &session_root,
                        )
                        .await
                        {
                            Ok(session_id) => {
                                let _ = events.send(ChatEvent::SessionImported(session_id));
                            }
                            Err(_) => {
                                let _ = events.send(ChatEvent::Failed(ChatFailure::Import));
                            }
                        }
                    }
                    Some(ChatCommand::Abort) => {}
                    Some(ChatCommand::Shutdown) | None => break,
                },
                event = upstream_events.recv() => match event {
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                        let _ = events.send(ChatEvent::Failed(ChatFailure::Runtime));
                        break;
                    }
                }
            }
        }
    }

    if active_prompt.is_some() {
        let _ = session.abort_and_reconcile().await;
    }
}

async fn submit_queue_message(
    session: &cli::agent_session::AgentSession,
    events: &mpsc::Sender<ChatEvent>,
    kind: ChatQueueKind,
    text: String,
    images: Vec<ai::types::ImageContent>,
) {
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or_default();
    let content = user_content(&text, images);
    let message =
        agent::message::AgentMessage::User(ai::types::UserMessage::new(content, timestamp));
    let result = match kind {
        ChatQueueKind::Steering => session.steer(message).await,
        ChatQueueKind::FollowUp => session.follow_up(message).await,
    };
    if result.is_ok() {
        let _ = events.send(ChatEvent::QueueAccepted { kind, text });
        send_queue_update(events, session).await;
    } else {
        let _ = events.send(ChatEvent::Failed(ChatFailure::Queue));
    }
}

fn user_content(text: &str, images: Vec<ai::types::ImageContent>) -> ai::types::UserContent {
    if images.is_empty() {
        return ai::types::UserContent::Text(text.to_owned());
    }
    let mut blocks = Vec::with_capacity(images.len() + if text.is_empty() { 0 } else { 1 });
    if !text.is_empty() {
        blocks.push(ai::types::Content::text(text));
    }
    blocks.extend(images.into_iter().map(ai::types::Content::Image));
    ai::types::UserContent::Blocks(blocks)
}

async fn send_queue_update(
    events: &mpsc::Sender<ChatEvent>,
    session: &cli::agent_session::AgentSession,
) {
    if let Ok(messages) = queue_snapshot(session).await {
        let _ = events.send(ChatEvent::QueueUpdated(messages));
    }
}

async fn restore_queue_to_client(
    events: &mpsc::Sender<ChatEvent>,
    session: &cli::agent_session::AgentSession,
) {
    match session.lane().clear_queue().await {
        Ok(queue) => {
            let messages = queue
                .steering
                .into_iter()
                .map(|message| ChatQueueRestoreMessage {
                    kind: ChatQueueKind::Steering,
                    text: message.text,
                    images: message.images,
                })
                .chain(
                    queue
                        .follow_up
                        .into_iter()
                        .map(|message| ChatQueueRestoreMessage {
                            kind: ChatQueueKind::FollowUp,
                            text: message.text,
                            images: message.images,
                        }),
                )
                .collect();
            let _ = events.send(ChatEvent::QueueRestored(Ok(messages)));
            send_queue_update(events, session).await;
        }
        Err(_) => {
            let _ = events.send(ChatEvent::QueueRestored(Err(ChatFailure::Queue)));
        }
    }
}

async fn queue_snapshot(
    session: &cli::agent_session::AgentSession,
) -> Result<Vec<ChatQueuedMessage>, ()> {
    let queue = session.lane().queued_messages().await.map_err(|_| ())?;
    Ok(queue
        .steering
        .into_iter()
        .map(|message| ChatQueuedMessage {
            kind: ChatQueueKind::Steering,
            text: message.text,
            image_count: message.images.len(),
        })
        .chain(
            queue
                .follow_up
                .into_iter()
                .map(|message| ChatQueuedMessage {
                    kind: ChatQueueKind::FollowUp,
                    text: message.text,
                    image_count: message.images.len(),
                }),
        )
        .collect())
}

async fn list_sessions(cwd: &Path, session_root: &Path) -> Result<Vec<ChatSessionInfo>, ()> {
    use crate::harness::session::jsonl::{
        JsonlSessionListOptions, JsonlSessionRepo, JsonlSessionRepoOptions,
    };

    let fs = Arc::new(crate::tools::os_env::OsExecutionEnv::with_cwd(
        cwd.to_path_buf(),
    ));
    let fs: Arc<dyn crate::tools::FileSystem> = fs;
    let repo = JsonlSessionRepo::new(
        JsonlSessionRepoOptions {
            fs,
            sessions_root: session_root.to_string_lossy().into_owned(),
            clock: Arc::new(crate::harness::session::SystemClock),
            ids: Arc::new(crate::harness::session::DefaultIdGenerator::new()),
        },
        cwd.to_string_lossy().into_owned(),
    );
    repo.list_typed(&JsonlSessionListOptions::default())
        .await
        .map(|sessions| {
            sessions
                .into_iter()
                .map(|session| ChatSessionInfo {
                    id: session.id,
                    modified_at: session.modified_at,
                })
                .collect()
        })
        .map_err(|_| ())
}

async fn list_tree_targets(
    session: &cli::agent_session::AgentSession,
) -> Result<(Vec<ChatTreeTarget>, Option<String>), ()> {
    use crate::harness::session::types::{EntryOrder, EntryQuery};

    let entries = session
        .harness()
        .find_entries(&EntryQuery {
            order: Some(EntryOrder::OldestFirst),
            ..Default::default()
        })
        .await
        .map_err(|_| ())?;
    let current_entry_id = session.tip_id().await.map_err(|_| ())?;
    let labels = session
        .harness()
        .snapshot()
        .await
        .ok()
        .map(|snapshot| snapshot.labels)
        .unwrap_or_default();
    let targets = entries
        .into_iter()
        .map(|entry| {
            let id = entry.id().to_owned();
            let short_id: String = id.chars().take(12).collect();
            let entry_label = labels.get(&id).cloned();
            let label = entry_label
                .as_deref()
                .map(|label| format!("{} · ", short_tree_label(label)))
                .unwrap_or_default();
            ChatTreeTarget {
                id,
                label: format!(
                    "{label}{} #{} · {short_id}",
                    entry.entry_type(),
                    entry.seq()
                ),
                entry_label,
            }
        })
        .collect();
    Ok((targets, current_entry_id))
}

fn is_retry_supported(
    entries: &[crate::harness::session::types::Entry],
    tip: Option<&str>,
) -> bool {
    use crate::agent::message::AgentMessageRole;

    let is_user = |entry: &&crate::harness::session::types::Entry| {
        matches!(entry.message_role(), Some(AgentMessageRole::User))
    };
    let latest_user = entries
        .iter()
        .filter(is_user)
        .max_by_key(|entry| entry.seq())
        .map(|entry| entry.id());
    let Some(mut current_id) = tip else {
        return false;
    };
    let by_id: HashMap<&str, &crate::harness::session::types::Entry> =
        entries.iter().map(|entry| (entry.id(), entry)).collect();
    while let Some(entry) = by_id.get(current_id) {
        if matches!(entry.message_role(), Some(AgentMessageRole::User)) {
            return latest_user == Some(entry.id());
        }
        let Some(parent_id) = entry.parent_id() else {
            break;
        };
        current_id = parent_id;
    }
    false
}

fn short_tree_label(label: &str) -> String {
    label
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .take(48)
        .collect()
}

fn discard_pending_events(events: &mut tokio::sync::broadcast::Receiver<agent::AgentEvent>) {
    loop {
        match events.try_recv() {
            Ok(_) | Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => {}
            Err(tokio::sync::broadcast::error::TryRecvError::Empty)
            | Err(tokio::sync::broadcast::error::TryRecvError::Closed) => break,
        }
    }
}

fn completion_event(
    result: crate::harness::agent_harness::RunResult,
    history: Option<Vec<ChatMessage>>,
    retry_supported: bool,
    plan_todo_state: Option<ChatPlanTodoState>,
) -> ChatEvent {
    use crate::harness::agent_harness::HarnessRunOutcome;
    let (final_message, failed) = match result.outcome {
        HarnessRunOutcome::Completed { final_message, .. }
        | HarnessRunOutcome::Aborted { final_message, .. } => (Some(final_message), false),
        HarnessRunOutcome::Failed { final_message, .. } => (final_message, true),
        HarnessRunOutcome::Suspended { .. } => (None, false),
    };
    let final_text =
        final_message.map(|message| ai::types::Content::text_only(&message.content, "\n"));
    ChatEvent::Finished {
        final_text,
        failed,
        history,
        retry_supported,
        plan_todo_state,
    }
}

async fn install_selected_project_context(
    harness: &crate::harness::agent_harness::AgentHarness,
    workspace_root: &Path,
    context_paths: &[PathBuf],
) -> Result<Vec<String>, ChatFailure> {
    if context_paths.is_empty() {
        return Ok(Vec::new());
    }
    let already_loaded = harness
        .get_resources()
        .await
        .ok()
        .map(|resources| {
            resources
                .context_files
                .into_iter()
                .filter_map(|path| std::fs::canonicalize(path).ok())
                .collect::<HashSet<_>>()
        })
        .unwrap_or_default();
    let workspace_root =
        std::fs::canonicalize(workspace_root).map_err(|_| ChatFailure::WorkspaceResources)?;
    let mut total_bytes = 0u64;
    let mut files = Vec::with_capacity(context_paths.len());
    for selected_path in context_paths {
        let path =
            std::fs::canonicalize(selected_path).map_err(|_| ChatFailure::WorkspaceResources)?;
        if !path.starts_with(&workspace_root)
            || !path
                .extension()
                .is_some_and(|extension| extension.to_string_lossy().eq_ignore_ascii_case("md"))
        {
            return Err(ChatFailure::WorkspaceResources);
        }
        if already_loaded.contains(&path) {
            continue;
        }
        let file = std::fs::File::open(&path).map_err(|_| ChatFailure::WorkspaceResources)?;
        if std::fs::canonicalize(&path).map_err(|_| ChatFailure::WorkspaceResources)? != path {
            return Err(ChatFailure::WorkspaceResources);
        }
        if !file
            .metadata()
            .map_err(|_| ChatFailure::WorkspaceResources)?
            .is_file()
        {
            return Err(ChatFailure::WorkspaceResources);
        }
        let mut bytes = Vec::new();
        file.take(MAX_PROJECT_RESOURCE_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| ChatFailure::WorkspaceResources)?;
        if bytes.len() as u64 > MAX_PROJECT_RESOURCE_FILE_BYTES {
            return Err(ChatFailure::WorkspaceResources);
        }
        total_bytes = total_bytes.saturating_add(bytes.len() as u64);
        if total_bytes > MAX_PROJECT_RESOURCE_TOTAL_BYTES {
            return Err(ChatFailure::WorkspaceResources);
        }
        let content = String::from_utf8(bytes).map_err(|_| ChatFailure::WorkspaceResources)?;
        let relative_path = path
            .strip_prefix(&workspace_root)
            .map_err(|_| ChatFailure::WorkspaceResources)?
            .to_path_buf();
        files.push(crate::harness::context_files::ContextFile {
            path: relative_path,
            content,
        });
    }
    let context = crate::harness::context_files::format_project_context(&files);
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let mut system_prompt = harness
        .get_system_prompt()
        .await
        .map_err(|_| ChatFailure::Startup)?
        .unwrap_or_default();
    system_prompt.push_str(&context);
    harness
        .set_system_prompt(Some(system_prompt))
        .await
        .map_err(|_| ChatFailure::Startup)?;
    Ok(files
        .iter()
        .filter_map(|file| workspace_root.join(&file.path).to_str().map(str::to_owned))
        .collect())
}

async fn append_application_system_prompt(
    harness: &crate::harness::agent_harness::AgentHarness,
    prompt: Option<&str>,
) -> Result<(), ChatFailure> {
    let Some(prompt) = prompt.filter(|prompt| !prompt.is_empty()) else {
        return Ok(());
    };
    let mut system_prompt = harness
        .get_system_prompt()
        .await
        .map_err(|_| ChatFailure::Startup)?
        .unwrap_or_default();
    let addition = format!("\n\nAdditional user instructions configured in OSXUtility:\n{prompt}");
    while let Some(start) = system_prompt.rfind(&addition) {
        system_prompt.replace_range(start..start + addition.len(), "");
    }
    system_prompt.push_str(&addition);
    harness
        .set_system_prompt(Some(system_prompt))
        .await
        .map_err(|_| ChatFailure::Startup)
}

fn app_agent_approved_extensions() -> Vec<crate::NativeExtension> {
    crate::installed_native_extensions()
        .map(|extensions| {
            extensions
                .into_iter()
                .filter(|extension| extension.approved)
                .collect()
        })
        .unwrap_or_default()
}

fn configure_extension_args(
    args: &mut cli::args::Args,
    project_trusted: bool,
    approved_extensions: &[crate::NativeExtension],
) {
    if !project_trusted || approved_extensions.is_empty() {
        return;
    }
    args.no_extensions = false;
    args.dev_local_only = true;
    args.extension = approved_extensions
        .iter()
        .map(|extension| extension.path.clone())
        .collect();
    // Local-only mode disables automatic global skill and prompt discovery.
    // Keep the CLI's global resources available, followed by explicitly picked
    // resources, while still excluding implicit extension directories.
    let selected_skills = std::mem::take(&mut args.skill);
    args.skill = cli::resource_dirs::global_skill_dirs();
    args.skill.extend(selected_skills);
    let selected_templates = std::mem::take(&mut args.prompt_template);
    args.prompt_template = cli::resource_dirs::global_prompt_template_dirs();
    args.prompt_template.extend(selected_templates);
    // An explicit allowlist also filters extension tools in pi-rust. With
    // approved plugins, use the upstream default set and wrap every exposed
    // plugin tool in the product's per-call approval gate below.
    args.tools = None;
}

fn configure_reload_extension_args(
    args: &mut cli::args::Args,
    project_trusted: bool,
    approved_extensions: &[crate::NativeExtension],
    project_skill_paths: &[PathBuf],
    project_template_paths: &[PathBuf],
) {
    args.no_extensions = true;
    args.dev_local_only = false;
    args.extension.clear();
    args.skill = project_skill_paths.to_vec();
    args.prompt_template = project_template_paths.to_vec();
    configure_extension_args(args, project_trusted, approved_extensions);
}

fn current_approved_extensions(project_trusted: bool) -> Result<Vec<crate::NativeExtension>, ()> {
    if !project_trusted {
        return Ok(Vec::new());
    }
    crate::installed_native_extensions()
        .map(|extensions| {
            extensions
                .into_iter()
                .filter(|extension| extension.approved)
                .collect()
        })
        .map_err(|_| ())
}

fn validate_approved_extension_set(
    approved_extensions: &[crate::NativeExtension],
) -> Result<(), ()> {
    if approved_extensions.is_empty() {
        return Ok(());
    }
    let current_extensions = crate::installed_native_extensions().map_err(|_| ())?;
    if approved_extensions.iter().any(|expected| {
        !current_extensions.iter().any(|current| {
            current.approved && current.path == expected.path && current.sha256 == expected.sha256
        })
    }) {
        return Err(());
    }
    Ok(())
}

fn invalidate_revoked_extension_routes(reload_context: &cli::session::ReloadContext) {
    let session_guard = reload_context
        .extension_session
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut bridge_guard = reload_context
        .action_bridge
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(snapshot) = session_guard.snapshot_arc() {
        snapshot
            .active_flag()
            .store(false, std::sync::atomic::Ordering::SeqCst);
    }
    if let Some(bridge) = bridge_guard.take() {
        bridge.invalidate();
    }
    drop(bridge_guard);
    drop(session_guard);
}

fn deactivate_revoked_extension_session(reload_context: &cli::session::ReloadContext) {
    invalidate_revoked_extension_routes(reload_context);
    let old_session = {
        let mut session_guard = reload_context
            .extension_session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        std::mem::replace(
            &mut *session_guard,
            crate::extensions::ExtensionSession::none(),
        )
    };
    old_session.begin_shutdown();
    drop(old_session);
}

fn validate_loaded_extensions(
    reload_context: &cli::session::ReloadContext,
    approved_extensions: &[crate::NativeExtension],
) -> Result<HashSet<String>, ()> {
    let extension_session = reload_context.extension_session.lock().map_err(|_| ())?;
    validate_extension_session(&extension_session, approved_extensions)
}

fn validate_extension_session(
    extension_session: &crate::extensions::ExtensionSession,
    approved_extensions: &[crate::NativeExtension],
) -> Result<HashSet<String>, ()> {
    let mut expected_paths = approved_extensions
        .iter()
        .map(|extension| extension.path.clone())
        .collect::<Vec<_>>();
    let mut loaded_paths = extension_session.loaded_paths().to_vec();
    expected_paths.sort();
    loaded_paths.sort();
    if expected_paths != loaded_paths {
        return Err(());
    }
    if extension_session.owns_stdio() {
        return Err(());
    }
    validate_approved_extension_set(approved_extensions)?;
    let names = extension_session
        .snapshot()
        .into_iter()
        .flat_map(|snapshot| snapshot.tools())
        .map(|tool| tool.tool.name.clone())
        .collect::<Vec<_>>();
    let reserved = [
        "read",
        "ls",
        "grep",
        "find",
        "write",
        "edit",
        "bash",
        "powershell",
        "durable",
        "docs",
    ];
    let mut unique_names = HashSet::new();
    for name in names {
        if reserved.contains(&name.as_str()) || !unique_names.insert(name) {
            return Err(());
        }
    }
    Ok(unique_names)
}

async fn start_durable_status_query(
    harness: &crate::harness::agent_harness::AgentHarness,
    events: &mpsc::Sender<ChatEvent>,
    request_id: u64,
) {
    let tool = match harness.get_tools().await {
        Ok(tools) => tools
            .into_iter()
            .find(|tool| tool.tool.schema().name == "durable")
            .map(|tool| tool.tool),
        Err(_) => None,
    };
    let Some(tool) = tool else {
        let _ = events.send(ChatEvent::DurableStatusResult {
            request_id,
            result: Err(ChatFailure::Runtime),
        });
        return;
    };

    let tool_call_id = format!("ui-durable-status-{request_id}");
    let events = events.clone();
    tokio::spawn(async move {
        let result = tool
            .execute(
                &tool_call_id,
                serde_json::json!({ "action": "status" }),
                tokio_util::sync::CancellationToken::new(),
                Arc::new(|_: agent::types::ToolResultPartial| {}),
            )
            .await
            .map(|result| result.details)
            .map_err(|_| ChatFailure::Runtime);
        let _ = events.send(ChatEvent::DurableStatusResult { request_id, result });
    });
}

async fn start_durable_runs_query(
    harness: &crate::harness::agent_harness::AgentHarness,
    replies: &ApprovalReplies,
    events: &mpsc::Sender<ChatEvent>,
    request_id: u64,
    cursor: Option<serde_json::Value>,
) {
    let cursor = match cursor {
        None | Some(serde_json::Value::Null) => None,
        Some(value) => {
            match serde_json::from_value::<crate::harness::durable::DurableExecutionCursor>(value) {
                Ok(cursor) => Some(cursor),
                Err(_) => {
                    let _ = events.send(ChatEvent::DurableRunsPage {
                        request_id,
                        result: Err(ChatFailure::Runtime),
                    });
                    return;
                }
            }
        }
    };
    let cursor_preview = serde_json::to_value(&cursor).unwrap_or(serde_json::Value::Null);
    let arguments = match serde_json::to_string_pretty(&serde_json::json!({
        "type": "get_durable_runs",
        "version": 1,
        "cursor": cursor_preview,
    })) {
        Ok(arguments) if arguments.len() <= MAX_DURABLE_RUNS_APPROVAL_BYTES => arguments,
        _ => {
            let _ = events.send(ChatEvent::DurableRunsPage {
                request_id,
                result: Err(ChatFailure::Runtime),
            });
            return;
        }
    };
    let actor = match crate::harness::durable::DurableActor::child("material-ui-history") {
        Ok(actor) => actor,
        Err(_) => {
            let _ = events.send(ChatEvent::DurableRunsPage {
                request_id,
                result: Err(ChatFailure::Runtime),
            });
            return;
        }
    };
    let service = crate::harness::durable::DurableService::bind(harness, actor);
    let lane = harness.lane_name().to_owned();
    let approval_id = format!("ui-durable-history-{request_id}");
    let (reply, response) = tokio::sync::oneshot::channel();
    {
        let mut pending = replies.lock().await;
        if pending.contains_key(&approval_id) {
            let _ = events.send(ChatEvent::DurableRunsPage {
                request_id,
                result: Err(ChatFailure::Runtime),
            });
            return;
        }
        pending.insert(approval_id.clone(), reply);
    }
    let request = crate::ToolApprovalRequest {
        id: approval_id.clone(),
        tool_name: "durable_history".to_owned(),
        target_path: format!(
            "pi-rust session {} lane {lane} durable execution history",
            harness.session_id(),
        ),
        arguments,
    };
    if events
        .send(ChatEvent::ToolApprovalRequired(request))
        .is_err()
    {
        replies.lock().await.remove(&approval_id);
        return;
    }

    let replies = replies.clone();
    let events = events.clone();
    tokio::spawn(async move {
        let approved = response.await.unwrap_or(false);
        replies.lock().await.remove(&approval_id);
        let result = if !approved {
            Err(ChatFailure::Runtime)
        } else {
            service
                .execution_page(cursor.as_ref())
                .await
                .map_err(|_| ChatFailure::Runtime)
                .and_then(|page| serde_json::to_value(page).map_err(|_| ChatFailure::Runtime))
        };
        let _ = events.send(ChatEvent::DurableRunsPage { request_id, result });
    });
}

async fn install_approved_tools(
    harness: &crate::harness::agent_harness::AgentHarness,
    approved_extensions: &[crate::NativeExtension],
    extension_tool_names: &HashSet<String>,
    workspace: &Path,
    replies: ApprovalReplies,
    events: mpsc::Sender<ChatEvent>,
) -> Result<(), ()> {
    let mut tools = harness.get_tools().await.map_err(|_| ())?;
    let settings = cli::settings::load_settings().ok();
    let default_tools = settings
        .as_ref()
        .and_then(|settings| settings.default_tools.clone());
    let command_prefix = settings.and_then(|settings| settings.shell_command_prefix);
    let enabled = |name: &str| default_chat_tool_enabled(name, default_tools.as_deref());
    let expected_builtin_tools = builtin_chat_tool_names()
        .iter()
        .copied()
        .filter(|name| enabled(name))
        .collect::<HashSet<_>>();
    let available_builtin_tools = tools
        .iter()
        .map(|tool| tool.tool.schema().name.as_str())
        .collect::<HashSet<_>>();
    if expected_builtin_tools
        .iter()
        .any(|name| !available_builtin_tools.contains(name))
    {
        return Err(());
    }
    let upstream_tool_names = [
        "read",
        "durable",
        "docs",
        "bash",
        "edit",
        "write",
        "powershell",
    ]
    .into_iter()
    .collect::<HashSet<_>>();
    if tools.iter().any(|tool| {
        let name = tool.tool.schema().name.as_str();
        !upstream_tool_names.contains(name) && !extension_tool_names.contains(name)
    }) || extension_tool_names.iter().any(|name| {
        tools
            .iter()
            .filter(|tool| tool.tool.schema().name == *name)
            .count()
            != 1
    }) {
        return Err(());
    }
    tools.retain(|tool| {
        let name = tool.tool.schema().name.as_str();
        (matches!(name, "read" | "durable" | "docs") && enabled(name))
            || extension_tool_names.contains(name)
    });
    let os_env = Arc::new(crate::tools::OsExecutionEnv::with_cwd(
        workspace.to_path_buf(),
    ));
    let env: Arc<dyn crate::tools::ExecutionEnv> = os_env.clone();
    let mutating_env: Arc<dyn crate::tools::MutatingEnv> = os_env;
    let tool_context = crate::tools::ExecutionToolContext::new(env, Some(mutating_env));
    if enabled("write") {
        tools.push(crate::harness::types::HarnessTool::new(
            crate::tools::create_write_tool(&tool_context),
        ));
    }
    if enabled("edit") {
        tools.push(crate::harness::types::HarnessTool::new(
            crate::tools::create_edit_tool(&tool_context),
        ));
    }
    if cfg!(windows) && enabled("powershell") {
        tools.push(crate::harness::types::HarnessTool::new(
            crate::tools::create_powershell_tool(&tool_context),
        ));
    }
    if enabled("bash") {
        tools.push(crate::harness::types::HarnessTool::new(
            crate::tools::create_bash_tool(
                &tool_context,
                Some(crate::tools::BashToolOptions {
                    command_prefix,
                    default_timeout: Some(120.0),
                    ..Default::default()
                }),
            ),
        ));
    }
    tools.push(
        crate::harness::types::HarnessTool::new(crate::tools::create_ls_tool(&tool_context, None))
            .with_replay(crate::harness::types::ToolReplay::Safe),
    );
    tools.push(
        crate::harness::types::HarnessTool::new(crate::tools::create_grep_tool(
            &tool_context,
            None,
        ))
        .with_replay(crate::harness::types::ToolReplay::Safe),
    );
    tools.push(
        crate::harness::types::HarnessTool::new(crate::tools::create_find_tool(
            &tool_context,
            None,
        ))
        .with_replay(crate::harness::types::ToolReplay::Safe),
    );
    let approval_events = events.clone();
    let notify = Arc::new(move |request| {
        approval_events
            .send(ChatEvent::ToolApprovalRequired(request))
            .is_ok()
    });
    let activity_events = events.clone();
    let extension_activity_notify: ExtensionActivityNotifier = Arc::new(move |activity| {
        activity_events
            .send(ChatEvent::ExtensionToolActivity(activity))
            .is_ok()
    });
    let mut special_scopes = HashMap::from([
        (
            "durable".to_owned(),
            format!("pi-rust session {} durable journal", harness.session_id()),
        ),
        (
            "docs".to_owned(),
            "embedded pi-rust documentation".to_owned(),
        ),
    ]);
    for tool_name in extension_tool_names {
        let plugin_fingerprints = approved_extensions
            .iter()
            .map(|extension| {
                format!(
                    "{} (SHA-256 {})",
                    extension.path.display(),
                    extension.sha256
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        special_scopes.insert(
            tool_name.clone(),
            format!(
                "Native extension tool {tool_name}, registered by approved plugin file(s): {plugin_fingerprints}"
            ),
        );
    }
    for tool in &mut tools {
        let tool_name = tool.tool.schema().name.clone();
        let extension_activity = extension_tool_names
            .contains(&tool_name)
            .then(|| extension_activity_notify.clone());
        tool.tool = Arc::new(ApprovalTool::new(
            tool.tool.clone(),
            workspace.to_path_buf(),
            special_scopes.clone(),
            replies.clone(),
            notify.clone(),
            extension_activity,
        ));
    }
    let active_tools = tools
        .iter()
        .map(|tool| tool.tool.schema().name.clone())
        .collect::<Vec<_>>();
    harness
        .set_tools(tools, Some(active_tools))
        .await
        .map_err(|_| ())?;
    let mut system_prompt = harness
        .get_system_prompt()
        .await
        .map_err(|_| ())?
        .unwrap_or_default();
    system_prompt.push_str(
        "\n\nWorkspace tools available: read, ls, grep, find, write, edit, and bash. On Windows, PowerShell is also available. Every file operation and command requires its own user approval. File operations are checked against the selected workspace. Commands start in that workspace but are not sandboxed and can access other files and network resources; the approval card shows the complete command and timeout before execution. Bash defaults to a 120-second timeout. PowerShell stages the approved script in a temporary file and is available only on Windows.",
    );
    system_prompt.push_str(
        "\n\nThe native durable workflow tool is an experimental, manually operated session journal for workflow status and a queue. Every call, including reads, requires individual user approval. Approved mutations are persisted with this session history. It does not schedule, execute, delegate, or automatically replay work; treat recovery as an explicit intent that requires user review.",
    );
    system_prompt.push_str(
        "\n\nThe docs tool searches only the rpi documentation embedded in this application. Each lookup requires individual approval showing the topic and query; the returned documentation is included in the conversation context.",
    );
    if !approved_extensions.is_empty() {
        system_prompt.push_str(
            "\n\nApproved native extensions are loaded without a sandbox and run with the application's full user permissions. Their startup hooks, event handlers, providers, commands, resources, and renderers may execute without a separate tool call. Every registered extension tool is wrapped in an individual approval prompt that shows its arguments and the approved plugin fingerprints; approval of a tool call does not grant blanket approval for later calls.",
        );
    }
    harness
        .set_system_prompt(Some(system_prompt))
        .await
        .map_err(|_| ())
}

async fn resolve_tool_approval(replies: &ApprovalReplies, id: &str, approved: bool) {
    if let Some(reply) = replies.lock().await.remove(id) {
        let _ = reply.send(approved);
    }
}

async fn reject_pending_tool_approvals(replies: &ApprovalReplies) {
    let pending = std::mem::take(&mut *replies.lock().await);
    for (_, reply) in pending {
        let _ = reply.send(false);
    }
}

fn chat_resources_from_upstream(
    resources: crate::harness::types::AgentHarnessResources,
    selected_context_files: Vec<String>,
) -> ChatResources {
    let mut context_files = resources.context_files;
    context_files.extend(selected_context_files);
    ChatResources {
        skills: resources
            .skills
            .unwrap_or_default()
            .into_iter()
            .map(|skill| ChatSkill {
                name: skill.name,
                description: skill.description,
            })
            .collect(),
        prompt_templates: resources
            .prompt_templates
            .unwrap_or_default()
            .into_iter()
            .map(|template| ChatPromptTemplate {
                name: template.name,
                description: template.description,
            })
            .collect(),
        context_files,
    }
}

fn usage_from_stats(stats: cli::agent_session::SessionUsageStats) -> ChatUsage {
    ChatUsage {
        message_count: stats.message_count,
        total_tokens: stats.total_tokens,
        cached_tokens: stats.cached_tokens,
        uncached_tokens: stats.uncached_tokens,
        cost_total: stats.cost_total,
    }
}

async fn usage_details_from_session(
    session: &cli::agent_session::AgentSession,
) -> Result<ChatUsageDetails, ChatFailure> {
    let total = session
        .total_usage()
        .await
        .map_err(|_| ChatFailure::Runtime)?;
    let snapshot = session.snapshot().await.map_err(|_| ChatFailure::Runtime)?;
    let active_operation = snapshot.active.map(|active| {
        let run_id = bounded_extension_text(&active.run_id, 128);
        bounded_extension_text(&format!("{} ({run_id})", active.kind.as_str()), 256)
    });
    Ok(ChatUsageDetails {
        input_tokens: total.input,
        output_tokens: total.output,
        lane: bounded_extension_text(&snapshot.lane, 128),
        leaf_id: snapshot
            .leaf_id
            .as_deref()
            .map(|leaf| bounded_extension_text(leaf, 128)),
        active_operation,
    })
}

fn start_usage_details_query(
    session: cli::agent_session::AgentSession,
    events: mpsc::Sender<ChatEvent>,
    request_id: u64,
) {
    tokio::spawn(async move {
        let result = usage_details_from_session(&session).await;
        let _ = events.send(ChatEvent::UsageDetails { request_id, result });
    });
}

fn is_plan_todo_tool(name: &str) -> bool {
    matches!(name, "plan_mode_start" | "plan_mode_complete" | "todo")
}

fn chat_plan_todo_update_from_tool_result(
    tool_name: &str,
    details: Option<&serde_json::Value>,
) -> Option<ChatPlanTodoUpdate> {
    if !is_plan_todo_tool(tool_name) {
        return None;
    }
    let details = details?;
    if details.get("error").is_some() {
        return None;
    }
    match tool_name {
        "plan_mode_start" | "plan_mode_complete" => parse_plan_update(details, true),
        "todo" => parse_todo_update(details),
        _ => None,
    }
}

fn chat_plan_todo_update_from_extension_result(
    result: &serde_json::Value,
) -> Option<ChatPlanTodoUpdate> {
    if !matches!(
        result.get("kind").and_then(serde_json::Value::as_str),
        None | Some("message")
    ) {
        return None;
    }
    let details = result.get("details")?;
    if details.get("error").is_some() {
        return None;
    }
    parse_plan_update(details, true)
}

fn chat_plan_todo_update_from_custom(
    custom_type: &str,
    data: Option<&serde_json::Value>,
) -> Option<ChatPlanTodoUpdate> {
    let data = data?;
    match custom_type {
        "plan-mode" => parse_plan_update(data, false),
        "todo" | "todo-state" => parse_todo_update(data),
        _ => None,
    }
}

fn parse_plan_update(
    details: &serde_json::Value,
    require_kind: bool,
) -> Option<ChatPlanTodoUpdate> {
    if require_kind && details.get("kind").and_then(serde_json::Value::as_str) != Some("plan") {
        return None;
    }
    if details.get("error").is_some() {
        return None;
    }
    let active = details.get("active")?.as_bool()?;
    let text = match details.get("plan") {
        None | Some(serde_json::Value::Null) => String::new(),
        Some(serde_json::Value::String(text)) => {
            bounded_plan_todo_text(text, MAX_PLAN_TEXT_BYTES, MAX_PLAN_LINES)?
        }
        _ => return None,
    };
    Some(ChatPlanTodoUpdate::Plan {
        text,
        active,
        expanded: details.get("expanded").and_then(serde_json::Value::as_bool),
    })
}

fn parse_todo_update(details: &serde_json::Value) -> Option<ChatPlanTodoUpdate> {
    if details.get("error").is_some() {
        return None;
    }
    let rows = details.get("todos")?.as_array()?;
    if rows.len() > MAX_TODO_ITEMS {
        return None;
    }
    let mut total_bytes = 0usize;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let text = row.get("text")?.as_str()?;
        if text.len() > MAX_TODO_TEXT_BYTES {
            return None;
        }
        let text = bounded_plan_todo_text(text, MAX_TODO_TEXT_BYTES, MAX_PLAN_LINES)?;
        let status = if row.get("done").and_then(serde_json::Value::as_bool) == Some(true) {
            "completed"
        } else {
            row.get("status")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("pending")
        };
        if status.len() > MAX_TODO_STATUS_BYTES {
            return None;
        }
        let status = bounded_plan_todo_text(status, MAX_TODO_STATUS_BYTES, 1)?;
        total_bytes = total_bytes
            .checked_add(text.len())?
            .checked_add(status.len())?;
        if total_bytes > MAX_TODO_TOTAL_BYTES {
            return None;
        }
        items.push(ChatPlanTodoItem { text, status });
    }
    Some(ChatPlanTodoUpdate::Todos(items))
}

fn bounded_plan_todo_text(text: &str, max_bytes: usize, max_lines: usize) -> Option<String> {
    if text.len() > max_bytes {
        return None;
    }
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    if normalized.lines().count() > max_lines {
        return None;
    }
    Some(
        normalized
            .chars()
            .filter(|character| !character.is_control() || matches!(character, '\n' | '\t'))
            .collect(),
    )
}

fn chat_plan_todo_state_from_entries(
    entries: &[crate::harness::session::types::Entry],
    tip: Option<&str>,
) -> ChatPlanTodoState {
    use crate::harness::session::types::Entry;

    let by_id: HashMap<&str, &Entry> = entries.iter().map(|entry| (entry.id(), entry)).collect();
    let mut latest_plan = None;
    let mut latest_todo = None;
    let mut latest_todo_state = None;
    let mut current = tip;
    let mut visited = HashSet::new();
    while let Some(id) = current {
        if !visited.insert(id) {
            break;
        }
        let Some(entry) = by_id.get(id).copied() else {
            break;
        };
        if let Entry::Custom(custom) = entry {
            match custom.custom_type.as_str() {
                "plan-mode" if latest_plan.is_none() => latest_plan = Some(entry),
                "todo" if latest_todo.is_none() => latest_todo = Some(entry),
                "todo-state" if latest_todo_state.is_none() => latest_todo_state = Some(entry),
                _ => {}
            }
        }
        current = entry.base().parent_id.as_deref();
    }

    let mut candidates = [latest_plan, latest_todo, latest_todo_state]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    candidates.sort_by_key(|entry| entry.seq());
    let mut state = ChatPlanTodoState::default();
    for entry in candidates {
        let Entry::Custom(custom) = entry else {
            continue;
        };
        if let Some(update) =
            chat_plan_todo_update_from_custom(&custom.custom_type, custom.data.as_ref())
        {
            update.apply_to(&mut state);
        }
    }
    state
}

fn history_from_entries(
    entries: Vec<crate::harness::session::types::Entry>,
    tip: Option<&str>,
) -> Vec<ChatMessage> {
    let mut by_id: HashMap<String, crate::harness::session::types::Entry> = entries
        .into_iter()
        .map(|entry| (entry.id().to_owned(), entry))
        .collect();
    let mut path = Vec::new();
    let mut current = tip.map(str::to_owned);
    let mut visited = HashSet::new();
    while let Some(id) = current {
        if !visited.insert(id.clone()) {
            break;
        }
        let Some(entry) = by_id.get(&id) else {
            break;
        };
        current = entry.base().parent_id.clone();
        path.push(id);
    }
    let mut tool_call_arguments = HashMap::<String, String>::new();
    path.into_iter()
        .rev()
        .filter_map(|id| by_id.remove(&id))
        .filter_map(|entry| {
            let entry_id = entry.id().to_owned();
            match entry {
                crate::harness::session::types::Entry::Message(entry) => match entry.message {
                    agent::message::AgentMessage::User(message) => {
                        let (text, images) = match message.content {
                            ai::types::UserContent::Text(text) => (text, Vec::new()),
                            ai::types::UserContent::Blocks(blocks) => {
                                let text = ai::types::Content::text_only(&blocks, "\n");
                                let images = blocks
                                    .into_iter()
                                    .filter_map(|block| match block {
                                        ai::types::Content::Image(image) => Some(image),
                                        _ => None,
                                    })
                                    .collect();
                                (text, images)
                            }
                        };
                        (!text.is_empty() || !images.is_empty()).then_some(ChatMessage {
                            role: ChatRole::User,
                            text,
                            thinking: String::new(),
                            images,
                            extension_render: None,
                            tool_execution: None,
                        })
                    }
                    agent::message::AgentMessage::Assistant(message) => {
                        for block in &message.content {
                            if let ai::types::Content::ToolCall(tool_call) = block {
                                let arguments = serde_json::to_string(&tool_call.arguments)
                                    .unwrap_or_else(|_| "{}".to_owned());
                                tool_call_arguments.insert(tool_call.id.clone(), arguments);
                            }
                        }
                        let text = ai::types::Content::text_only(&message.content, "\n");
                        let thinking = message
                            .content
                            .iter()
                            .filter_map(|block| match block {
                                ai::types::Content::Thinking(thinking) => {
                                    Some(thinking.thinking.as_str())
                                }
                                _ => None,
                            })
                            .collect::<Vec<_>>()
                            .join("\n\n");
                        let images: Vec<ai::types::ImageContent> = message
                            .content
                            .into_iter()
                            .filter_map(|block| match block {
                                ai::types::Content::Image(image) => Some(image),
                                _ => None,
                            })
                            .collect();
                        (!text.is_empty() || !thinking.is_empty() || !images.is_empty()).then_some(
                            ChatMessage {
                                role: ChatRole::Assistant,
                                extension_render: Some(ChatExtensionRenderRequest {
                                    key: format!("{entry_id}:markdown"),
                                    kind: ChatExtensionRenderKind::Markdown,
                                    payload: serde_json::json!({ "markdown": text }),
                                }),
                                text,
                                thinking,
                                images,
                                tool_execution: None,
                            },
                        )
                    }
                    agent::message::AgentMessage::Custom(message) => {
                        let text = custom_message_fallback(&message);
                        let payload = serde_json::json!({
                            "customType": message.role,
                            "content": message.content,
                            "details": message.data,
                        });
                        Some(ChatMessage {
                            role: ChatRole::Extension,
                            text,
                            thinking: String::new(),
                            images: Vec::new(),
                            tool_execution: None,
                            extension_render: Some(ChatExtensionRenderRequest {
                                key: format!("{entry_id}:message"),
                                kind: ChatExtensionRenderKind::Message,
                                payload,
                            }),
                        })
                    }
                    agent::message::AgentMessage::ToolResult(message) => {
                        if !message.is_error
                            && chat_plan_todo_update_from_tool_result(
                                &message.tool_name,
                                message.details.as_ref(),
                            )
                            .is_some()
                        {
                            tool_call_arguments.remove(&message.tool_call_id);
                            return None;
                        }
                        let arguments = tool_call_arguments
                            .remove(&message.tool_call_id)
                            .unwrap_or_else(|| "{}".to_owned());
                        let status = if message.is_error {
                            ChatToolExecutionStatus::Failed
                        } else {
                            ChatToolExecutionStatus::Completed
                        };
                        let output_markdown = message
                            .details
                            .as_ref()
                            .and_then(|details| details.get("markdown"))
                            .and_then(serde_json::Value::as_bool)
                            .unwrap_or(false);
                        let details = message.details.clone();
                        let tool_execution = chat_tool_execution(
                            message.tool_call_id,
                            message.tool_name,
                            arguments,
                            message.content,
                            details.as_ref(),
                            output_markdown,
                            status,
                        );
                        Some(ChatMessage {
                            role: ChatRole::Tool,
                            text: String::new(),
                            thinking: String::new(),
                            images: Vec::new(),
                            extension_render: None,
                            tool_execution: Some(tool_execution),
                        })
                    }
                },
                crate::harness::session::types::Entry::Custom(entry)
                    if !matches!(
                        entry.custom_type.as_str(),
                        "plan-mode" | "todo" | "todo-state"
                    ) =>
                {
                    let custom_type = entry.custom_type;
                    let text = custom_entry_fallback(&custom_type, entry.data.as_ref());
                    let payload = serde_json::json!({
                        "customType": custom_type,
                        "data": entry.data,
                    });
                    Some(ChatMessage {
                        role: ChatRole::Extension,
                        text,
                        thinking: String::new(),
                        images: Vec::new(),
                        tool_execution: None,
                        extension_render: Some(ChatExtensionRenderRequest {
                            key: format!("{entry_id}:entry"),
                            kind: ChatExtensionRenderKind::Entry,
                            payload,
                        }),
                    })
                }
                _ => None,
            }
        })
        .collect()
}

fn share_markdown_from_entries(
    entries: Vec<crate::harness::session::types::Entry>,
    tip: Option<&str>,
) -> String {
    use crate::harness::session::types::Entry;

    let mut by_id: HashMap<String, Entry> = entries
        .into_iter()
        .map(|entry| (entry.id().to_owned(), entry))
        .collect();
    let mut path = Vec::new();
    let mut current = tip.map(str::to_owned);
    let mut visited = HashSet::new();
    while let Some(id) = current {
        if !visited.insert(id.clone()) {
            break;
        }
        let Some(entry) = by_id.get(&id) else {
            break;
        };
        current = entry.base().parent_id.clone();
        path.push(id);
    }

    let mut markdown = String::from("# Session\n\n");
    for id in path.into_iter().rev() {
        let Some(Entry::Message(entry)) = by_id.remove(&id) else {
            continue;
        };
        match &entry.message {
            agent::message::AgentMessage::User(message) => {
                let text = match &message.content {
                    ai::types::UserContent::Text(text) => text.clone(),
                    ai::types::UserContent::Blocks(blocks) => blocks
                        .iter()
                        .filter_map(|block| match block {
                            ai::types::Content::Text(text) => Some(text.text.clone()),
                            ai::types::Content::Image(_) => Some("[Image]".to_owned()),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join("\n"),
                };
                markdown.push_str(&format!("## User\n\n{text}\n\n"));
            }
            agent::message::AgentMessage::Assistant(message) => {
                let text = message
                    .content
                    .iter()
                    .filter_map(|block| match block {
                        ai::types::Content::Text(text) => Some(text.text.clone()),
                        ai::types::Content::Thinking(thinking) => {
                            Some(format!("<thinking>{}</thinking>", thinking.thinking))
                        }
                        ai::types::Content::ToolCall(tool_call) => {
                            Some(format!("[Tool Call: {}]", tool_call.name))
                        }
                        ai::types::Content::Image(_) => Some("[Image]".to_owned()),
                    })
                    .collect::<Vec<_>>()
                    .join("\n\n");
                if !text.is_empty() {
                    markdown.push_str(&format!("## Assistant\n\n{text}\n\n"));
                }
            }
            _ => {}
        }
    }
    markdown
}

fn custom_message_fallback(message: &agent::message::CustomMessage) -> String {
    let content = ai::types::Content::text_only(&message.content, "\n");
    if content.is_empty() {
        format!("{}: {}", message.role, message.data)
    } else {
        format!("{}: {}", message.role, content)
    }
}

fn custom_entry_fallback(custom_type: &str, data: Option<&serde_json::Value>) -> String {
    let Some(text) = data
        .and_then(|data| {
            data.get("summary")
                .or_else(|| data.get("text"))
                .or_else(|| data.get("output"))
        })
        .and_then(serde_json::Value::as_str)
        .filter(|text| !text.trim().is_empty())
    else {
        return custom_type.to_owned();
    };
    text.to_owned()
}
