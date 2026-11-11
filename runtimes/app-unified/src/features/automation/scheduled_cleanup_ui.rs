use crate::material_card;
use app_core::scheduled_cleanup_task::{
    normalize_scheduled_cleanup_task_name, ScheduledCleanupDeletionMode, ScheduledCleanupLogInfo,
    ScheduledCleanupSchedule, ScheduledCleanupTask, ScheduledCleanupTaskInfo,
    ScheduledCleanupWeekday, SCHEDULED_CLEANUP_CONVERT_CONFIRMATION,
    SCHEDULED_CLEANUP_TASK_CONFIRMATION,
};
use app_material::ThemeMode;
use eframe::egui;
use std::collections::BTreeSet;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

enum TaskCommand {
    Refresh,
    Create(ScheduledCleanupTask),
    ConvertLegacy(ScheduledCleanupTask),
    Delete(String),
    Run(String),
}

enum TaskCommandResult {
    Tasks {
        items: Vec<ScheduledCleanupTaskInfo>,
        message: Option<String>,
    },
    Message(String),
}

pub(super) struct ScheduledCleanupPanel {
    attempted: bool,
    tasks: Vec<ScheduledCleanupTaskInfo>,
    selected_task: Option<String>,
    task_name: String,
    schedule_type: String,
    interval: String,
    time: String,
    weekday: ScheduledCleanupWeekday,
    deletion_mode: ScheduledCleanupDeletionMode,
    feature_clean: bool,
    feature_empty_dirs: bool,
    feature_shortcuts: bool,
    feature_registry: bool,
    feature_uninstall: bool,
    legacy_schedule_reviewed: bool,
    confirmation: String,
    receiver: Option<Receiver<Result<TaskCommandResult, String>>>,
    error: Option<String>,
    notice: Option<String>,
    logs: Vec<ScheduledCleanupLogInfo>,
    selected_log: Option<String>,
    log_contents: Option<String>,
    log_error: Option<String>,
    history_events: Vec<(String, String, String)>,
}

impl ScheduledCleanupPanel {
    pub(super) fn busy(&self) -> bool {
        self.receiver.is_some()
    }

