use crate::{download_notifications, downloads, loading, material_card, UnifiedApp};
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{self, TryRecvError};
use std::time::{Duration, Instant};

impl UnifiedApp {
    pub(super) fn show_downloads(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        ui.heading(crate::language::text(language, "downloads_title"));
        ui.label(crate::language::text(language, "downloads_description"));
        if downloads::executable().is_none() {
            ui.colored_label(
                app_material::error(),
                crate::language::text(language, "downloads_engine_missing"),
            );
            return;
        }
        ui.add_space(8.0);
        ui.label(crate::language::text(language, "downloads_folder"));
        let can_choose_directory =
            self.download_engine.is_none() && self.pending_download_start.is_none();
        ui.horizontal(|ui| {
            ui.add_enabled(
                can_choose_directory,
                egui::TextEdit::singleline(&mut self.download_directory),
            );
            if ui
                .add_enabled(
                    can_choose_directory,
                    egui::Button::new(crate::language::text(language, "downloads_browse")),
                )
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
                    egui::Button::new(crate::language::text(language, "downloads_start_engine")),
                )
                .clicked()
            {
                self.start_download_engine();
            }
            if ui
                .add_enabled(
                    self.download_engine.is_some() && self.pending_download_refresh.is_none(),
                    egui::Button::new(crate::language::text(language, "downloads_refresh_tasks")),
                )
                .clicked()
            {
                self.refresh_downloads(true);
            }
            if self.download_engine.is_some() {
                ui.label(crate::language::text(language, "downloads_engine_running"));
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
            "{} {:.1} KiB/s   {} {:.1} KiB/s",
            crate::language::text(language, "downloads_speed_down"),
            total_download_speed as f64 / 1024.0,
            crate::language::text(language, "downloads_speed_up"),
            total_upload_speed as f64 / 1024.0
        ));
        if self.pending_download_start.is_some() {
            loading(
                ui,
                crate::language::text(language, "downloads_starting_engine"),
            );
        }
        if let Some(error) = &self.download_error {
            ui.colored_label(
                app_material::error(),
                localized_download_error(language, error),
            );
        }
        if self.download_engine.is_none() {
            return;
        }
        ui.ctx().request_repaint_after(Duration::from_secs(1));
        ui.add_space(12.0);
        ui.label(crate::language::text(language, "downloads_add_link"));
        ui.add(
            egui::TextEdit::singleline(&mut self.download_link)
                .hint_text(crate::language::text(language, "downloads_link_hint")),
        );
        if ui
            .add_enabled(
                self.pending_download_operation.is_none() && !self.download_link.trim().is_empty(),
                egui::Button::new(crate::language::text(language, "downloads_add")),
            )
            .clicked()
        {
            self.add_download_link();
        }
        ui.add_space(8.0);
        ui.label(crate::language::text(
            language,
            "downloads_add_torrent_file",
        ));
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.download_torrent_path).hint_text(
                    crate::language::text(language, "downloads_torrent_path_hint"),
                ),
            );
            if ui
                .button(crate::language::text(language, "downloads_browse"))
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter(
                        crate::language::text(language, "downloads_torrent_filter"),
                        &["torrent"],
                    )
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
                egui::Button::new(crate::language::text(language, "downloads_add_torrent")),
            )
            .clicked()
        {
            self.add_download_torrent();
        }
        if self.pending_download_operation.is_some() {
            loading(
                ui,
                crate::language::text(language, "downloads_updating_task"),
            );
        }
        if self.pending_download_refresh.is_some() {
            loading(
                ui,
                crate::language::text(language, "downloads_loading_tasks"),
            );
        }
        if let Some(notice) = &self.download_notice {
            match notice {
                Ok(message) => {
                    ui.colored_label(
                        app_material::success(),
                        localized_download_message(language, message),
                    );
                }
                Err(message) => {
                    ui.colored_label(
                        app_material::error(),
                        localized_download_error(language, message),
                    );
                }
            }
        }
        for event in self.download_events.iter().rev().take(5) {
            match event {
                Ok(message) => {
                    ui.colored_label(
                        app_material::success(),
                        localized_download_message(language, message),
                    );
                }
                Err(message) => {
                    ui.colored_label(
                        app_material::error(),
                        localized_download_error(language, message),
                    );
                }
            }
        }
        ui.add_space(12.0);
        if self.download_tasks.is_empty() && self.pending_download_refresh.is_none() {
            ui.label(crate::language::text(language, "downloads_empty"));
        }
        let mut selected_action = None;
        let mut folder_to_open = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for task in &self.download_tasks {
                material_card(ui, self.theme, |ui| {
                    ui.strong(&task.name);
                    ui.small(format!(
                        "{} · {}",
                        download_status_label(language, &task.status),
                        task.gid
                    ));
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
                        "{:.1} / {:.1} MiB · {} {:.1} KiB/s · {} {:.1} KiB/s",
                        task.completed as f64 / 1_048_576.0,
                        task.total as f64 / 1_048_576.0,
                        crate::language::text(language, "downloads_speed_down"),
                        task.download_speed as f64 / 1024.0,
                        crate::language::text(language, "downloads_speed_up"),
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
                                .add_enabled(
                                    idle,
                                    egui::Button::new(crate::language::text(
                                        language,
                                        "downloads_open_folder",
                                    )),
                                )
                                .clicked()
                            {
                                folder_to_open = Some(directory.clone());
                            }
                        }
                        if matches!(task.status.as_str(), "active" | "waiting")
                            && ui
                                .add_enabled(
                                    idle,
                                    egui::Button::new(crate::language::text(
                                        language,
                                        "downloads_pause",
                                    )),
                                )
                                .clicked()
                        {
                            selected_action = Some((task.clone(), downloads::Action::Pause));
                        }
                        if task.status == "paused"
                            && ui
                                .add_enabled(
                                    idle,
                                    egui::Button::new(crate::language::text(
                                        language,
                                        "downloads_resume",
                                    )),
                                )
                                .clicked()
                        {
                            selected_action = Some((task.clone(), downloads::Action::Resume));
                        }
                        if ui
                            .add_enabled(
                                idle,
                                egui::Button::new(crate::language::text(
                                    language,
                                    "downloads_remove_from_list",
                                )),
                            )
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
        let language = self.preferences.language;
        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new(crate::language::text(language, "downloads_remove_title"))
            .collapsible(false)
            .resizable(false)
            .show(context, |ui| {
                ui.label(
                    crate::language::text(language, "downloads_remove_question")
                        .replace("{}", &task.name),
                );
                ui.label(crate::language::text(
                    language,
                    "downloads_remove_file_kept",
                ));
                ui.horizontal(|ui| {
                    confirm = ui
                        .button(crate::language::text(language, "downloads_remove_task"))
                        .clicked();
                    cancel = ui
                        .button(crate::language::text(language, "cancel"))
                        .clicked();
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
        let language = self.preferences.language;
        let path = PathBuf::from(self.download_directory.trim());
        if !path.is_absolute() {
            self.download_error =
                Some(crate::language::text(language, "downloads_error_absolute_folder").to_owned());
            return;
        }
        self.download_error = None;
        let mut activity = self.begin_download_activity(
            "activity_task_download_engine",
            "activity_task_download_engine_stage",
        );
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = downloads::start(&path);
            finish_download_activity(&mut activity, language, &result);
            let _ = sender.send(result);
        });
        self.pending_download_start = Some(receiver);
    }

    fn refresh_downloads(&mut self, report_activity: bool) {
        let Some(engine) = &self.download_engine else {
            return;
        };
        let endpoint = engine.endpoint();
        let language = self.preferences.language;
        let activity = report_activity.then(|| {
            self.begin_download_activity(
                "activity_task_download_refresh",
                "activity_task_download_refresh_stage",
            )
        });
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = endpoint.tasks();
            if let Some(mut activity) = activity {
                finish_download_activity(&mut activity, language, &result);
            }
            let _ = sender.send(result);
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
        let language = self.preferences.language;
        let mut activity = self.begin_download_activity(
            "activity_task_download_add",
            "activity_task_download_add_stage",
        );
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = endpoint
                .add_link(&link, &directory)
                .map(downloads::Change::Link);
            finish_download_activity(&mut activity, language, &result);
            let _ = sender.send(result);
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
        let language = self.preferences.language;
        let mut activity = self.begin_download_activity(
            "activity_task_download_add",
            "activity_task_download_add_stage",
        );
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = endpoint
                .add_torrent(&path, &directory)
                .map(downloads::Change::Torrent);
            finish_download_activity(&mut activity, language, &result);
            let _ = sender.send(result);
        });
        self.pending_download_operation = Some(receiver);
        self.download_notice = None;
    }

    fn run_download_action(&mut self, task: downloads::Task, action: downloads::Action) {
        let Some(engine) = &self.download_engine else {
            return;
        };
        let endpoint = engine.endpoint();
        let language = self.preferences.language;
        let mut activity = self.begin_download_activity(
            "activity_task_download_update",
            "activity_task_download_update_stage",
        );
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = endpoint
                .task_action(&task, action)
                .map(|()| downloads::Change::Updated(task.name));
            finish_download_activity(&mut activity, language, &result);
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
                    self.refresh_downloads(false);
                }
                Ok(Err(error)) => {
                    self.download_error = Some(error);
                    self.pending_download_start = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.download_error = Some(
                        crate::language::text(
                            self.preferences.language,
                            "downloads_error_engine_stopped",
                        )
                        .to_owned(),
                    );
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
                    let events = self.download_tracker.observe(&tasks);
                    if self.preferences.download_notifications_enabled {
                        download_notifications::send(&events, self.preferences.language);
                    }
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
                    self.download_error = Some(
                        crate::language::text(
                            self.preferences.language,
                            "downloads_error_refresh_stopped",
                        )
                        .to_owned(),
                    );
                    self.pending_download_refresh = None;
                }
                Err(TryRecvError::Empty) => {
                    context.request_repaint_after(Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_download_operation {
            match receiver.try_recv() {
                Ok(Ok(change)) => {
                    let message = match change {
                        downloads::Change::Link(gid) => {
                            self.download_link.clear();
                            self.download_tracker.added(gid.clone());
                            format!("Download added: {gid}")
                        }
                        downloads::Change::Torrent(gid) => {
                            self.download_torrent_path.clear();
                            self.download_tracker.added(gid.clone());
                            format!("Torrent added: {gid}")
                        }
                        downloads::Change::Updated(name) => format!("Task updated: {name}"),
                    };
                    self.download_notice = Some(Ok(message));
                    self.pending_download_operation = None;
                    self.refresh_downloads(false);
                }
                Ok(Err(error)) => {
                    self.download_notice = Some(Err(error));
                    self.pending_download_operation = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.download_notice = Some(Err(crate::language::text(
                        self.preferences.language,
                        "downloads_error_operation_stopped",
                    )
                    .to_owned()));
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
            self.refresh_downloads(false);
        }
    }

    fn begin_download_activity(
        &self,
        title_key: &str,
        stage_key: &str,
    ) -> crate::activity_task_reporter::ActivityTaskReporter {
        let language = self.preferences.language;
        let mut activity = self.activity_task_handle.begin(
            crate::language::text(language, title_key),
            crate::language::text(language, "nav_downloads"),
        );
        activity.progress(crate::language::text(language, stage_key), None, None, "");
        activity
    }
}

fn finish_download_activity<T>(
    activity: &mut crate::activity_task_reporter::ActivityTaskReporter,
    language: crate::language::Language,
    result: &Result<T, String>,
) {
    let (status, summary_key) = if result.is_ok() {
        (
            app_core::status::OperationStatus::Success,
            "activity_task_status_success",
        )
    } else {
        (
            app_core::status::OperationStatus::Failure,
            "activity_task_status_failure",
        )
    };
    activity.finish(status, crate::language::text(language, summary_key));
}

fn download_status_label(language: crate::language::Language, status: &str) -> String {
    let key = match status {
        "active" => "downloads_status_active",
        "waiting" => "downloads_status_waiting",
        "paused" => "downloads_status_paused",
        "error" => "downloads_status_error",
        "complete" => "downloads_status_complete",
        "removed" => "downloads_status_removed",
        "unknown" => "downloads_status_unknown",
        _ => return status.to_owned(),
    };
    crate::language::text(language, key).to_owned()
}

fn localized_download_message(language: crate::language::Language, message: &str) -> String {
    let prefixes = [
        ("Download added: ", "downloads_notice_link_added_prefix"),
        ("Torrent added: ", "downloads_notice_torrent_added_prefix"),
        ("Task updated: ", "downloads_notice_task_updated_prefix"),
        ("Opened ", "downloads_notice_folder_opened_prefix"),
        ("Download completed: ", "downloads_event_completed_prefix"),
        ("Download failed: ", "downloads_event_failed_prefix"),
    ];
    for (prefix, key) in prefixes {
        if let Some(detail) = message.strip_prefix(prefix) {
            return format!("{}{detail}", crate::language::text(language, key));
        }
    }
    message.to_owned()
}

fn localized_download_error(language: crate::language::Language, error: &str) -> String {
    let exact_messages = [
        (
            "Download folder must be an absolute path.",
            "downloads_error_absolute_folder",
        ),
        (
            "The download folder is unavailable.",
            "downloads_error_folder_unavailable",
        ),
        (
            "The previous OSXUtility download engine is still running. Quit the old app before starting downloads here.",
            "downloads_error_legacy_engine_running",
        ),
        (
            "aria2c started but local RPC did not respond.",
            "downloads_error_rpc_unavailable",
        ),
        (
            "The Rust download session is not a regular file.",
            "downloads_error_session_not_regular",
        ),
        (
            "The previous OSXMotrix session is not a regular file.",
            "downloads_error_legacy_session_not_regular",
        ),
        (
            "The previous OSXMotrix session exceeds the 16 MiB import limit.",
            "downloads_error_legacy_session_too_large",
        ),
        (
            "Download folder path is too long to save.",
            "downloads_error_folder_too_long",
        ),
        (
            "Download destination is not a directory.",
            "downloads_error_destination_not_directory",
        ),
        (
            "Invalid aria2 task list.",
            "downloads_error_invalid_task_list",
        ),
        ("Invalid aria2 task ID.", "downloads_error_invalid_task_id"),
        ("Choose a .torrent file.", "downloads_error_choose_torrent"),
        (
            "Torrent file must be between 1 byte and 8 MiB.",
            "downloads_error_torrent_size",
        ),
        (
            "Enter a URL without spaces.",
            "downloads_error_url_spaces",
        ),
        (
            "Enter a valid HTTP, HTTPS, FTP, or magnet link.",
            "downloads_error_invalid_link",
        ),
        (
            "Supported links: HTTP, HTTPS, FTP, and BitTorrent magnet.",
            "downloads_error_supported_links",
        ),
        (
            "aria2 HTTP request failed.",
            "downloads_error_http_request",
        ),
        (
            "Invalid aria2 HTTP response.",
            "downloads_error_http_response",
        ),
        (
            "aria2 response is too large.",
            "downloads_error_response_too_large",
        ),
        (
            "aria2 rejected request.",
            "downloads_error_request_rejected",
        ),
        (
            "aria2 response has no result.",
            "downloads_error_missing_result",
        ),
    ];
    if let Some((_, key)) = exact_messages.iter().find(|(message, _)| *message == error) {
        return crate::language::text(language, key).to_owned();
    }

    let prefixes = [
        (
            "Could not open the download folder: ",
            "downloads_error_open_folder_prefix",
        ),
        (
            "Could not start aria2c: ",
            "downloads_error_start_engine_prefix",
        ),
        ("Download folder: ", "downloads_error_folder_prefix"),
        (
            "Could not connect to aria2 engine: ",
            "downloads_error_connect_prefix",
        ),
        (
            "Could not inspect the Rust download session: ",
            "downloads_error_session_inspect_prefix",
        ),
        (
            "Could not read the previous OSXMotrix session: ",
            "downloads_error_legacy_session_read_prefix",
        ),
        (
            "Could not import the previous OSXMotrix session: ",
            "downloads_error_legacy_session_import_prefix",
        ),
        (
            "Could not inspect the previous OSXMotrix session: ",
            "downloads_error_legacy_session_inspect_prefix",
        ),
        (
            "Could not record the OSXMotrix session migration: ",
            "downloads_error_session_migration_prefix",
        ),
        (
            "Invalid aria2 JSON: ",
            "downloads_error_invalid_json_prefix",
        ),
    ];
    for (prefix, key) in prefixes {
        if let Some(detail) = error.strip_prefix(prefix) {
            return format!("{}{detail}", crate::language::text(language, key));
        }
    }
    localized_download_message(language, error)
}
