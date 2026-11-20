use eframe::egui;
use std::io::Read;
use std::process::{Command, ExitStatus};
use std::sync::mpsc::{self, Receiver, TryRecvError};

const MAX_EXTERNAL_EDITOR_DRAFT_BYTES: usize = 16 * 1024 * 1024;

pub(super) struct ExternalEditorTask {
    pub(super) session_id: Option<String>,
    pub(super) original_draft: String,
    receiver: Receiver<Result<String, String>>,
}

impl ExternalEditorTask {
    pub(super) fn start(
        context: egui::Context,
        session_id: Option<String>,
        draft: String,
    ) -> Result<Self, String> {
        if draft.len() > MAX_EXTERNAL_EDITOR_DRAFT_BYTES {
            return Err("Draft is larger than the 16 MiB external-editor limit".to_owned());
        }
        let (sender, receiver) = mpsc::channel();
        let original_draft = draft.clone();
        std::thread::Builder::new()
            .name("pi-external-editor".to_owned())
            .spawn(move || {
                let result = edit_draft(&draft);
                let _ = sender.send(result);
                context.request_repaint();
            })
            .map_err(|error| format!("Could not start external-editor worker: {error}"))?;
        Ok(Self {
            session_id,
            original_draft,
            receiver,
        })
    }

    pub(super) fn try_recv(&self) -> Option<Result<String, String>> {
        match self.receiver.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err("External-editor worker stopped unexpectedly".to_owned()))
            }
        }
    }
}

fn edit_draft(draft: &str) -> Result<String, String> {
    let file = tempfile::Builder::new()
        .prefix("rpi-draft-")
        .suffix(".md")
        .tempfile()
        .map_err(|error| format!("Could not create editor file: {error}"))?;
    let path = file.into_temp_path();
    std::fs::write(&path, draft.as_bytes())
        .map_err(|error| format!("Could not write editor file: {error}"))?;

    let status =
        run_editor(&path).map_err(|error| format!("Could not launch external editor: {error}"))?;
    if !status.success() {
        return Err(format!("External editor exited with {status}"));
    }

    let file = std::fs::File::open(&path)
        .map_err(|error| format!("Could not read editor file: {error}"))?;
    let mut edited = Vec::new();
    file.take((MAX_EXTERNAL_EDITOR_DRAFT_BYTES + 1) as u64)
        .read_to_end(&mut edited)
        .map_err(|error| format!("Could not read editor file: {error}"))?;
    if edited.len() > MAX_EXTERNAL_EDITOR_DRAFT_BYTES {
        return Err("Edited draft exceeds the 16 MiB external-editor limit".to_owned());
    }
    String::from_utf8(edited).map_err(|error| format!("Editor file is not valid UTF-8: {error}"))
}

fn run_editor(path: &std::path::Path) -> std::io::Result<ExitStatus> {
    if let Some(editor) = configured_editor() {
        return Command::new(editor).arg(path).status();
    }
    if cfg!(windows) {
        Command::new("notepad.exe").arg(path).status()
    } else if cfg!(target_os = "macos") {
        Command::new("/usr/bin/open")
            .args(["-n", "-W", "-a", "TextEdit"])
            .arg(path)
            .status()
    } else {
        Command::new("nano").arg(path).status()
    }
}

fn configured_editor() -> Option<String> {
    ["RPI_EXTERNAL_EDITOR", "VISUAL", "EDITOR"]
        .into_iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.trim().is_empty())
}
