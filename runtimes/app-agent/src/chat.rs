//! Product chat adapter over pi-rust's persisted AgentSession and event stream.
//!
//! The first UI integration deliberately disables tools, extensions, project
//! context, skills, and templates. A later tool integration can add explicit
//! per-operation approvals without changing this transport boundary.

use crate::{agent, ai, cli};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use tokio::sync::mpsc as async_mpsc;
use tokio::task::JoinHandle;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatRole {
    User,
    Assistant,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatFailure {
    Configuration,
    Startup,
    Request,
    Model,
    Runtime,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ChatEvent {
    Ready {
        history: Vec<ChatMessage>,
        model: ai::Model,
        models: Vec<ai::Model>,
    },
    ModelChanged(ai::Model),
    Streaming(String),
    Finished {
        final_text: Option<String>,
        failed: bool,
    },
    Failed(ChatFailure),
}

enum ChatCommand {
    Prompt(String),
    SetModel(ai::Model),
    Abort,
    Shutdown,
}

/// UI-thread handle for a single persistent pi-rust session.
pub struct ChatClient {
    commands: async_mpsc::UnboundedSender<ChatCommand>,
    events: Receiver<ChatEvent>,
}

impl ChatClient {
    pub fn send_prompt(&self, prompt: String) -> bool {
        self.commands.send(ChatCommand::Prompt(prompt)).is_ok()
    }

    pub fn abort(&self) -> bool {
        self.commands.send(ChatCommand::Abort).is_ok()
    }

    pub fn set_model(&self, model: ai::Model) -> bool {
        self.commands.send(ChatCommand::SetModel(model)).is_ok()
    }

    pub fn try_recv(&self) -> Result<ChatEvent, TryRecvError> {
        self.events.try_recv()
    }
}

impl Drop for ChatClient {
    fn drop(&mut self) {
        let _ = self.commands.send(ChatCommand::Shutdown);
    }
}

/// Starts pi-rust on a dedicated runtime thread so configuration reads,
/// session recovery, and provider calls never block the egui frame.
pub fn start_chat() -> Result<ChatClient, ChatFailure> {
    let (command_sender, command_receiver) = async_mpsc::unbounded_channel();
    let (event_sender, event_receiver) = mpsc::channel();
    thread::Builder::new()
        .name("osxutility-pi-rust-chat".to_owned())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build();
            match runtime {
                Ok(runtime) => runtime.block_on(run_chat(command_receiver, event_sender.clone())),
                Err(_) => {
                    let _ = event_sender.send(ChatEvent::Failed(ChatFailure::Runtime));
                }
            }
        })
        .map_err(|_| ChatFailure::Runtime)?;

    Ok(ChatClient {
        commands: command_sender,
        events: event_receiver,
    })
}

