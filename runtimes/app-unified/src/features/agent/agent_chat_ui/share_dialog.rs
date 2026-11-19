use crate::language::{self, Language};
use app_agent::{ChatClient, ChatFailure};
use eframe::egui;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

const GIST_TIMEOUT: Duration = Duration::from_secs(90);
const GIST_OUTPUT_LIMIT: usize = 8 * 1024;

#[derive(Debug)]
enum GistResult {
    Created(String),
    Failed,
}

#[derive(Default)]
pub(super) struct ShareDialog {
    open: bool,
    loading: bool,
    markdown: Option<Arc<String>>,
    char_count: Option<usize>,
    export_failed: bool,
    uploading: bool,
    gist_receiver: Option<Receiver<GistResult>>,
    gist_result: Option<GistResult>,
    copied: bool,
}

impl ShareDialog {
    pub(super) fn is_busy(&self) -> bool {
        self.loading || self.uploading
    }

    pub(super) fn clear_if_idle(&mut self) {
        if !self.uploading {
            *self = Self::default();
        }
    }

    pub(super) fn begin(&mut self, client: &ChatClient) -> bool {
        if self.is_busy() || !client.prepare_share() {
            return false;
        }
        *self = Self {
            open: true,
            loading: true,
            ..Self::default()
        };
        true
    }

    pub(super) fn set_transcript(&mut self, result: Result<String, ChatFailure>) {
        if !self.open || !self.loading {
            return;
        }
        self.loading = false;
        match result {
            Ok(markdown) => {
                self.char_count = Some(markdown.chars().count());
                self.markdown = Some(Arc::new(markdown));
            }
            Err(_) => self.export_failed = true,
        }
    }

    pub(super) fn client_disconnected(&mut self) {
        if self.loading {
            self.loading = false;
            self.export_failed = true;
        }
    }

    pub(super) fn show(&mut self, context: &egui::Context, language: Language) {
        self.poll_gist(context);
        if !self.open {
            return;
        }

        let mut open = self.open;
        let mut copy_requested = false;
        let mut gist_requested = false;
        let mut cancel_requested = false;
        egui::Window::new(language::text(language, "agent_chat_share_title"))
            .id(egui::Id::new("agent_chat_share_dialog"))
            .collapsible(false)
            .resizable(true)
            .default_width(460.0)
            .open(&mut open)
            .show(context, |ui| {
                ui.label(language::text(language, "agent_chat_share_disclosure"));
                ui.small(language::text(language, "agent_chat_share_scope"));
                ui.small(language::text(language, "agent_chat_share_review_hint"));

                if self.loading {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(language::text(language, "agent_chat_share_loading"));
                    });
                } else if self.export_failed {
                    ui.colored_label(
                        app_material::warning(),
                        language::text(language, "agent_chat_share_export_failed"),
                    );
                } else if self.markdown.is_some() {
                    ui.small(
                        language::text(language, "agent_chat_share_char_count")
                            .replace("{count}", &self.char_count.unwrap_or_default().to_string()),
                    );
                    if self.uploading {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(language::text(language, "agent_chat_share_uploading"));
                        });
                    }
                    if let Some(result) = &self.gist_result {
                        match result {
                            GistResult::Created(url) => {
                                ui.label(language::text(language, "agent_chat_share_gist_done"));
                                ui.hyperlink(url);
                            }
                            GistResult::Failed => {
                                ui.colored_label(
                                    app_material::warning(),
                                    language::text(language, "agent_chat_share_gist_fallback"),
                                );
                            }
                        }
                    }
                    if self.copied {
                        ui.label(language::text(language, "agent_chat_share_copy_done"));
                    }
                }

                ui.separator();
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            self.markdown.is_some()
                                && !self.uploading
                                && !matches!(&self.gist_result, Some(GistResult::Created(_))),
                            egui::Button::new(language::text(language, "agent_chat_share_copy")),
                        )
                        .clicked()
                    {
                        copy_requested = true;
                    }
                    if ui
                        .add_enabled(
                            self.markdown.is_some() && !self.uploading,
                            egui::Button::new(language::text(language, "agent_chat_share_gist")),
                        )
                        .clicked()
                    {
                        gist_requested = true;
                    }
                    if ui
                        .add_enabled(
                            !self.uploading,
                            egui::Button::new(language::text(language, "agent_chat_share_cancel")),
                        )
                        .clicked()
                    {
                        cancel_requested = true;
                    }
                });
            });

        self.open = open;
        if copy_requested {
            if let Some(markdown) = &self.markdown {
                context.copy_text(markdown.as_str().to_owned());
                self.copied = true;
                self.gist_result = None;
            }
        } else if gist_requested {
            self.start_gist();
        } else if cancel_requested || (!open && !self.uploading) {
            *self = Self::default();
        }

        if self.loading || self.uploading {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn start_gist(&mut self) {
        let Some(markdown) = self.markdown.as_ref().cloned() else {
            return;
        };
        self.uploading = true;
        self.gist_result = None;
        self.copied = false;
        let (sender, receiver) = mpsc::channel();
        self.gist_receiver = Some(receiver);
        let thread_sender = sender.clone();
        if thread::Builder::new()
            .name("agent-chat-gist-share".to_owned())
            .spawn(move || {
                let _ = thread_sender.send(create_gist(markdown));
            })
            .is_err()
        {
            let _ = sender.send(GistResult::Failed);
        }
    }

    fn poll_gist(&mut self, context: &egui::Context) {
        let received = match self.gist_receiver.as_ref() {
            Some(receiver) => match receiver.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(GistResult::Failed),
            },
            None => None,
        };
        if let Some(result) = received {
            self.gist_receiver = None;
            self.uploading = false;
            if matches!(&result, GistResult::Failed) {
                if let Some(markdown) = &self.markdown {
                    context.copy_text(markdown.as_str().to_owned());
                }
            }
            self.gist_result = Some(result);
        }
    }
}

