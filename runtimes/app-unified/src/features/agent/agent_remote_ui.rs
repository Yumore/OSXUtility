use crate::agent_image_preview::{ImagePreviewCache, ImagePreviewSource, MAX_IMAGE_PREVIEW_BYTES};
use crate::agent_markdown_view::MarkdownMessage;
use crate::language::{self, Language};
use app_agent::cli::session_driver::{
    DriverCommand, DriverEvent, DriverStatus, RemoteDriver, SessionDriver,
};
use app_agent::tui::AssistantBlock;
use app_material::ThemeMode;
use eframe::egui::{self, RichText};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc as async_mpsc;
use zeroize::{Zeroize, Zeroizing};

const REMOTE_TRANSCRIPT_LIMIT: usize = 256;
const REMOTE_TEXT_LIMIT: usize = 32 * 1024;
const REMOTE_ASSISTANT_BLOCK_LIMIT: usize = 128;
const REMOTE_JSON_LIMIT: usize = 16 * 1024;
const REMOTE_IMAGE_PREVIEW_TOTAL_BYTES: usize = 16 * 1024 * 1024;
const REMOTE_CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const REMOTE_COMMAND_TIMEOUT: Duration = Duration::from_secs(15);
const REMOTE_TOKEN_ENV: &str = "RPI_SERVER_TOKEN";

/// Resolve the connect token with the pinned upstream precedence: an explicit
/// panel value wins, then a trimmed non-empty environment value.
fn resolve_remote_token(field: &str, env_token: Option<&str>) -> Zeroizing<String> {
    if !field.trim().is_empty() {
        return Zeroizing::new(field.to_owned());
    }
    Zeroizing::new(env_token.unwrap_or_default().trim().to_owned())
}

enum WorkerCommand {
    Driver(DriverCommand),
    Disconnect,
}

enum PanelEvent {
    Connected,
    ConnectFailed,
    Driver(DriverEvent),
    CommandFailed,
    Disconnected,
    Ended,
}

#[derive(Clone)]
struct PanelEventSink {
    sender: mpsc::Sender<PanelEvent>,
    context: egui::Context,
}

impl PanelEventSink {
    fn send(&self, event: PanelEvent) -> Result<(), mpsc::SendError<PanelEvent>> {
        let result = self.sender.send(event);
        self.context.request_repaint();
        result
    }
}

struct RemoteAssistantBlock {
    content: RemoteContentBlock,
    markdown: MarkdownMessage,
}

enum RemoteContentBlock {
    Text,
    Thinking,
    Image {
        bytes: usize,
        data: Option<Arc<[u8]>>,
    },
}

enum TranscriptEntry {
    User(String),
    Assistant {
        blocks: Vec<RemoteAssistantBlock>,
        streaming: bool,
    },
    Tool {
        id: String,
        name: String,
        args: String,
        result: Option<String>,
        is_error: bool,
        active: bool,
    },
    Notice(String),
}

struct RemoteDialogDraft {
    request_id: String,
    title: String,
    context: Option<String>,
    kind: String,
    options: Vec<(String, Option<String>)>,
    allow_multiple: bool,
    allow_freeform: bool,
    selected: BTreeSet<String>,
    answer: String,
}

impl RemoteDialogDraft {
    fn from_request(request: app_agent::extensions::UiDialogRequest) -> Self {
        let ui = request.ui;
        let nested = ui
            .get("questions")
            .and_then(Value::as_array)
            .and_then(|items| items.first())
            .filter(|value| value.is_object());
        let source = nested.unwrap_or(&ui);
        let text_field = |keys: &[&str]| {
            keys.iter()
                .find_map(|key| source.get(*key).and_then(Value::as_str))
                .or_else(|| {
                    keys.iter()
                        .find_map(|key| ui.get(*key).and_then(Value::as_str))
                })
                .map(bounded_dialog_text)
        };
        let kind = ui
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("selector")
            .to_owned();
        let options_source = source
            .get("options")
            .or_else(|| ui.get("options"))
            .and_then(Value::as_array);
        let options = options_source
            .into_iter()
            .flatten()
            .take(100)
            .filter_map(|item| {
                if let Some(value) = item.as_str() {
                    return Some((bounded_dialog_text(value), None));
                }
                let title = ["title", "label", "text", "value", "name"]
                    .iter()
                    .find_map(|key| item.get(*key).and_then(Value::as_str))?;
                let description = item
                    .get("description")
                    .and_then(Value::as_str)
                    .map(bounded_dialog_text);
                Some((bounded_dialog_text(title), description))
            })
            .collect::<Vec<_>>();
        let options = if kind == "confirm" && options.is_empty() {
            vec![("Yes".to_owned(), None), ("No".to_owned(), None)]
        } else {
            options
        };
        let bool_field = |keys: &[&str]| {
            keys.iter()
                .find_map(|key| source.get(*key).and_then(Value::as_bool))
                .or_else(|| {
                    keys.iter()
                        .find_map(|key| ui.get(*key).and_then(Value::as_bool))
                })
        };
        Self {
            request_id: request.request_id,
            title: text_field(&["question", "summary", "title"]).unwrap_or_default(),
            context: text_field(&["context", "message"]),
            kind,
            allow_multiple: bool_field(&["allowMultiple", "allow_multiple", "multiple"])
                .unwrap_or(false),
            allow_freeform: bool_field(&["allowFreeform", "allow_freeform", "allow_custom"])
                .unwrap_or(options.is_empty()),
            options,
            selected: BTreeSet::new(),
            answer: String::new(),
        }
    }