async fn run_chat(
    mut commands: async_mpsc::UnboundedReceiver<ChatCommand>,
    events: mpsc::Sender<ChatEvent>,
) {
    let cwd = match std::env::current_dir() {
        Ok(path) => path,
        Err(_) => {
            let _ = events.send(ChatEvent::Failed(ChatFailure::Startup));
            return;
        }
    };
    let session_root = match cli::config::agent_dir() {
        Ok(path) => path.join("osxutility-sessions"),
        Err(_) => {
            let _ = events.send(ChatEvent::Failed(ChatFailure::Startup));
            return;
        }
    };

    let resolved = match cli::provider::resolve_for_cwd(None, None, None, None, None, &cwd, false) {
        Ok(resolved) => resolved,
        Err(_) => {
            let _ = events.send(ChatEvent::Failed(ChatFailure::Configuration));
            return;
        }
    };

    let mut args = cli::args::Args::default();
    args.no_tools = true;
    args.no_builtin_tools = true;
    args.no_extensions = true;
    args.no_context_files = true;
    args.no_skills = true;
    args.no_prompt_templates = true;
    args.continue_session = true;
    args.native_durable = false;
    args.session_dir = Some(session_root);

    let (harness, mut upstream_events, _reload_context) =
        match cli::session::build(&resolved, &args, &cwd, false).await {
            Ok(session) => session,
            Err(_) => {
                let _ = events.send(ChatEvent::Failed(ChatFailure::Startup));
                return;
            }
        };
    let catalog = cli::provider::authenticated_catalog(&resolved);
    let session = cli::agent_session::AgentSession::new(harness, catalog, Vec::new(), cwd);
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
    let history = history_from_entries(entries, tip.as_deref());
    let models = session.catalog().to_vec();
    if events
        .send(ChatEvent::Ready {
            history,
            model: resolved.model,
            models,
        })
        .is_err()
    {
        return;
    }

    let mut active_prompt: Option<
        JoinHandle<Result<crate::harness::agent_harness::RunResult, ()>>,
    > = None;
    loop {
        if let Some(active) = active_prompt.as_mut() {
            tokio::select! {
                command = commands.recv() => match command {
                    Some(ChatCommand::Abort) => {
                        let _ = session.abort().await;
                    }
                    Some(ChatCommand::Shutdown) | None => {
                        let _ = session.abort().await;
                        break;
                    }
                    Some(ChatCommand::Prompt(_) | ChatCommand::SetModel(_)) => {}
                },
                result = active => {
                    discard_pending_events(&mut upstream_events);
                    active_prompt = None;
                    match result {
                        Ok(Ok(result)) => {
                            let _ = events.send(completion_event(result));
                        }
                        Ok(Err(())) | Err(_) => {
                            let _ = events.send(ChatEvent::Failed(ChatFailure::Request));
                        }
                    }
                },
                event = upstream_events.recv() => match event {
                    Ok(agent::AgentEvent::MessageUpdate { message, .. }) => {
                        let text = ai::types::Content::text_only(&message.content, "\n");
                        let _ = events.send(ChatEvent::Streaming(text));
                    }
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                        let _ = events.send(ChatEvent::Failed(ChatFailure::Runtime));
                        break;
                    }
                }
            }
        } else {
            tokio::select! {
                command = commands.recv() => match command {
                    Some(ChatCommand::Prompt(prompt)) => {
                        let active_session = session.clone();
                        active_prompt = Some(tokio::spawn(async move {
                            active_session.prompt(&prompt, Vec::new()).await.map_err(|_| ())
                        }));
                    }
                    Some(ChatCommand::SetModel(model)) => {
                        match session.set_model(model.clone()).await {
                            Ok(()) => {
                                let _ = events.send(ChatEvent::ModelChanged(model));
                            }
                            Err(_) => {
                                let _ = events.send(ChatEvent::Failed(ChatFailure::Model));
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

fn discard_pending_events(events: &mut tokio::sync::broadcast::Receiver<agent::AgentEvent>) {
    loop {
        match events.try_recv() {
            Ok(_) | Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => {}
            Err(tokio::sync::broadcast::error::TryRecvError::Empty)
            | Err(tokio::sync::broadcast::error::TryRecvError::Closed) => break,
        }
    }
}

fn completion_event(result: crate::harness::agent_harness::RunResult) -> ChatEvent {
    use crate::harness::agent_harness::HarnessRunOutcome;
    let (final_message, failed) = match result.outcome {
        HarnessRunOutcome::Completed { final_message, .. }
        | HarnessRunOutcome::Aborted { final_message, .. } => (Some(final_message), false),
        HarnessRunOutcome::Failed { final_message, .. } => (final_message, true),
        HarnessRunOutcome::Suspended { .. } => (None, false),
    };
    let final_text =
        final_message.map(|message| ai::types::Content::text_only(&message.content, "\n"));
    ChatEvent::Finished { final_text, failed }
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
    path.into_iter()
        .rev()
        .filter_map(|id| by_id.remove(&id))
        .filter_map(|entry| match entry {
            crate::harness::session::types::Entry::Message(entry) => match entry.message {
                agent::message::AgentMessage::User(message) => {
                    let text = match message.content {
                        ai::types::UserContent::Text(text) => text,
                        ai::types::UserContent::Blocks(blocks) => {
                            ai::types::Content::text_only(&blocks, "\n")
                        }
                    };
                    (!text.is_empty()).then_some(ChatMessage {
                        role: ChatRole::User,
                        text,
                    })
                }
                agent::message::AgentMessage::Assistant(message) => {
                    let text = ai::types::Content::text_only(&message.content, "\n");
                    (!text.is_empty()).then_some(ChatMessage {
                        role: ChatRole::Assistant,
                        text,
                    })
                }
                agent::message::AgentMessage::ToolResult(_)
                | agent::message::AgentMessage::Custom(_) => None,
            },
            _ => None,
        })
        .collect()
}
