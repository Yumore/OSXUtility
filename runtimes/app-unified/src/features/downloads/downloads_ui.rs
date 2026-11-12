use crate::{download_notifications, downloads, loading, material_card, UnifiedApp};
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{self, TryRecvError};
use std::time::{Duration, Instant};

impl UnifiedApp {
    pub(super) fn show_downloads(&mut self, ui: &mut egui::Ui) {
        ui.heading("Downloads");
        ui.label("Manage HTTP, HTTPS, FTP, and magnet downloads through a local aria2 engine.");
        if downloads::executable().is_none() {
            ui.colored_label(
                app_material::error(),
                "aria2c is not installed. Install it to enable downloads.",
            );
            return;
        }
        ui.add_space(8.0);
        ui.label("Download folder");
        let can_choose_directory =
            self.download_engine.is_none() && self.pending_download_start.is_none();
        ui.horizontal(|ui| {
            ui.add_enabled(
                can_choose_directory,
                egui::TextEdit::singleline(&mut self.download_directory),
            );
            if ui
                .add_enabled(can_choose_directory, egui::Button::new("Browse…"))
                .clicked()
            {
                let current = PathBuf::from(self.download_directory.trim());
                let mut dialog = rfd::FileDialog::new();
                if current.is_dir() {
                    dialog = dialog.set_directory(current);
                }
                if let Some(path) = dialog.pick_folder() {
                    self.download_directory = path.to_string_lossy().into_owned();
                    match downloads::remember_download_directory(&path) {
                        Ok(()) => self.download_error = None,
                        Err(error) => self.download_error = Some(error),
                    }
                }
            }
        });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.download_engine.is_none()
                        && self.pending_download_start.is_none()
                        && !self.download_directory.trim().is_empty(),
                    egui::Button::new("Start engine"),
                )
                .clicked()
            {
                self.start_download_engine();
            }
            if ui
                .add_enabled(
                    self.download_engine.is_some() && self.pending_download_refresh.is_none(),
                    egui::Button::new("Refresh tasks"),
                )
                .clicked()
            {
                self.refresh_downloads();
            }
            if self.download_engine.is_some() {
                ui.label("Engine running on this device");
            }
        });
        let (total_download_speed, total_upload_speed) = self
            .download_tasks
            .iter()
            .filter(|task| task.status == "active")
            .fold((0_u64, 0_u64), |(download, upload), task| {
                (
                    download.saturating_add(task.download_speed),
                    upload.saturating_add(task.upload_speed),
                )
            });
        ui.small(format!(
            "↓ {:.1} KiB/s   ↑ {:.1} KiB/s",
            total_download_speed as f64 / 1024.0,
            total_upload_speed as f64 / 1024.0
        ));
        if self.pending_download_start.is_some() {
            loading(ui, "Starting aria2 engine...");
        }
        if let Some(error) = &self.download_error {
            ui.colored_label(app_material::error(), error);
        }
        if self.download_engine.is_none() {
            return;
        }
        ui.ctx().request_repaint_after(Duration::from_secs(1));
        ui.add_space(12.0);
        ui.label("Add a link");
        ui.add(
            egui::TextEdit::singleline(&mut self.download_link)
                .hint_text("https://… or magnet:?xt=…"),
        );
        if ui
            .add_enabled(
                self.pending_download_operation.is_none() && !self.download_link.trim().is_empty(),
                egui::Button::new("Add download"),
            )
            .clicked()
        {
            self.add_download_link();
        }
        ui.add_space(8.0);
        ui.label("Or add a .torrent file");
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.download_torrent_path)
                    .hint_text("Absolute .torrent file path"),
            );
            if ui.button("Browse").clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("BitTorrent", &["torrent"])
                    .pick_file()
                {
                    self.download_torrent_path = path.to_string_lossy().into_owned();
                }
            }
        });
        if ui
            .add_enabled(
                self.pending_download_operation.is_none()
                    && !self.download_torrent_path.trim().is_empty(),
                egui::Button::new("Add torrent"),
            )
            .clicked()
        {
            self.add_download_torrent();
        }
        if self.pending_download_operation.is_some() {
            loading(ui, "Updating download task...");
        }
        if self.pending_download_refresh.is_some() {
            loading(ui, "Loading download tasks...");
        }
        if let Some(notice) = &self.download_notice {
            match notice {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(message) => {
                    ui.colored_label(app_material::error(), message);
                }
            }
        }
        for event in self.download_events.iter().rev().take(5) {
            match event {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(message) => {
                    ui.colored_label(app_material::error(), message);
                }
            }
        }
        ui.add_space(12.0);
        if self.download_tasks.is_empty() && self.pending_download_refresh.is_none() {
            ui.label("No download tasks yet.");
        }
        let mut selected_action = None;
        let mut folder_to_open = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for task in &self.download_tasks {
                material_card(ui, self.theme, |ui| {
                    ui.strong(&task.name);
                    ui.small(format!("{} · {}", task.status, task.gid));
                    if let Some(source) = &task.source {
                        ui.small(source);
                    }
                    if task.total > 0 {
                        ui.add(
                            egui::ProgressBar::new(
                                (task.completed as f64 / task.total as f64).min(1.0) as f32,
                            )
                            .show_percentage(),
                        );
                    }
                    ui.small(format!(
                        "{:.1} / {:.1} MiB · ↓ {:.1} KiB/s · ↑ {:.1} KiB/s",
                        task.completed as f64 / 1_048_576.0,
                        task.total as f64 / 1_048_576.0,
                        task.download_speed as f64 / 1024.0,
                        task.upload_speed as f64 / 1024.0
                    ));
                    if let Some(directory) = &task.directory {
                        ui.small(directory.display().to_string());
                    }
                    if let Some(error) = &task.error {
                        ui.colored_label(app_material::error(), error);
                    }
                    ui.horizontal(|ui| {
                        let idle = self.pending_download_operation.is_none();
                        if let Some(directory) = &task.directory {
                            if ui
                                .add_enabled(idle, egui::Button::new("Open folder"))
                                .clicked()
                            {
                                folder_to_open = Some(directory.clone());
                            }
                        }
                        if matches!(task.status.as_str(), "active" | "waiting")
                            && ui.add_enabled(idle, egui::Button::new("Pause")).clicked()
                        {
                            selected_action = Some((task.clone(), downloads::Action::Pause));
                        }
                        if task.status == "paused"
                            && ui.add_enabled(idle, egui::Button::new("Resume")).clicked()
                        {
                            selected_action = Some((task.clone(), downloads::Action::Resume));
                        }
                        if ui
                            .add_enabled(idle, egui::Button::new("Remove from list"))
                            .clicked()
                        {
                            selected_action = Some((task.clone(), downloads::Action::Remove));
                        }
                    });
                });
                ui.add_space(8.0);
            }
        });
        if let Some((task, action)) = selected_action {
            if matches!(action, downloads::Action::Remove) {
                self.confirm_download_remove = Some(task);
            } else {
                self.run_download_action(task, action);
            }
        }
        if let Some(directory) = folder_to_open {
            self.download_notice = Some(
                downloads::open_folder(&directory)
                    .map(|()| format!("Opened {}", directory.display())),
            );
        }
    }

    pub(super) fn show_download_confirmation(&mut self, context: &egui::Context) {
        let Some(task) = self.confirm_download_remove.clone() else {
            return;
        };
        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new("Remove download task")
            .collapsible(false)
            .resizable(false)
            .show(context, |ui| {
                ui.label(format!("Remove '{}' from aria2's task list?", task.name));
                ui.label("The downloaded file will remain on disk.");
                ui.horizontal(|ui| {
                    confirm = ui.button("Remove task").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
        if confirm {
            self.confirm_download_remove = None;
            self.run_download_action(task, downloads::Action::Remove);
        }
        if cancel {
            self.confirm_download_remove = None;
        }
    }

    fn start_download_engine(&mut self) {
        let path = PathBuf::from(self.download_directory.trim());
        if !path.is_absolute() {
            self.download_error = Some("Use an absolute download folder path.".into());
            return;
        }
        self.download_error = None;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(downloads::start(&path));
        });
        self.pending_download_start = Some(receiver);
    }

    fn refresh_downloads(&mut self) {
        let Some(engine) = &self.download_engine else {
            return;
        };
        let endpoint = engine.endpoint();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(endpoint.tasks());
        });
        self.pending_download_refresh = Some(receiver);
        self.download_last_refresh = Some(Instant::now());
    }

    fn add_download_link(&mut self) {
        let Some(engine) = &self.download_engine else {
            return;
        };
        let endpoint = engine.endpoint();
        let link = self.download_link.trim().to_owned();
        let directory = PathBuf::from(&self.download_directory);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(
                endpoint
                    .add_link(&link, &directory)
                    .map(|gid| format!("Download added: {gid}")),
            );
        });
        self.pending_download_operation = Some(receiver);
        self.download_notice = None;
    }

    fn add_download_torrent(&mut self) {
        let Some(engine) = &self.download_engine else {
            return;
        };
        let endpoint = engine.endpoint();
        let path = PathBuf::from(self.download_torrent_path.trim());
        let directory = PathBuf::from(&self.download_directory);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(
                endpoint
                    .add_torrent(&path, &directory)
                    .map(|gid| format!("Torrent added: {gid}")),
            );
        });
        self.pending_download_operation = Some(receiver);
        self.download_notice = None;
    }

    fn run_download_action(&mut self, task: downloads::Task, action: downloads::Action) {
        let Some(engine) = &self.download_engine else {
            return;
        };
        let endpoint = engine.endpoint();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = endpoint
                .task_action(&task, action)
                .map(|()| format!("Task updated: {}", task.name));
            let _ = sender.send(result);
        });
        self.pending_download_operation = Some(receiver);
        self.download_notice = None;
    }

    pub(super) fn poll_downloads(&mut self, context: &egui::Context) {
        if let Some(receiver) = &self.pending_download_start {
            match receiver.try_recv() {
                Ok(Ok(engine)) => {
                    self.download_engine = Some(engine);
                    self.pending_download_start = None;
                    self.refresh_downloads();
                }
                Ok(Err(error)) => {
                    self.download_error = Some(error);
                    self.pending_download_start = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.download_error =
                        Some("Download engine startup stopped unexpectedly.".into());
                    self.pending_download_start = None;
                }
                Err(TryRecvError::Empty) => {
                    context.request_repaint_after(Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_download_refresh {
            match receiver.try_recv() {
                Ok(Ok(tasks)) => {
                    let events = downloads::terminal_transitions(&self.download_tasks, &tasks);
                    download_notifications::send(&events);
                    self.download_events.extend(events);
                    if self.download_events.len() > 20 {
                        let excess = self.download_events.len() - 20;
                        self.download_events.drain(..excess);
                    }
                    self.download_tasks = tasks;
                    self.download_error = None;
                    self.pending_download_refresh = None;
                }
                Ok(Err(error)) => {
                    self.download_error = Some(error);
                    self.pending_download_refresh = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.download_error =
                        Some("Download task refresh stopped unexpectedly.".into());
                    self.pending_download_refresh = None;
                }
                Err(TryRecvError::Empty) => {
                    context.request_repaint_after(Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_download_operation {
            match receiver.try_recv() {
                Ok(Ok(message)) => {
                    if message.starts_with("Download added:") {
                        self.download_link.clear();
                    }
                    if message.starts_with("Torrent added:") {
                        self.download_torrent_path.clear();
                    }
                    self.download_notice = Some(Ok(message));
                    self.pending_download_operation = None;
                    self.refresh_downloads();
                }
                Ok(Err(error)) => {
                    self.download_notice = Some(Err(error));
                    self.pending_download_operation = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.download_notice =
                        Some(Err("Download operation stopped unexpectedly.".into()));
                    self.pending_download_operation = None;
                }
                Err(TryRecvError::Empty) => {
                    context.request_repaint_after(Duration::from_millis(100))
                }
            }
        }
        if self.download_engine.is_some()
            && self.pending_download_refresh.is_none()
            && self.pending_download_operation.is_none()
            && self
                .download_last_refresh
                .is_none_or(|at| at.elapsed() >= Duration::from_secs(1))
        {
            self.refresh_downloads();
        }
    }
}