    pub(super) fn take_history_event(&mut self) -> Option<(String, String, String)> {
        if self.history_events.is_empty() {
            None
        } else {
            Some(self.history_events.remove(0))
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, theme: ThemeMode, other_busy: bool) {
        if !self.attempted {
            self.start_command(TaskCommand::Refresh);
            self.attempted = true;
        }
        material_card(ui, theme, |ui| {
            ui.heading("Scheduled cleanup");
            ui.label("Windows Task Scheduler runs the Rust cleanup CLI in the background. Review unattended deletion settings carefully.");
            if self.busy() {
                crate::loading(ui, "Loading scheduled cleanup tasks...");
            }
            if let Some(error) = &self.error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some(notice) = &self.notice {
                ui.colored_label(app_material::success(), notice);
            }
            self.show_form(ui, other_busy);
            ui.separator();
            self.show_task_list(ui, other_busy);
            ui.separator();
            self.show_task_actions(ui, other_busy);
            ui.separator();
            self.show_logs(ui);
        });
    }

    fn show_form(&mut self, ui: &mut egui::Ui, other_busy: bool) {
        ui.strong("Task settings");
        ui.horizontal_wrapped(|ui| {
            ui.label("Task name");
            ui.add(
                egui::TextEdit::singleline(&mut self.task_name)
                    .desired_width(220.0)
                    .hint_text("Automatic cleanup"),
            );
            egui::ComboBox::from_id_salt("unified_scheduled_cleanup_schedule")
                .selected_text(schedule_label(&self.schedule_type))
                .show_ui(ui, |ui| {
                    for (value, label) in [
                        ("Daily", "Daily"),
                        ("Weekly", "Weekly"),
                        ("Hourly", "Hourly"),
                        ("Minute", "Every minute(s)"),
                        ("Logon", "At logon"),
                    ] {
                        ui.selectable_value(&mut self.schedule_type, value.to_owned(), label);
                    }
                });
        });
        if self.schedule_type != "Logon" {
            ui.horizontal_wrapped(|ui| {
                ui.label("Interval");
                ui.add(egui::TextEdit::singleline(&mut self.interval).desired_width(70.0));
                ui.label("Start time");
                ui.add(
                    egui::TextEdit::singleline(&mut self.time)
                        .desired_width(70.0)
                        .hint_text("HH:MM"),
                );
                if self.schedule_type == "Weekly" {
                    egui::ComboBox::from_id_salt("unified_scheduled_cleanup_weekday")
                        .selected_text(weekday_label(self.weekday))
                        .show_ui(ui, |ui| {
                            for (day, label) in [
                                (ScheduledCleanupWeekday::Sunday, "Sunday"),
                                (ScheduledCleanupWeekday::Monday, "Monday"),
                                (ScheduledCleanupWeekday::Tuesday, "Tuesday"),
                                (ScheduledCleanupWeekday::Wednesday, "Wednesday"),
                                (ScheduledCleanupWeekday::Thursday, "Thursday"),
                                (ScheduledCleanupWeekday::Friday, "Friday"),
                                (ScheduledCleanupWeekday::Saturday, "Saturday"),
                            ] {
                                ui.selectable_value(&mut self.weekday, day, label);
                            }
                        });
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.feature_clean, "Regular cleanup");
            ui.checkbox(&mut self.feature_empty_dirs, "Delete empty folders");
            ui.checkbox(&mut self.feature_shortcuts, "Quarantine invalid shortcuts");
            ui.checkbox(
                &mut self.feature_registry,
                "Read-only uninstall residue audit",
            );
            ui.checkbox(
                &mut self.feature_uninstall,
                "Uninstall configured applications when the task runs",
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Deletion mode");
            ui.radio_value(
                &mut self.deletion_mode,
                ScheduledCleanupDeletionMode::PermanentDelete,
                "Permanent delete",
            );
            ui.radio_value(
                &mut self.deletion_mode,
                ScheduledCleanupDeletionMode::RecycleBin,
                "Recycle Bin",
            );
            ui.radio_value(
                &mut self.deletion_mode,
                ScheduledCleanupDeletionMode::RustQuarantine,
                "Restorable Rust quarantine",
            );
        });
        if self.deletion_mode == ScheduledCleanupDeletionMode::PermanentDelete {
            ui.colored_label(
                app_material::warning(),
                "Permanent deletion cannot be restored. Use it only when this task is explicitly allowed to delete its candidates.",
            );
        }
        ui.small("Standard uninstall runs unattended using the complete targets already saved with an existing task. Uninstall residue inspection only reports findings.");
        ui.horizontal_wrapped(|ui| {
            ui.label("Type the confirmation phrase");
            ui.add(
                egui::TextEdit::singleline(&mut self.confirmation)
                    .desired_width(260.0)
                    .hint_text(SCHEDULED_CLEANUP_TASK_CONFIRMATION),
            );
            let selected_legacy = self.selected_task.as_ref().is_some_and(|name| {
                self.tasks
                    .iter()
                    .find(|task| &task.name == name)
                    .is_some_and(|task| legacy_task_features(&task.command).is_some())
            });
            let button = if self.selected_task.is_some() && !selected_legacy {
                "Update selected Rust task"
            } else {
                "Create task"
            };
            if ui
                .add_enabled(
                    !self.busy()
                        && !other_busy
                        && !selected_legacy
                        && self.confirmation == SCHEDULED_CLEANUP_TASK_CONFIRMATION,
                    egui::Button::new(button),
                )
                .clicked()
            {
                match self.task_from_form() {
                    Ok(task) => self.start_command(TaskCommand::Create(task)),
                    Err(error) => self.error = Some(error),
                }
                self.confirmation.clear();
            }
            if ui
                .add_enabled(
                    !self.busy() && !other_busy,
                    egui::Button::new("Refresh tasks"),
                )
                .clicked()
            {
                self.start_command(TaskCommand::Refresh);
            }
        });
        if self.selected_task.as_ref().is_some_and(|name| {
            self.tasks
                .iter()
                .find(|task| &task.name == name)
                .is_some_and(|task| legacy_task_features(&task.command).is_some())
        }) {
            ui.checkbox(
                &mut self.legacy_schedule_reviewed,
                "I reviewed and re-entered the old task's schedule above",
            );
            ui.horizontal(|ui| {
                ui.label("Migration phrase");
                ui.add(
                    egui::TextEdit::singleline(&mut self.confirmation)
                        .desired_width(260.0)
                        .hint_text(SCHEDULED_CLEANUP_CONVERT_CONFIRMATION),
                );
                if ui
                    .add_enabled(
                        !self.busy()
                            && !other_busy
                            && self.legacy_schedule_reviewed
                            && self.confirmation == SCHEDULED_CLEANUP_CONVERT_CONFIRMATION,
                        egui::Button::new("Migrate selected legacy task to Rust"),
                    )
                    .clicked()
                {
                    match self.task_from_form() {
                        Ok(mut task) => {
                            if let Some(name) = &self.selected_task {
                                task.name = name.clone();
                                self.start_command(TaskCommand::ConvertLegacy(task));
                            }
                        }
                        Err(error) => self.error = Some(error),
                    }
                    self.confirmation.clear();
                    self.legacy_schedule_reviewed = false;
                }
            });
        }
    }

    fn show_task_list(&mut self, ui: &mut egui::Ui, other_busy: bool) {
        ui.strong(format!("Scheduled tasks · {}", self.tasks.len()));
        let mut selection = None;
        egui::ScrollArea::vertical()
            .id_salt("unified_scheduled_cleanup_tasks")
            .max_height(220.0)
            .show(ui, |ui| {
                if self.tasks.is_empty() {
                    ui.label("No scheduled cleanup tasks were found.");
                }
                for task in &self.tasks {
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                !other_busy,
                                egui::Button::selectable(
                                    self.selected_task.as_ref() == Some(&task.name),
                                    format!("{} · {}", task.name, task.state),
                                ),
                            )
                            .clicked()
                        {
                            selection = Some(task.name.clone());
                        }
                        ui.small(format!(
                            "Next {} · Last {} · result {} · {}",
                            nonempty(&task.next_run),
                            task.last_run_text(),
                            nonempty(&task.last_result),
                            nonempty(&task.schedule),
                        ));
                    });
                    if let Some(preset) = &task.preset {
                        ui.small(format!(
                            "Preset: {} supported Rust feature(s), {} uninstall target(s), {} unsupported feature(s).",
                            preset.supported_features.len(),
                            preset.uninstall_application_count,
                            preset.unsupported_features.len()
                        ));
                        if !preset.uninstall_applications.is_empty() {
                            let names = preset
                                .uninstall_applications
                                .iter()
                                .take(5)
                                .map(|application| application.name.as_str())
                                .collect::<Vec<_>>()
                                .join(", ");
                            ui.small(format!("Configured uninstall targets: {names}{}", if preset.uninstall_applications.len() > 5 { ", …" } else { "" }));
                        }
                    }
                }
            });
        if let Some(name) = selection {
            self.select_task(&name);
        }
    }