    fn response(&self) -> Value {
        let values = if self.kind == "input" || self.allow_freeform && self.selected.is_empty() {
            vec![self.answer.trim().to_owned()]
        } else {
            self.selected.iter().cloned().collect()
        };
        json!({ "values": values })
    }
}

#[derive(Default)]
pub(crate) struct AgentRemotePanel {
    address: String,
    token: String,
    connecting: bool,
    connected: bool,
    disconnecting: bool,
    prompt_pending: bool,
    command_sender: Option<async_mpsc::UnboundedSender<WorkerCommand>>,
    pending: Option<Receiver<PanelEvent>>,
    transcript: Vec<TranscriptEntry>,
    image_preview_cache: ImagePreviewCache,
    input: String,
    model_id: String,
    thinking_level: String,
    active_tools: String,
    status: DriverStatus,
    dialog: Option<RemoteDialogDraft>,
    notice_key: Option<&'static str>,
    markdown_theme: Option<ThemeMode>,
}

impl AgentRemotePanel {
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, theme: ThemeMode, language: Language) {
        self.poll(ui.ctx());
        if self.markdown_theme != Some(theme) {
            super::agent_markdown_view::apply_material_theme(theme);
            self.markdown_theme = Some(theme);
        }
        ui.heading(language::text(language, "agent_remote_title"));
        ui.label(language::text(language, "agent_remote_description"));
        ui.colored_label(
            app_material::warning(),
            language::text(language, "agent_remote_plaintext_notice"),
        );
        ui.add_space(8.0);

        if !self.connected && !self.connecting {
            ui.horizontal(|ui| {
                ui.label(language::text(language, "agent_remote_address"));
                ui.add(
                    egui::TextEdit::singleline(&mut self.address)
                        .hint_text("127.0.0.1:9899")
                        .char_limit(1024)
                        .desired_width(240.0),
                );
            });
            ui.horizontal(|ui| {
                ui.label(language::text(language, "agent_remote_token"));
                ui.add(
                    egui::TextEdit::singleline(&mut self.token)
                        .id(egui::Id::new("agent_remote_token"))
                        .password(true)
                        .char_limit(4096)
                        .desired_width(240.0),
                );
            });
            ui.weak(language::text(language, "agent_remote_token_env_hint"));
            if ui
                .add_enabled(
                    !self.address.trim().is_empty(),
                    egui::Button::new(language::text(language, "agent_remote_connect")),
                )
                .clicked()
            {
                self.notice_key = None;
                self.connect(ui.ctx());
            }
        } else if self.connecting {
            ui.horizontal(|ui| {
                ui.spinner();
                if self.disconnecting {
                    ui.label(language::text(language, "agent_remote_disconnecting"));
                } else {
                    ui.label(language::text(language, "agent_remote_connecting"));
                    if ui
                        .button(language::text(language, "agent_remote_cancel"))
                        .clicked()
                    {
                        self.disconnect(ui.ctx());
                    }
                }
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!(
                    "{}: {}",
                    language::text(language, "agent_remote_connected"),
                    self.address
                ));
                if !self.status.ready {
                    ui.spinner();
                    ui.weak(language::text(language, "agent_remote_session_starting"));
                }
                if let Some((attempt, max_retries, delay_ms)) = self.status.retry {
                    ui.weak(
                        language::text(language, "agent_remote_retry_status")
                            .replace("{attempt}", &attempt.to_string())
                            .replace("{max}", &max_retries.to_string())
                            .replace("{delay}", &delay_ms.to_string()),
                    );
                }
                if let Some(model) = self.status.model.as_deref() {
                    ui.weak(format!(
                        "{}: {model}",
                        language::text(language, "agent_remote_model")
                    ));
                }
                if let Some(thinking) = self.status.thinking.as_deref() {
                    ui.weak(format!(
                        "{}: {thinking}",
                        language::text(language, "agent_remote_thinking")
                    ));
                }
                if ui
                    .button(language::text(language, "agent_remote_disconnect"))
                    .clicked()
                {
                    self.disconnect(ui.ctx());
                }
            });
            self.show_transcript(ui, theme, language);
            if self.disconnecting {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(language::text(language, "agent_remote_disconnecting"));
                });
            } else {
                if !self.status.streaming {
                    self.show_controls(ui, language);
                }
                self.show_dialog(ui, theme, language);
                self.show_composer(ui, language);
            }
        }

        if let Some(key) = self.notice_key {
            ui.add_space(6.0);
            ui.colored_label(app_material::warning(), language::text(language, key));
        }
        if self.connecting || self.pending.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
    }

    pub(crate) fn clear_secret(&mut self, context: &egui::Context) {
        self.token.zeroize();
        context.data_mut(|data| {
            data.remove::<egui::text_edit::TextEditState>(egui::Id::new("agent_remote_token"));
        });
    }

    fn connect(&mut self, context: &egui::Context) {
        let address = self.address.trim().to_owned();
        let token = {
            let env_token = std::env::var(REMOTE_TOKEN_ENV).ok().map(Zeroizing::new);
            resolve_remote_token(&self.token, env_token.as_ref().map(|value| value.as_str()))
        };
        let (event_sender, event_receiver) = mpsc::channel();
        let event_sink = PanelEventSink {
            sender: event_sender,
            context: context.clone(),
        };
        let (command_sender, command_receiver) = async_mpsc::unbounded_channel();
        self.pending = Some(event_receiver);
        self.command_sender = Some(command_sender);
        self.connecting = true;
        self.connected = false;
        self.disconnecting = false;
        self.prompt_pending = false;
        self.status = DriverStatus::default();
        self.model_id.clear();
        self.thinking_level.clear();
        self.active_tools.clear();
        self.dialog = None;
        self.transcript.clear();
        self.notice_key = None;
        let spawned = std::thread::Builder::new()
            .name("pi-rust-remote-agent".to_owned())
            .spawn(move || {
                let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    let _ = event_sink.send(PanelEvent::ConnectFailed);
                    return;
                };
                runtime.block_on(run_remote_worker(
                    address,
                    token,
                    command_receiver,
                    event_sink,
                ));
            });
        if spawned.is_err() {
            self.connecting = false;
            self.pending = None;
            self.command_sender = None;
            self.notice_key = Some("agent_remote_connect_error");
        }
    }

    pub(crate) fn disconnect(&mut self, context: &egui::Context) {
        if let Some(sender) = &self.command_sender {
            if !self.disconnecting {
                let _ = sender.send(WorkerCommand::Disconnect);
                self.disconnecting = true;
            }
        } else {
            self.connecting = false;
            self.connected = false;
        }
        self.clear_secret(context);
        self.dialog = None;
    }

    fn send(&mut self, command: DriverCommand) {
        if self
            .command_sender
            .as_ref()
            .is_none_or(|sender| sender.send(WorkerCommand::Driver(command)).is_err())
        {
            self.notice_key = Some("agent_remote_command_error");
        }
    }

    pub(crate) fn poll(&mut self, context: &egui::Context) {
        let mut events = Vec::new();
        let mut receiver_closed = false;
        if let Some(receiver) = &self.pending {
            loop {
                match receiver.try_recv() {
                    Ok(event) => events.push(event),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        receiver_closed = true;
                        break;
                    }
                }
            }
        }
        for event in events {
            match event {
                PanelEvent::Connected => {
                    self.connecting = false;
                    self.connected = true;
                    self.disconnecting = false;
                    self.clear_secret(context);
                    self.notice_key = None;
                }
                PanelEvent::ConnectFailed => {
                    self.connecting = false;
                    self.connected = false;
                    self.command_sender = None;
                    self.pending = None;
                    self.notice_key = Some("agent_remote_connect_error");
                }
                PanelEvent::Driver(event) => self.apply_driver_event(event),
                PanelEvent::CommandFailed => {
                    self.prompt_pending = false;
                    self.notice_key = Some("agent_remote_command_error");
                }
                PanelEvent::Disconnected => {
                    self.connecting = false;
                    self.connected = false;
                    self.disconnecting = false;
                    self.command_sender = None;
                    self.pending = None;
                    self.dialog = None;
                    self.prompt_pending = false;
                    self.status = DriverStatus::default();
                    self.clear_secret(context);
                }
                PanelEvent::Ended => {
                    self.connecting = false;
                    self.connected = false;
                    self.disconnecting = false;
                    self.command_sender = None;
                    self.pending = None;
                    self.dialog = None;
                    self.prompt_pending = false;
                    self.status = DriverStatus::default();
                    self.clear_secret(context);
                    self.notice_key = Some("agent_remote_ended");
                }
            }
        }
        if receiver_closed && self.pending.is_some() {
            self.connecting = false;
            self.connected = false;
            self.disconnecting = false;
            self.command_sender = None;
            self.pending = None;
            self.dialog = None;
            self.clear_secret(context);
            self.notice_key = Some("agent_remote_ended");
        }
    }

    fn apply_driver_event(&mut self, event: DriverEvent) {
        match event {
            DriverEvent::Status(status) => {
                self.prompt_pending = false;
                let mut status = status;
                status.model = status.model.take().map(|model| bounded_label(&model));
                status.thinking = status.thinking.take().map(|level| bounded_label(&level));
                status.active_tools = status
                    .active_tools
                    .into_iter()
                    .take(128)
                    .map(|tool| bounded_label(&tool))
                    .collect();
                let model_changed = status.model != self.status.model;
                let thinking_changed = status.thinking != self.status.thinking;
                let tools_changed = status.active_tools != self.status.active_tools;
                if model_changed {
                    self.model_id = status.model.clone().unwrap_or_default();
                }
                if thinking_changed {
                    self.thinking_level = status.thinking.clone().unwrap_or_default();
                }
                if tools_changed {
                    self.active_tools = status.active_tools.join(", ");
                }
                self.status = status;
            }
            DriverEvent::Notice(_) => {
                self.notice_key = Some("agent_remote_command_error");
            }
            DriverEvent::UiDialog(request) => {
                self.dialog = Some(RemoteDialogDraft::from_request(request));
            }
            DriverEvent::UiDialogClosed(request_id) => {
                if self
                    .dialog
                    .as_ref()
                    .is_some_and(|dialog| dialog.request_id == request_id)
                {
                    self.dialog = None;
                }
            }
            DriverEvent::Ui(event) => self.apply_transcript_event(event),
            DriverEvent::Ended => {
                self.notice_key = Some("agent_remote_ended");
                self.connected = false;
                self.command_sender = None;
                self.pending = None;
                self.prompt_pending = false;
                self.status = DriverStatus::default();
            }
        }
    }

    fn apply_transcript_event(&mut self, event: app_agent::cli::transcript_view::UiEvent) {
        use app_agent::cli::transcript_view::UiEvent;
        match event {
            UiEvent::AgentStart => {}
            UiEvent::AgentEnd => {
                if let Some(TranscriptEntry::Assistant { streaming, .. }) =
                    self.transcript.iter_mut().rev().find(|entry| {
                        matches!(
                            entry,
                            TranscriptEntry::Assistant {
                                streaming: true,
                                ..
                            }
                        )
                    })
                {
                    *streaming = false;
                }
            }
            UiEvent::Retry {
                attempt,
                max_retries,
                delay_ms,
                error: _,
            } => self.push_notice(&format!("retry {attempt}/{max_retries} in {delay_ms}ms")),
            UiEvent::AssistantStart { blocks } => {
                self.push_entry(TranscriptEntry::Assistant {
                    blocks: convert_blocks(blocks, false, 0),
                    streaming: true,
                });
            }
            UiEvent::AssistantUpdate { blocks, .. } => {
                let blocks = convert_blocks(blocks, false, 0);
                if let Some(TranscriptEntry::Assistant {
                    blocks: current,
                    streaming,
                }) = self.transcript.iter_mut().rev().find(|entry| {
                    matches!(
                        entry,
                        TranscriptEntry::Assistant {
                            streaming: true,
                            ..
                        }
                    )
                }) {
                    replace_blocks(current, blocks);
                    *streaming = true;
                } else {
                    self.push_entry(TranscriptEntry::Assistant {
                        blocks,
                        streaming: true,
                    });
                }
            }
            UiEvent::AssistantEnd { blocks } => {
                let streaming_index = self.transcript.iter().rposition(|entry| {
                    matches!(
                        entry,
                        TranscriptEntry::Assistant {
                            streaming: true,
                            ..
                        }
                    )
                });
                let retained_bytes =
                    transcript_image_preview_bytes(&self.transcript, streaming_index);
                let budget = REMOTE_IMAGE_PREVIEW_TOTAL_BYTES.saturating_sub(retained_bytes);
                let blocks = convert_blocks(blocks, true, budget);
                if let Some(TranscriptEntry::Assistant {
                    blocks: current,
                    streaming,
                }) = streaming_index.and_then(|index| self.transcript.get_mut(index))
                {
                    replace_blocks(current, blocks);
                    *streaming = false;
                } else {
                    self.push_entry(TranscriptEntry::Assistant {
                        blocks,
                        streaming: false,
                    });
                }
            }
            UiEvent::SavedAssistant { blocks } => {
                let retained_bytes = transcript_image_preview_bytes(&self.transcript, None);
                let budget = REMOTE_IMAGE_PREVIEW_TOTAL_BYTES.saturating_sub(retained_bytes);
                self.push_entry(TranscriptEntry::Assistant {
                    blocks: convert_blocks(blocks, true, budget),
                    streaming: false,
                });
            }
            UiEvent::ToolStart { id, name, args } => {
                self.upsert_tool(id, name, args, None, false, true);
            }
            UiEvent::ToolUpdate {
                id,
                name,
                args,
                result,
            } => self.upsert_tool(id, name, args, Some(result), false, true),
            UiEvent::ToolEnd {
                id,
                name,
                result,
                is_error,
            } => self.upsert_tool(id, name, Value::Null, Some(result), is_error, false),
        }
    }

    fn upsert_tool(
        &mut self,
        id: String,
        name: String,
        args: Value,
        result: Option<Value>,
        is_error: bool,
        active: bool,
    ) {
        let id = bounded_label(&id);
        let name = bounded_label(&name);
        let args = bounded_json(&args);
        let result = result.as_ref().map(bounded_json);
        if let Some(TranscriptEntry::Tool {
            name: existing_name,
            args: existing_args,
            result: existing_result,
            is_error: existing_error,
            active: existing_active,
            ..
        }) = self.transcript.iter_mut().find(|entry| {
            matches!(entry, TranscriptEntry::Tool { id: existing_id, .. } if *existing_id == id)
        }) {
            if !name.trim().is_empty() {
                *existing_name = bounded_text(&name);
            }
            if args != "null" {
                *existing_args = args;
            }
            if result.is_some() {
                *existing_result = result;
            }
            *existing_error = is_error;
            *existing_active = active;
            return;
        }
        self.push_entry(TranscriptEntry::Tool {
            id,
            name: bounded_text(&name),
            args,
            result,
            is_error,
            active,
        });
    }

    fn push_notice(&mut self, text: &str) {
        self.push_entry(TranscriptEntry::Notice(bounded_text(text)));
    }

    fn push_entry(&mut self, entry: TranscriptEntry) {
        if self.transcript.len() >= REMOTE_TRANSCRIPT_LIMIT {
            self.transcript.remove(0);
        }
        self.transcript.push(entry);
    }

    fn show_controls(&mut self, ui: &mut egui::Ui, language: Language) {
        egui::CollapsingHeader::new(language::text(language, "agent_remote_controls"))
            .default_open(false)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(language::text(language, "agent_remote_model"));
                    ui.text_edit_singleline(&mut self.model_id);
                    if ui
                        .button(language::text(language, "agent_remote_apply_model"))
                        .clicked()
                    {
                        let model = self.model_id.trim();
                        if !model.is_empty() {
                            self.send(DriverCommand::SetModel(model.to_owned()));
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(language::text(language, "agent_remote_thinking"));
                    egui::ComboBox::from_id_salt("agent_remote_thinking_level")
                        .selected_text(&self.thinking_level)
                        .show_ui(ui, |ui| {
                            for level in ["off", "minimal", "low", "medium", "high", "xhigh", "max"]
                            {
                                ui.selectable_value(
                                    &mut self.thinking_level,
                                    level.to_owned(),
                                    level,
                                );
                            }
                        });
                    if ui
                        .button(language::text(language, "agent_remote_apply_thinking"))
                        .clicked()
                    {
                        self.send(DriverCommand::SetThinkingLevel(self.thinking_level.clone()));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(language::text(language, "agent_remote_tools"));
                    ui.text_edit_singleline(&mut self.active_tools);
                    if ui
                        .button(language::text(language, "agent_remote_apply_tools"))
                        .clicked()
                    {
                        let tools = self
                            .active_tools
                            .split(',')
                            .map(str::trim)
                            .filter(|tool| !tool.is_empty())
                            .map(str::to_owned)
                            .collect();
                        self.send(DriverCommand::SetActiveTools(tools));
                    }
                });
                ui.weak(language::text(language, "agent_remote_tools_hint"));
            });
    }

    fn show_dialog(&mut self, ui: &mut egui::Ui, theme: ThemeMode, language: Language) {
        let Some(dialog) = self.dialog.as_mut() else {
            return;
        };
        let mut response_action = None;
        super::material_card(ui, theme, |ui| {
            ui.strong(if dialog.title.is_empty() {
                language::text(language, "agent_remote_dialog")
            } else {
                dialog.title.as_str()
            });
            if let Some(context) = &dialog.context {
                ui.label(context);
            }
            let multiple = dialog.allow_multiple && dialog.kind != "confirm";
            for (value, description) in &dialog.options {
                let selected = dialog.selected.contains(value);
                let (response, checked) = if multiple {
                    let mut selected = selected;
                    let response = ui.checkbox(&mut selected, value);
                    (response, Some(selected))
                } else {
                    (ui.selectable_label(selected, value), None)
                };
                let response = if let Some(description) = description {
                    response.on_hover_text(description)
                } else {
                    response
                };
                if response.clicked() {
                    if let Some(checked) = checked {
                        if checked {
                            dialog.selected.insert(value.clone());
                        } else {
                            dialog.selected.remove(value);
                        }
                    } else if !multiple {
                        dialog.selected.clear();
                        dialog.selected.insert(value.clone());
                    }
                }
            }
            if dialog.kind == "input" || dialog.allow_freeform {
                if dialog.kind == "editor" {
                    ui.add(
                        egui::TextEdit::multiline(&mut dialog.answer)
                            .desired_rows(5)
                            .char_limit(4096)
                            .hint_text(language::text(language, "agent_remote_answer_hint")),
                    );
                } else {
                    ui.add(
                        egui::TextEdit::singleline(&mut dialog.answer)
                            .char_limit(4096)
                            .hint_text(language::text(language, "agent_remote_answer_hint")),
                    );
                }
            }
            ui.horizontal(|ui| {
                let can_submit = if dialog.kind == "input"
                    || dialog.allow_freeform && dialog.selected.is_empty()
                {
                    !dialog.answer.trim().is_empty()
                } else {
                    !dialog.selected.is_empty()
                };
                if ui
                    .add_enabled(
                        can_submit,
                        egui::Button::new(language::text(language, "agent_remote_submit")),
                    )
                    .clicked()
                {
                    let request_id = dialog.request_id.clone();
                    let answer = dialog.response();
                    response_action = Some((request_id, Some(answer)));
                }
                if ui
                    .button(language::text(language, "agent_remote_cancel"))
                    .clicked()
                {
                    response_action = Some((dialog.request_id.clone(), None));
                }
            });
        });
        if let Some((request_id, answer)) = response_action {
            self.send(DriverCommand::UiDialogResponse { request_id, answer });
            self.dialog = None;
        }
    }

    fn show_transcript(&mut self, ui: &mut egui::Ui, theme: ThemeMode, language: Language) {
        ui.add_space(8.0);
        let transcript = &mut self.transcript;
        let image_preview_cache = &mut self.image_preview_cache;
        egui::ScrollArea::vertical()
            .id_salt("agent_remote_transcript")
            .max_height(480.0)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                if transcript.is_empty() {
                    ui.weak(language::text(language, "agent_remote_empty"));
                }
                for entry in transcript {
                    super::material_card(ui, theme, |ui| match entry {
                        TranscriptEntry::User(text) => {
                            ui.strong(language::text(language, "agent_chat_user"));
                            ui.label(text.as_str());
                        }
                        TranscriptEntry::Assistant { blocks, streaming } => {
                            if !*streaming {
                                for block in blocks.iter_mut() {
                                    block.markdown.scan_links_if_needed();
                                }
                            }
                            ui.horizontal(|ui| {
                                ui.strong(language::text(language, "agent_chat_assistant"));
                                if *streaming {
                                    ui.spinner();
                                }
                            });
                            for block in blocks {
                                match &block.content {
                                    RemoteContentBlock::Text => block.markdown.show(ui, language),
                                    RemoteContentBlock::Thinking => {
                                        ui.collapsing(
                                            language::text(language, "agent_remote_reasoning"),
                                            |ui| block.markdown.show(ui, language),
                                        );
                                    }
                                    RemoteContentBlock::Image { bytes, data } => {
                                        ui.weak(
                                            language::text(language, "agent_remote_image")
                                                .replace("{bytes}", &bytes.to_string()),
                                        );
                                        if !*streaming {
                                            if let Some(data) = data {
                                                image_preview_cache.show(
                                                    ui,
                                                    ImagePreviewSource::Raw(data),
                                                    language,
                                                );
                                            } else {
                                                ui.weak(language::text(
                                                    language,
                                                    "agent_chat_image_preview_unavailable",
                                                ));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        TranscriptEntry::Tool {
                            id,
                            name,
                            args,
                            result,
                            is_error,
                            active,
                        } => {
                            ui.horizontal(|ui| {
                                ui.strong(format!("{name} · {id}"));
                                if *active {
                                    ui.spinner();
                                } else if *is_error {
                                    ui.colored_label(
                                        app_material::warning(),
                                        language::text(language, "agent_remote_error"),
                                    );
                                }
                            });
                            if !args.is_empty() && args != "null" {
                                ui.collapsing(
                                    language::text(language, "agent_remote_arguments"),
                                    |ui| {
                                        ui.monospace(args);
                                    },
                                );
                            }
                            if let Some(result) = result {
                                ui.collapsing(
                                    language::text(language, "agent_remote_result"),
                                    |ui| {
                                        ui.monospace(result);
                                    },
                                );
                            }
                        }
                        TranscriptEntry::Notice(text) => {
                            ui.weak(
                                RichText::new(text.as_str())
                                    .color(app_material::palette(theme).text_secondary),
                            );
                        }
                    });
                    ui.add_space(6.0);
                }
            });
    }

    fn show_composer(&mut self, ui: &mut egui::Ui, language: Language) {
        ui.add(
            egui::TextEdit::multiline(&mut self.input)
                .desired_rows(3)
                .char_limit(REMOTE_TEXT_LIMIT)
                .hint_text(language::text(language, "agent_chat_input_hint")),
        );
        ui.horizontal(|ui| {
            let can_send = self.status.ready
                && !self.status.streaming
                && !self.prompt_pending
                && !self.input.trim().is_empty();
            if ui
                .add_enabled(
                    can_send,
                    egui::Button::new(language::text(language, "agent_chat_send")),
                )
                .clicked()
            {
                let prompt = self.input.trim().to_owned();
                self.input.clear();
                self.prompt_pending = true;
                self.push_entry(TranscriptEntry::User(bounded_text(&prompt)));
                self.send(DriverCommand::Prompt(prompt));
            }
            if ui
                .add_enabled(
                    self.status.streaming,
                    egui::Button::new(language::text(language, "agent_chat_cancel")),
                )
                .clicked()
            {
                self.send(DriverCommand::Abort);
            }
        });
    }
}

impl Drop for AgentRemotePanel {
    fn drop(&mut self) {
        self.token.zeroize();
        if let Some(sender) = &self.command_sender {
            let _ = sender.send(WorkerCommand::Disconnect);
        }
    }
}

async fn run_remote_worker(
    address: String,
    token: Zeroizing<String>,
    mut commands: async_mpsc::UnboundedReceiver<WorkerCommand>,
    events: PanelEventSink,
) {
    let connection = tokio::select! {
        result = tokio::time::timeout(
            REMOTE_CONNECT_TIMEOUT,
            RemoteDriver::connect(&address, Some(token.as_str())),
        ) => result,
        _ = commands.recv() => {
            let _ = events.send(PanelEvent::Disconnected);
            return;
        }
    };
    let driver = match connection {
        Ok(Ok(driver)) => driver,
        _ => {
            let _ = events.send(PanelEvent::ConnectFailed);
            return;
        }
    };
    drop(token);
    let Some(mut driver_events) = driver.events() else {
        let _ = events.send(PanelEvent::ConnectFailed);
        return;
    };
    if events.send(PanelEvent::Connected).is_err() {
        let _ = tokio::time::timeout(Duration::from_secs(3), driver.shutdown()).await;
        return;
    }

    let exit_event = loop {
        tokio::select! {
            event = driver_events.recv() => match event {
                Some(event) => {
                    if matches!(&event, DriverEvent::Ended) {
                        break PanelEvent::Ended;
                    }
                    if events.send(PanelEvent::Driver(event)).is_err() {
                        break PanelEvent::Ended;
                    }
                }
                None => break PanelEvent::Ended,
            },
            command = commands.recv() => match command {
                Some(WorkerCommand::Disconnect) | None => {
                    break PanelEvent::Disconnected;
                }
                Some(WorkerCommand::Driver(command)) => {
                    if !matches!(
                        tokio::time::timeout(REMOTE_COMMAND_TIMEOUT, driver.send(command)).await,
                        Ok(Ok(()))
                    ) {
                        let _ = events.send(PanelEvent::CommandFailed);
                    }
                }
            }
        }
    };
    let _ = tokio::time::timeout(Duration::from_secs(3), driver.shutdown()).await;
    let _ = events.send(exit_event);
}

fn convert_blocks(
    blocks: Vec<AssistantBlock>,
    scan_links: bool,
    mut image_budget: usize,
) -> Vec<RemoteAssistantBlock> {
    let mut remaining = REMOTE_TEXT_LIMIT;
    blocks
        .into_iter()
        .take(REMOTE_ASSISTANT_BLOCK_LIMIT)
        .map(|block| match block {
            AssistantBlock::Text(text) => {
                let text = bounded_text_budget(&text, &mut remaining);
                make_block(RemoteContentBlock::Text, &text, scan_links)
            }
            AssistantBlock::Thinking(text) => {
                let text = bounded_text_budget(&text, &mut remaining);
                make_block(RemoteContentBlock::Thinking, &text, scan_links)
            }
            AssistantBlock::Image(bytes) => {
                let size = bytes.len();
                let data = if size > 0 && size <= MAX_IMAGE_PREVIEW_BYTES && size <= image_budget {
                    image_budget -= size;
                    Some(Arc::<[u8]>::from(bytes))
                } else {
                    None
                };
                make_block(
                    RemoteContentBlock::Image { bytes: size, data },
                    "",
                    scan_links,
                )
            }
        })
        .collect()
}

fn transcript_image_preview_bytes(
    transcript: &[TranscriptEntry],
    excluded_index: Option<usize>,
) -> usize {
    transcript
        .iter()
        .enumerate()
        .filter(|(index, _)| Some(*index) != excluded_index)
        .fold(0usize, |total, (_, entry)| {
            let TranscriptEntry::Assistant { blocks, .. } = entry else {
                return total;
            };
            blocks.iter().fold(total, |total, block| {
                let RemoteContentBlock::Image {
                    data: Some(data), ..
                } = &block.content
                else {
                    return total;
                };
                total.saturating_add(data.len())
            })
        })
}

fn make_block(
    content: RemoteContentBlock,
    markdown_source: &str,
    scan_links: bool,
) -> RemoteAssistantBlock {
    let mut markdown = MarkdownMessage::new();
    markdown.set_content_with_link_scan(&bounded_text(markdown_source), scan_links);
    RemoteAssistantBlock { content, markdown }
}

fn replace_blocks(current: &mut Vec<RemoteAssistantBlock>, next: Vec<RemoteAssistantBlock>) {
    *current = next;
}

fn bounded_text(text: &str) -> String {
    let mut remaining = REMOTE_TEXT_LIMIT;
    bounded_text_budget(text, &mut remaining)
}

fn bounded_dialog_text(text: &str) -> String {
    text.chars().take(4096).collect()
}

fn bounded_label(text: &str) -> String {
    text.chars().take(256).collect()
}

fn bounded_text_budget(text: &str, remaining: &mut usize) -> String {
    let mut chars = text.chars();
    let bounded: String = chars.by_ref().take(*remaining).collect();
    *remaining = (*remaining).saturating_sub(bounded.chars().count());
    if chars.next().is_some() {
        format!("{bounded}…")
    } else {
        bounded
    }
}

fn bounded_json(value: &Value) -> String {
    let text = value.to_string();
    if text.chars().count() <= REMOTE_JSON_LIMIT {
        text
    } else {
        format!(
            "{}…",
            text.chars().take(REMOTE_JSON_LIMIT).collect::<String>()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::resolve_remote_token;

    #[test]
    fn panel_token_takes_precedence_without_trimming() {
        let token = resolve_remote_token("  panel-token  ", Some(" env-token "));
        assert_eq!(token.as_str(), "  panel-token  ");
    }

    #[test]
    fn env_token_is_trimmed_when_panel_is_empty() {
        let token = resolve_remote_token("   ", Some("  env-token \n"));
        assert_eq!(token.as_str(), "env-token");
    }

    #[test]
    fn whitespace_only_env_token_is_absent() {
        let token = resolve_remote_token("", Some(" \t\n "));
        assert!(token.is_empty());

        let token = resolve_remote_token("", None);
        assert!(token.is_empty());
    }
}