fn create_gist(markdown: Arc<String>) -> GistResult {
    let mut command = Command::new("gh");
    command
        .args(["gist", "create", "--filename", "session.md", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(_) => return GistResult::Failed,
    };
    let Some(stdin) = child.stdin.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return GistResult::Failed;
    };
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return GistResult::Failed;
    };

    let writer_markdown = Arc::clone(&markdown);
    let writer = match thread::Builder::new()
        .name("agent-chat-gist-stdin".to_owned())
        .spawn(move || {
            let mut stdin = stdin;
            stdin.write_all(writer_markdown.as_bytes()).is_ok()
        }) {
        Ok(writer) => writer,
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            return GistResult::Failed;
        }
    };
    let reader = match thread::Builder::new()
        .name("agent-chat-gist-stdout".to_owned())
        .spawn(move || read_capped_output(stdout))
    {
        Ok(reader) => reader,
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            let _ = writer.join();
            return GistResult::Failed;
        }
    };

    let started = Instant::now();
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() < GIST_TIMEOUT => {
                thread::sleep(Duration::from_millis(50));
            }
            Ok(None) => {
                timed_out = true;
                let _ = child.kill();
                break child.wait().ok();
            }
            Err(_) => {
                let _ = child.kill();
                break child.wait().ok();
            }
        }
    };
    let input_written = writer.join().unwrap_or(false);
    let (output, truncated) = reader.join().unwrap_or_default();
    if !status.is_some_and(|status| status.success()) {
        return GistResult::Failed;
    }
    if timed_out || !input_written || truncated {
        return GistResult::Failed;
    }

    let url = String::from_utf8_lossy(&output).trim().to_owned();
    if url.lines().count() != 1 || !is_gist_url(&url) || url.chars().any(char::is_control) {
        return GistResult::Failed;
    }
    GistResult::Created(url)
}

fn is_gist_url(url: &str) -> bool {
    let Some(path) = url.strip_prefix("https://gist.github.com/") else {
        return false;
    };
    !path.is_empty()
        && !path.ends_with('/')
        && path.split('/').all(|segment| {
            !segment.is_empty()
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        })
}

fn read_capped_output(mut reader: impl Read) -> (Vec<u8>, bool) {
    let mut output = Vec::new();
    let mut buffer = [0_u8; 1024];
    let mut truncated = false;
    loop {
        match reader.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(count) => {
                let remaining = GIST_OUTPUT_LIMIT.saturating_sub(output.len());
                let kept = count.min(remaining);
                output.extend_from_slice(&buffer[..kept]);
                truncated |= kept < count;
            }
        }
    }
    (output, truncated)
}