    fn show_task_actions(&mut self, ui: &mut egui::Ui, other_busy: bool) {
        ui.horizontal_wrapped(|ui| {
            let selected = self.selected_task.clone();
            let authorized = !self.busy()
                && !other_busy
                && selected.is_some()
                && self.confirmation == SCHEDULED_CLEANUP_TASK_CONFIRMATION;
            if ui
                .add_enabled(authorized, egui::Button::new("Run now"))
                .clicked()
            {
                if let Some(name) = selected.clone() {
                    self.start_command(TaskCommand::Run(name));
                }
                self.confirmation.clear();
            }
            if ui
                .add_enabled(authorized, egui::Button::new("Delete task"))
                .clicked()
            {
                if let Some(name) = selected {
                    self.start_command(TaskCommand::Delete(name));
                }
                self.confirmation.clear();
            }
            if ui.button("Open task log folder").clicked() {
                match app_platform_windows::WindowsScheduledCleanupTaskManager.open_logs_directory()
                {
                    Ok(()) => self.notice = Some("Opened scheduled cleanup log folder.".to_owned()),
                    Err(error) => self.log_error = Some(error.to_string()),
                }
            }
            if ui
                .add_enabled(
                    !self.busy() && !other_busy,
                    egui::Button::new("Refresh logs"),
                )
                .clicked()
            {
                match app_platform_windows::WindowsScheduledCleanupTaskManager.list_logs() {
                    Ok(logs) => {
                        self.logs = logs;
                        self.selected_log = None;
                        self.log_contents = None;
                        self.log_error = None;
                    }
                    Err(error) => self.log_error = Some(error.to_string()),
                }
            }
        });
    }

