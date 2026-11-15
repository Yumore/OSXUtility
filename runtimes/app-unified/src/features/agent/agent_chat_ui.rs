use crate::language::{self, Language};
use app_agent::{ChatEvent, ChatFailure, ChatMessage, ChatRole};
use app_material::ThemeMode;
use eframe::egui::{self, RichText};
use std::sync::mpsc::TryRecvError;

#[derive(Default)]
pub(crate) struct AgentChatPanel {
    client: Option<app_agent::ChatClient>,
    started: bool,
    ready: bool,
    running: bool,
    compacting: bool,
    branching: bool,
    retry_available: bool,
    model: Option<app_agent::ai::Model>,
    available_models: Vec<app_agent::ai::Model>,
    pending_model: Option<(String, String)>,
    target: app_agent::ChatSessionTarget,
    current_session_id: Option<String>,
    sessions: Vec<app_agent::ChatSessionInfo>,
    messages: Vec<ChatMessage>,
    streaming_index: Option<usize>,
    input: String,
    branch_label: String,
    error: Option<ChatFailure>,
    usage: Option<app_agent::ChatUsage>,
}

impl AgentChatPanel {
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, theme: ThemeMode, language: Language) {
        self.ensure_started();
        self.poll();

        ui.heading(language::text(language, "agent_chat_title"));
        ui.label(language::text(language, "agent_chat_description"));
        ui.horizontal(|ui| {
            if !self.running
                && !self.compacting
                && !self.branching
                && self.pending_model.is_none()
                && self.client.is_some()
            {
                if ui
                    .button(language::text(language, "agent_chat_reconnect"))
                    .clicked()
                {
                    self.stop_client();
                    self.started = false;
                    self.ready = false;
                    self.model = None;
                    self.available_models.clear();
                    self.pending_model = None;
                    self.error = None;
                    self.ensure_started();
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
            self.show_model_selector(ui, language);
            ui.horizontal(|ui| {
                let has_turn = self
                    .messages
                    .iter()
                    .any(|message| message.role == ChatRole::User);
                let can_manage_turn = !self.running
                    && !self.compacting
                    && !self.branching
                    && self.pending_model.is_none();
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
            });
            let has_turn = self
                .messages
                .iter()
                .any(|message| message.role == ChatRole::User);
            let mut create_branch = false;
            ui.add_enabled_ui(
                has_turn
                    && !self.running
                    && !self.compacting
                    && !self.branching
                    && self.pending_model.is_none(),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.branch_label)
                                .desired_width(180.0)
                                .hint_text(language::text(language, "agent_chat_fork_label")),
                        );
                        if ui
                            .button(language::text(language, "agent_chat_fork"))
                            .on_hover_text(language::text(language, "agent_chat_fork_hint"))
                            .clicked()
                        {
                            create_branch = true;
                        }
                    });
                },
            );
            if create_branch {
                self.fork_branch();
            }
            if self.branching {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak(language::text(language, "agent_chat_forking"));
                });
            }
            if let Some(usage) = &self.usage {
                ui.small(
                    language::text(language, "agent_chat_usage")
                        .replace("{messages}", &usage.message_count.to_string())
                        .replace("{tokens}", &usage.total_tokens.to_string())
                        .replace("{cost}", &format!("{:.4}", usage.cost_total)),
                );
            }
            let transcript_height = (ui.available_height() - 164.0).max(160.0);
            egui::ScrollArea::vertical()
                .id_salt("agent_chat_transcript")
                .max_height(transcript_height)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    if self.messages.is_empty() {
                        ui.weak(language::text(language, "agent_chat_empty"));
                    }
                    for message in &self.messages {
                        super::material_card(ui, theme, |ui| {
                            let role_key = match message.role {
                                ChatRole::User => "agent_chat_user",
                                ChatRole::Assistant => "agent_chat_assistant",
                            };
                            ui.label(RichText::new(language::text(language, role_key)).strong());
                            ui.add_space(4.0);
                            ui.label(&message.text);
                        });
                        ui.add_space(8.0);
                    }
                });

            ui.add(
                egui::TextEdit::multiline(&mut self.input)
                    .desired_rows(3)
                    .hint_text(language::text(language, "agent_chat_input_hint")),
            );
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
                } else {
                    let can_send = !self.input.trim().is_empty()
                        && !self.compacting
                        && !self.branching
                        && self.pending_model.is_none();
                    if ui
                        .add_enabled(
                            can_send,
                            egui::Button::new(language::text(language, "agent_chat_send")),
                        )
                        .clicked()
                    {
                        self.send();
                    }
                }
            });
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
        if self.running || self.compacting || self.branching {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    fn ensure_started(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        match app_agent::start_chat(self.target.clone()) {
            Ok(client) => self.client = Some(client),
            Err(error) => self.error = Some(error),
        }
    }

    fn poll(&mut self) {
        let Some(client) = &self.client else {
            return;
        };
        loop {
            match client.try_recv() {
                Ok(ChatEvent::Ready {
                    history,
                    model,
                    models,
                    session_id,
                    sessions,
                    usage,
                }) => {
                    self.retry_available =
                        history.iter().any(|message| message.role == ChatRole::User);
                    self.messages = history;
                    self.model = Some(model);
                    self.available_models = models;
                    self.pending_model = None;
                    self.branching = false;
                    self.target = app_agent::ChatSessionTarget::Resume(session_id.clone());
                    self.current_session_id = Some(session_id);
                    self.sessions = sessions;
                    self.usage = usage;
                    self.ready = true;
                    self.error = None;
                }
                Ok(ChatEvent::ModelChanged(model)) => {
                    self.model = Some(model);
                    self.pending_model = None;
                    self.error = None;
                }
                Ok(ChatEvent::Usage(usage)) => {
                    self.usage = Some(usage);
                }
                Ok(ChatEvent::Compacted {
                    history,
                    sessions,
                    usage,
                }) => {
                    self.messages = history;
                    self.sessions = sessions;
                    if usage.is_some() {
                        self.usage = usage;
                    }
                    self.retry_available = self
                        .messages
                        .iter()
                        .any(|message| message.role == ChatRole::User);
                    self.compacting = false;
                    self.error = None;
                }
                Ok(ChatEvent::Forked { history, usage }) => {
                    if let Some(history) = history {
                        self.messages = history;
                    }
                    if usage.is_some() {
                        self.usage = usage;
                    }
                    self.retry_available = self
                        .messages
                        .iter()
                        .any(|message| message.role == ChatRole::User);
                    self.branching = false;
                    self.branch_label.clear();
                    self.error = None;
                }
                Ok(ChatEvent::Streaming(text)) => {
                    if let Some(index) = self.streaming_index {
                        if let Some(message) = self.messages.get_mut(index) {
                            message.text = text;
                        }
                    }
                }
                Ok(ChatEvent::Finished {
                    final_text,
                    failed,
                    history,
                }) => {
                    if let Some(history) = history {
                        self.messages = history;
                    } else if let (Some(index), Some(text)) = (self.streaming_index, final_text) {
                        if let Some(message) = self.messages.get_mut(index) {
                            message.text = text;
                        }
                    }
                    self.running = false;
                    self.streaming_index = None;
                    self.retry_available = self
                        .messages
                        .iter()
                        .any(|message| message.role == ChatRole::User);
                    if failed {
                        self.error = Some(ChatFailure::Request);
                    }
                }
                Ok(ChatEvent::Failed(error)) => {
                    self.running = false;
                    if error == ChatFailure::Compact {
                        self.compacting = false;
                    }
                    if error == ChatFailure::Fork {
                        self.branching = false;
                    }
                    if error == ChatFailure::Request {
                        if let Some(index) = self.streaming_index {
                            if self
                                .messages
                                .get(index)
                                .is_some_and(|message| message.text.is_empty())
                            {
                                self.messages.remove(index);
                            }
                        }
                        self.retry_available = self
                            .messages
                            .iter()
                            .any(|message| message.role == ChatRole::User);
                    }
                    self.error = Some(error);
                    if error == ChatFailure::Model {
                        self.pending_model = None;
                    }
                    self.streaming_index = None;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.running = false;
                    self.compacting = false;
                    self.branching = false;
                    self.ready = false;
                    self.error = Some(ChatFailure::Runtime);
                    break;
                }
            }
        }
    }

    fn send(&mut self) {
        let prompt = self.input.trim().to_owned();
        if prompt.is_empty() {
            return;
        }
        let sent = self
            .client
            .as_ref()
            .is_some_and(|client| client.send_prompt(prompt.clone()));
        if sent {
            self.messages.push(ChatMessage {
                role: ChatRole::User,
                text: prompt,
            });
            self.messages.push(ChatMessage {
                role: ChatRole::Assistant,
                text: String::new(),
            });
            self.streaming_index = Some(self.messages.len() - 1);
            self.input.clear();
            self.running = true;
            self.retry_available = false;
            self.error = None;
        } else {
            self.error = Some(ChatFailure::Runtime);
        }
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
            });
            self.streaming_index = Some(self.messages.len() - 1);
            self.running = true;
            self.retry_available = false;
            self.error = None;
        } else {
            self.error = Some(ChatFailure::Runtime);
        }
    }

    fn fork_branch(&mut self) {
        let label = self.branch_label.trim();
        let label = (!label.is_empty()).then(|| label.to_owned());
        if self
            .client
            .as_ref()
            .is_some_and(|client| client.fork(label))
        {
            self.branching = true;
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
        ui.horizontal(|ui| {
            ui.label(language::text(language, "agent_chat_model"));
            ui.add_enabled_ui(
                !self.running
                    && !self.compacting
                    && !self.branching
                    && self.pending_model.is_none(),
                |ui| {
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
                            for model in &self.available_models {
                                ui.selectable_value(
                                    &mut selected,
                                    Some(model_key(model)),
                                    model_label(model),
                                );
                            }
                        });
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
                    self.pending_model = selected;
                    self.error = None;
                } else {
                    self.error = Some(ChatFailure::Runtime);
                }
            }
        }
    }

    fn show_session_selector(&mut self, ui: &mut egui::Ui, language: Language) {
        let current = self.current_session_id.clone();
        let mut selected = current.clone();
        let mut create_new = false;
        ui.add_enabled_ui(
            !self.running && !self.compacting && !self.branching && self.pending_model.is_none(),
            |ui| {
                ui.horizontal(|ui| {
                    ui.label(language::text(language, "agent_chat_session"));
                    egui::ComboBox::from_id_salt("agent_chat_session_selector")
                        .selected_text(current.as_deref().map(short_session_label).unwrap_or_else(
                            || language::text(language, "agent_chat_session_unknown").to_owned(),
                        ))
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
                });
            },
        );
        if create_new {
            self.switch_session(app_agent::ChatSessionTarget::New);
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
        self.branching = false;
        self.retry_available = false;
        self.model = None;
        self.available_models.clear();
        self.pending_model = None;
        self.current_session_id = None;
        self.messages.clear();
        self.streaming_index = None;
        self.input.clear();
        self.branch_label.clear();
        self.usage = None;
        self.error = None;
        self.target = target;
        self.ensure_started();
    }

    fn stop_client(&mut self) {
        if let Some(client) = self.client.take() {
            client.shutdown();
        }
    }
}

fn model_key(model: &app_agent::ai::Model) -> (String, String) {
    (model.provider.clone(), model.id.clone())
}

fn model_label(model: &app_agent::ai::Model) -> String {
    format!("{} · {}/{}", model.name, model.provider, model.id)
}

fn short_session_label(id: &str) -> String {
    id.chars().take(12).collect()
}

fn failure_key(failure: ChatFailure) -> &'static str {
    match failure {
        ChatFailure::Configuration => "agent_chat_configuration_error",
        ChatFailure::Request => "agent_chat_request_error",
        ChatFailure::Model => "agent_chat_model_error",
        ChatFailure::Compact => "agent_chat_compact_error",
        ChatFailure::Fork => "agent_chat_fork_error",
        ChatFailure::Startup | ChatFailure::Runtime => "agent_chat_start_error",
    }
}