    fn show_logs(&mut self, ui: &mut egui::Ui) {
        ui.strong("Task logs");
        if let Some(error) = &self.log_error {
            ui.colored_label(app_material::error(), error);
        }
        let mut selected_log = None;
        egui::ScrollArea::vertical()
            .id_salt("unified_scheduled_cleanup_logs")
            .max_height(100.0)
            .show(ui, |ui| {
                if self.logs.is_empty() {
                    ui.small(
                        "No task logs are loaded. Select Refresh logs to read the local log list.",
                    );
                }
                for log in &self.logs {
                    if ui
                        .selectable_label(
                            self.selected_log.as_ref() == Some(&log.filename),
                            format!("{} · {} bytes", log.filename, log.size_bytes),
                        )
                        .clicked()
                    {
                        selected_log = Some(log.filename.clone());
                    }
                }
            });
        if let Some(filename) = selected_log {
            self.selected_log = Some(filename.clone());
            match app_platform_windows::WindowsScheduledCleanupTaskManager.read_log(&filename) {
                Ok(contents) => {
                    self.log_contents = Some(contents);
                    self.log_error = None;
                }
                Err(error) => {
                    self.log_contents = None;
                    self.log_error = Some(error.to_string());
                }
            }
        }
        if let Some(contents) = &mut self.log_contents {
            egui::ScrollArea::vertical()
                .max_height(180.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(contents)
                            .desired_rows(6)
                            .interactive(false),
                    );
                });
        }
    }

    fn task_from_form(&self) -> Result<ScheduledCleanupTask, String> {
        let schedule = match self.schedule_type.as_str() {
            "Daily" => ScheduledCleanupSchedule::Daily {
                interval: parse_interval(&self.interval)?,
                time: self.time.trim().to_owned(),
            },
            "Weekly" => ScheduledCleanupSchedule::Weekly {
                interval: parse_interval(&self.interval)?,
                weekday: self.weekday,
                time: self.time.trim().to_owned(),
            },
            "Hourly" => ScheduledCleanupSchedule::Hourly {
                interval: parse_interval(&self.interval)?,
                start_time: self.time.trim().to_owned(),
            },
            "Minute" => ScheduledCleanupSchedule::Minute {
                interval: parse_interval(&self.interval)?,
                start_time: self.time.trim().to_owned(),
            },
            "Logon" => ScheduledCleanupSchedule::Logon,
            _ => return Err("The scheduled trigger is invalid.".to_owned()),
        };
        schedule
            .schtasks_arguments()
            .map_err(|error| error.to_string())?;
        let mut features = BTreeSet::new();
        for (enabled, feature) in [
            (self.feature_clean, "clean"),
            (self.feature_empty_dirs, "empty_dirs"),
            (self.feature_shortcuts, "shortcuts"),
            (self.feature_registry, "registry_cleanup"),
        ] {
            if enabled {
                features.insert(feature);
            }
        }
        if self.feature_uninstall {
            let task_name = normalize_scheduled_cleanup_task_name(&self.task_name)
                .map_err(|error| error.to_string())?;
            let configured = self.tasks.iter().any(|task| {
                task.name.eq_ignore_ascii_case(&task_name)
                    && (rust_task_features(&task.command).is_some()
                        || legacy_task_features(&task.command).is_some())
                    && task.preset.as_ref().is_some_and(|preset| {
                        preset.uninstall_application_count > 0
                            && preset.uninstall_application_count
                                == preset.uninstall_applications.len()
                    })
            });
            if !configured {
                return Err("Standard uninstall is available only for an existing task with a complete saved uninstall target list.".to_owned());
            }
            features.insert("uninstall_std");
        }
        if features.is_empty() {
            return Err("Select at least one scheduled cleanup feature.".to_owned());
        }
        let name = normalize_scheduled_cleanup_task_name(&self.task_name)
            .map_err(|error| error.to_string())?;
        Ok(ScheduledCleanupTask {
            name,
            schedule,
            features,
            deletion_mode: self.deletion_mode,
        })
    }

    fn select_task(&mut self, name: &str) {
        let Some(task) = self.tasks.iter().find(|task| task.name == name).cloned() else {
            return;
        };
        self.selected_task = Some(task.name.clone());
        self.task_name = task.name.clone();
        self.legacy_schedule_reviewed = false;
        if let Some(features) = rust_task_features(&task.command) {
            self.set_features(features);
            self.deletion_mode = rust_deletion_mode(&task.command)
                .unwrap_or(ScheduledCleanupDeletionMode::RustQuarantine);
            self.notice = Some("Loaded features from this Rust task. Review and re-enter its schedule before updating it.".to_owned());
        } else if let Some(features) = legacy_task_features(&task.command) {
            let mut features = features;
            features[4] = features[4]
                && task.preset.as_ref().is_some_and(|preset| {
                    preset.uninstall_application_count > 0
                        && preset.uninstall_application_count == preset.uninstall_applications.len()
                });
            self.set_features(features);
            self.deletion_mode = legacy_deletion_mode(&task.command)
                .unwrap_or(ScheduledCleanupDeletionMode::PermanentDelete);
            self.notice = Some("This is a legacy C Cleaner Plus task. Re-enter its schedule, review the settings and use the separate migration action.".to_owned());
        } else if let Some(preset) = &task.preset {
            self.feature_clean = preset.supported_features.contains("clean");
            self.feature_empty_dirs = preset.supported_features.contains("empty_dirs");
            self.feature_shortcuts = preset.supported_features.contains("shortcuts");
            self.feature_registry = preset.supported_features.contains("registry_cleanup");
            self.feature_uninstall = false;
            self.notice = Some(format!(
                "Loaded supported preset features. {} unsupported feature(s) were not selected.",
                preset.unsupported_features.len()
            ));
        } else {
            self.set_features([false; 5]);
            self.notice = None;
        }
    }

    fn set_features(&mut self, features: [bool; 5]) {
        self.feature_clean = features[0];
        self.feature_empty_dirs = features[1];
        self.feature_shortcuts = features[2];
        self.feature_registry = features[3];
        self.feature_uninstall = features[4];
    }

    fn start_command(&mut self, command: TaskCommand) {
        if self.busy() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let manager = app_platform_windows::WindowsScheduledCleanupTaskManager;
            let result = match command {
                TaskCommand::Refresh => manager
                    .list()
                    .map(|items| TaskCommandResult::Tasks {
                        items,
                        message: None,
                    })
                    .map_err(|error| error.to_string()),
                TaskCommand::Create(task) => manager
                    .create(&task)
                    .map_err(|error| error.to_string())
                    .and_then(|()| {
                        task_update_result(&manager, &task.name, "Created or updated")
                            .map_err(|error| error.to_string())
                    }),
                TaskCommand::ConvertLegacy(task) => manager
                    .convert_legacy(&task)
                    .map_err(|error| error.to_string())
                    .and_then(|()| {
                        task_update_result(&manager, &task.name, "Migrated legacy task")
                            .map_err(|error| error.to_string())
                    }),
                TaskCommand::Delete(name) => manager
                    .delete(&name)
                    .map_err(|error| error.to_string())
                    .and_then(|()| {
                        task_update_result(
                            &manager,
                            &name,
                            "Deleted task; existing logs were retained",
                        )
                        .map_err(|error| error.to_string())
                    }),
                TaskCommand::Run(name) => manager
                    .run(&name)
                    .map_err(|error| error.to_string())
                    .and_then(|()| {
                        task_update_result(
                            &manager,
                            &name,
                            "Triggered task; its log will be written after it runs",
                        )
                        .map_err(|error| error.to_string())
                    }),
            };
            let _ = sender.send(result);
        });
        self.receiver = Some(receiver);
        self.error = None;
        self.notice = None;
    }

    pub(super) fn poll(&mut self, context: &egui::Context) {
        let result = self.receiver.as_ref().map(Receiver::try_recv);
        match result {
            Some(Ok(Ok(TaskCommandResult::Tasks { items, message }))) => {
                if let Some(message) = &message {
                    self.history_events.push((
                        "Scheduled cleanup".to_owned(),
                        "Windows Task Scheduler".to_owned(),
                        message.clone(),
                    ));
                }
                self.tasks = items;
                if self
                    .selected_task
                    .as_ref()
                    .is_some_and(|selected| !self.tasks.iter().any(|task| &task.name == selected))
                {
                    self.selected_task = None;
                }
                self.notice = message;
                self.error = None;
                self.receiver = None;
            }
            Some(Ok(Ok(TaskCommandResult::Message(message)))) => {
                self.history_events.push((
                    "Scheduled cleanup".to_owned(),
                    "Windows Task Scheduler".to_owned(),
                    message.clone(),
                ));
                self.notice = Some(message);
                self.error = None;
                self.receiver = None;
            }
            Some(Ok(Err(error))) => {
                self.error = Some(error);
                self.receiver = None;
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.error =
                    Some("Scheduled cleanup task operation stopped unexpectedly.".to_owned());
                self.receiver = None;
            }
            Some(Err(mpsc::TryRecvError::Empty)) => {
                context.request_repaint_after(Duration::from_millis(120));
            }
            None => {}
        }
    }
}

fn task_update_result(
    manager: &app_platform_windows::WindowsScheduledCleanupTaskManager,
    name: &str,
    action: &str,
) -> Result<TaskCommandResult, app_core::error::AppError> {
    match manager.list() {
        Ok(items) => Ok(TaskCommandResult::Tasks {
            items,
            message: Some(format!("{action}: {name}.")),
        }),
        Err(error) => Ok(TaskCommandResult::Message(format!(
            "Task operation completed, but refreshing the list failed: {error}"
        ))),
    }
}

fn parse_interval(value: &str) -> Result<u16, String> {
    value
        .trim()
        .parse::<u16>()
        .map_err(|_| "The schedule interval must be a positive integer.".to_owned())
}

fn schedule_label(value: &str) -> &'static str {
    match value {
        "Weekly" => "Weekly",
        "Hourly" => "Hourly",
        "Minute" => "Every minute(s)",
        "Logon" => "At logon",
        _ => "Daily",
    }
}

fn weekday_label(value: ScheduledCleanupWeekday) -> &'static str {
    match value {
        ScheduledCleanupWeekday::Sunday => "Sunday",
        ScheduledCleanupWeekday::Monday => "Monday",
        ScheduledCleanupWeekday::Tuesday => "Tuesday",
        ScheduledCleanupWeekday::Wednesday => "Wednesday",
        ScheduledCleanupWeekday::Thursday => "Thursday",
        ScheduledCleanupWeekday::Friday => "Friday",
        ScheduledCleanupWeekday::Saturday => "Saturday",
    }
}

fn nonempty(value: &str) -> &str {
    if value.trim().is_empty() {
        "Unknown"
    } else {
        value
    }
}

fn rust_task_features(command: &str) -> Option<[bool; 5]> {
    command.contains("\"-Mode\" \"ScheduledCleanup\"").then(|| {
        [
            command.contains("\"-FeatureClean\""),
            command.contains("\"-FeatureEmptyDirs\""),
            command.contains("\"-FeatureShortcuts\""),
            command.contains("\"-FeatureRegistryCleanup\""),
            command.contains("\"-FeatureUninstallStd\""),
        ]
    })
}

fn rust_deletion_mode(command: &str) -> Option<ScheduledCleanupDeletionMode> {
    match (
        command.contains("\"-PermanentDelete\""),
        command.contains("\"-RecycleBin\""),
    ) {
        (true, false) => Some(ScheduledCleanupDeletionMode::PermanentDelete),
        (false, true) => Some(ScheduledCleanupDeletionMode::RecycleBin),
        (false, false) => Some(ScheduledCleanupDeletionMode::RustQuarantine),
        (true, true) => None,
    }
}

fn legacy_task_features(command: &str) -> Option<[bool; 5]> {
    let normalized = command.to_ascii_lowercase();
    if !normalized.contains("--scheduled-clean")
        || !(normalized.contains("c_cleaner_plus.exe")
            || normalized.contains("\\ccleanerplus\\upstream\\main.py")
            || normalized.contains("/ccleanerplus/upstream/main.py"))
        || !normalized.contains("--scheduled-task-name")
    {
        return None;
    }
    let known = [
        "clean",
        "empty_dirs",
        "shortcuts",
        "registry_cleanup",
        "uninstall_std",
    ];
    let features = normalized
        .split_whitespace()
        .filter_map(|part| part.trim_matches('"').strip_prefix("--feature-"))
        .collect::<Vec<_>>();
    if features.iter().any(|feature| !known.contains(feature)) {
        return None;
    }
    if features.is_empty() {
        return Some([true, false, false, false, false]);
    }
    Some([
        features.contains(&"clean"),
        features.contains(&"empty_dirs"),
        features.contains(&"shortcuts"),
        features.contains(&"registry_cleanup"),
        features.contains(&"uninstall_std"),
    ])
}

fn legacy_deletion_mode(command: &str) -> Option<ScheduledCleanupDeletionMode> {
    legacy_task_features(command)?;
    let normalized = command.to_ascii_lowercase();
    if normalized.matches("--scheduled-recycle").count() > 1 {
        return None;
    }
    Some(if normalized.contains("--scheduled-recycle") {
        ScheduledCleanupDeletionMode::RecycleBin
    } else {
        ScheduledCleanupDeletionMode::PermanentDelete
    })
}

impl Default for ScheduledCleanupPanel {
    fn default() -> Self {
        Self {
            attempted: false,
            tasks: Vec::new(),
            selected_task: None,
            task_name: String::new(),
            schedule_type: "Daily".to_owned(),
            interval: "1".to_owned(),
            time: "03:00".to_owned(),
            weekday: ScheduledCleanupWeekday::Monday,
            deletion_mode: ScheduledCleanupDeletionMode::PermanentDelete,
            feature_clean: true,
            feature_empty_dirs: false,
            feature_shortcuts: false,
            feature_registry: false,
            feature_uninstall: false,
            legacy_schedule_reviewed: false,
            confirmation: String::new(),
            receiver: None,
            error: None,
            notice: None,
            logs: Vec::new(),
            selected_log: None,
            log_contents: None,
            log_error: None,
            history_events: Vec::new(),
        }
    }
}
