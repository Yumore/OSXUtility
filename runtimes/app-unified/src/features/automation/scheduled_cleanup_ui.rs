use crate::activity_task_handle::ActivityTaskHandle;
use crate::activity_task_reporter::ActivityTaskReporter;
use crate::material_card;
use app_core::c_cleaner_uninstall::{SoftwareUninstallAudit, UninstallRiskKind};
use app_core::scheduled_cleanup_preset::{
    LegacyScheduledUninstallApplication, ScheduledCleanupUninstallConfiguration,
};
use app_core::scheduled_cleanup_task::{
    normalize_scheduled_cleanup_task_name, ScheduledCleanupDeletionMode, ScheduledCleanupLogInfo,
    ScheduledCleanupLogSource, ScheduledCleanupSchedule, ScheduledCleanupTask,
    ScheduledCleanupTaskInfo, ScheduledCleanupWeekday, SCHEDULED_CLEANUP_CONVERT_CONFIRMATION,
    SCHEDULED_CLEANUP_TASK_CONFIRMATION,
};
use app_core::status::OperationStatus;
use app_material::ThemeMode;
use eframe::egui;
use std::collections::BTreeSet;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

enum TaskCommand {
    Refresh,
    LoadApplications,
    Create(
        ScheduledCleanupTask,
        Option<ScheduledCleanupUninstallConfiguration>,
    ),
    ConvertLegacy(
        ScheduledCleanupTask,
        Option<ScheduledCleanupUninstallConfiguration>,
    ),
    Delete(String),
    Run(String),
}

#[derive(Clone, Copy)]
enum TaskActivityKind {
    Refresh,
    LoadApplications,
    Create,
    ConvertLegacy,
    Delete,
    Run,
}

impl TaskCommand {
    fn activity_kind(&self) -> TaskActivityKind {
        match self {
            Self::Refresh => TaskActivityKind::Refresh,
            Self::LoadApplications => TaskActivityKind::LoadApplications,
            Self::Create(..) => TaskActivityKind::Create,
            Self::ConvertLegacy(..) => TaskActivityKind::ConvertLegacy,
            Self::Delete(..) => TaskActivityKind::Delete,
            Self::Run(..) => TaskActivityKind::Run,
        }
    }
}

impl TaskActivityKind {
    fn title_key(self) -> &'static str {
        match self {
            Self::Refresh => "scheduled_cleanup_refresh_tasks",
            Self::LoadApplications => "scheduled_cleanup_uninstall_load_apps",
            Self::Create => "scheduled_cleanup_create_task",
            Self::ConvertLegacy => "scheduled_cleanup_migrate_legacy",
            Self::Delete => "scheduled_cleanup_delete_task",
            Self::Run => "scheduled_cleanup_run_now",
        }
    }

    fn may_have_changed_state(self) -> bool {
        matches!(
            self,
            Self::Create | Self::ConvertLegacy | Self::Delete | Self::Run
        )
    }
}

enum TaskCommandResult {
    Tasks {
        items: Vec<ScheduledCleanupTaskInfo>,
        message: Option<String>,
        fallback_used: bool,
    },
    Applications(SoftwareUninstallAudit),
    Message(String),
}

pub(super) struct ScheduledCleanupPanel {
    activity_tasks: ActivityTaskHandle,
    activity: Option<ActivityTaskReporter>,
    activity_kind: Option<TaskActivityKind>,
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
    uninstall_inventory: SoftwareUninstallAudit,
    uninstall_inventory_loaded: bool,
    uninstall_search: String,
    uninstall_targets: Vec<LegacyScheduledUninstallApplication>,
    uninstall_selected_registry_paths: BTreeSet<String>,
    uninstall_prefer_silent: bool,
    uninstall_timeout_minutes: String,
    legacy_schedule_reviewed: bool,
    confirmation: String,
    receiver: Option<Receiver<Result<TaskCommandResult, String>>>,
    error: Option<String>,
    notice: Option<String>,
    logs: Vec<ScheduledCleanupLogInfo>,
    selected_log: Option<ScheduledCleanupLogInfo>,
    log_contents: Option<String>,
    log_error: Option<String>,
    history_events: Vec<(String, String, String)>,
}

impl ScheduledCleanupPanel {
    pub(super) fn new(activity_tasks: ActivityTaskHandle) -> Self {
        Self {
            activity_tasks,
            activity: None,
            activity_kind: None,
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
            uninstall_inventory: SoftwareUninstallAudit::default(),
            uninstall_inventory_loaded: false,
            uninstall_search: String::new(),
            uninstall_targets: Vec::new(),
            uninstall_selected_registry_paths: BTreeSet::new(),
            uninstall_prefer_silent: false,
            uninstall_timeout_minutes: "20".to_owned(),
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

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        other_busy: bool,
        language: crate::language::Language,
    ) {
        if !self.attempted {
            self.start_command(TaskCommand::Refresh, language);
            self.attempted = true;
        }
        material_card(ui, theme, |ui| {
            ui.heading(crate::language::text(language, "scheduled_cleanup_title"));
            ui.label(crate::language::text(
                language,
                "scheduled_cleanup_description",
            ));
            if self.busy() {
                crate::loading(
                    ui,
                    crate::language::text(language, "scheduled_cleanup_loading"),
                );
            }
            if let Some(error) = &self.error {
                ui.colored_label(
                    app_material::error(),
                    localize_scheduled_cleanup_message(language, error),
                );
            }
            if let Some(notice) = &self.notice {
                ui.colored_label(app_material::success(), notice);
            }
            self.show_form(ui, other_busy, language);
            ui.separator();
            self.show_task_list(ui, other_busy, language);
            ui.separator();
            self.show_task_actions(ui, other_busy, language);
            ui.separator();
            self.show_logs(ui, language);
        });
    }

    fn show_form(
        &mut self,
        ui: &mut egui::Ui,
        other_busy: bool,
        language: crate::language::Language,
    ) {
        ui.strong(crate::language::text(
            language,
            "scheduled_cleanup_settings",
        ));
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::language::text(
                language,
                "scheduled_cleanup_task_name",
            ));
            ui.add(
                egui::TextEdit::singleline(&mut self.task_name)
                    .desired_width(220.0)
                    .hint_text(crate::language::text(
                        language,
                        "scheduled_cleanup_task_name_hint",
                    )),
            );
            egui::ComboBox::from_id_salt("unified_scheduled_cleanup_schedule")
                .selected_text(schedule_label(language, &self.schedule_type))
                .show_ui(ui, |ui| {
                    for (value, label) in [
                        ("Daily", "scheduled_cleanup_daily"),
                        ("Weekly", "scheduled_cleanup_weekly"),
                        ("Hourly", "scheduled_cleanup_hourly"),
                        ("Minute", "scheduled_cleanup_every_minutes"),
                        ("Logon", "scheduled_cleanup_at_logon"),
                    ] {
                        ui.selectable_value(
                            &mut self.schedule_type,
                            value.to_owned(),
                            crate::language::text(language, label),
                        );
                    }
                });
        });
        if self.schedule_type != "Logon" {
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::language::text(
                    language,
                    "scheduled_cleanup_interval",
                ));
                ui.add(egui::TextEdit::singleline(&mut self.interval).desired_width(70.0));
                ui.label(crate::language::text(
                    language,
                    "scheduled_cleanup_start_time",
                ));
                ui.add(
                    egui::TextEdit::singleline(&mut self.time)
                        .desired_width(70.0)
                        .hint_text("HH:MM"),
                );
                if self.schedule_type == "Weekly" {
                    egui::ComboBox::from_id_salt("unified_scheduled_cleanup_weekday")
                        .selected_text(weekday_label(language, self.weekday))
                        .show_ui(ui, |ui| {
                            for (day, label) in [
                                (ScheduledCleanupWeekday::Sunday, "scheduled_cleanup_sunday"),
                                (ScheduledCleanupWeekday::Monday, "scheduled_cleanup_monday"),
                                (
                                    ScheduledCleanupWeekday::Tuesday,
                                    "scheduled_cleanup_tuesday",
                                ),
                                (
                                    ScheduledCleanupWeekday::Wednesday,
                                    "scheduled_cleanup_wednesday",
                                ),
                                (
                                    ScheduledCleanupWeekday::Thursday,
                                    "scheduled_cleanup_thursday",
                                ),
                                (ScheduledCleanupWeekday::Friday, "scheduled_cleanup_friday"),
                                (
                                    ScheduledCleanupWeekday::Saturday,
                                    "scheduled_cleanup_saturday",
                                ),
                            ] {
                                ui.selectable_value(
                                    &mut self.weekday,
                                    day,
                                    crate::language::text(language, label),
                                );
                            }
                        });
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(
                &mut self.feature_clean,
                crate::language::text(language, "scheduled_cleanup_regular"),
            );
            ui.checkbox(
                &mut self.feature_empty_dirs,
                crate::language::text(language, "scheduled_cleanup_empty_folders"),
            );
            ui.checkbox(
                &mut self.feature_shortcuts,
                crate::language::text(language, "scheduled_cleanup_invalid_shortcuts"),
            );
            ui.checkbox(
                &mut self.feature_registry,
                crate::language::text(language, "scheduled_cleanup_residue_audit"),
            );
            ui.checkbox(
                &mut self.feature_uninstall,
                crate::language::text(language, "scheduled_cleanup_unattended_uninstall"),
            );
        });
        if self.feature_uninstall {
            ui.separator();
            ui.strong(crate::language::text(
                language,
                "scheduled_cleanup_uninstall_settings",
            ));
            ui.label(crate::language::text(
                language,
                "scheduled_cleanup_uninstall_note",
            ));
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(
                    &mut self.uninstall_prefer_silent,
                    crate::language::text(language, "scheduled_cleanup_uninstall_prefer_silent"),
                );
                ui.label(crate::language::text(
                    language,
                    "scheduled_cleanup_uninstall_timeout",
                ));
                ui.add(
                    egui::TextEdit::singleline(&mut self.uninstall_timeout_minutes)
                        .desired_width(54.0),
                );
                ui.label(crate::language::text(
                    language,
                    "scheduled_cleanup_uninstall_minutes",
                ));
                if ui
                    .button(crate::language::text(
                        language,
                        "scheduled_cleanup_uninstall_load_apps",
                    ))
                    .clicked()
                {
                    self.start_command(TaskCommand::LoadApplications, language);
                }
            });
            if !self.uninstall_inventory_loaded {
                ui.small(crate::language::text(
                    language,
                    "scheduled_cleanup_uninstall_load_hint",
                ));
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.label(interpolate(
                        language,
                        "scheduled_cleanup_uninstall_inventory_summary",
                        &[
                            (
                                "installed",
                                self.uninstall_inventory.entries.len().to_string(),
                            ),
                            ("selected", self.uninstall_targets.len().to_string()),
                            (
                                "omitted",
                                self.uninstall_inventory.omitted_count.to_string(),
                            ),
                            (
                                "errors",
                                self.uninstall_inventory.scan_error_count.to_string(),
                            ),
                        ],
                    ));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.uninstall_search)
                            .desired_width(220.0)
                            .hint_text(crate::language::text(
                                language,
                                "scheduled_cleanup_uninstall_search",
                            )),
                    );
                });
                if self.uninstall_inventory.scan_error_count > 0
                    || self.uninstall_inventory.omitted_count > 0
                {
                    ui.colored_label(
                        app_material::warning(),
                        crate::language::text(
                            language,
                            "scheduled_cleanup_uninstall_inventory_partial",
                        ),
                    );
                }
                let query = self.uninstall_search.trim().to_lowercase();
                let mut changes = Vec::new();
                egui::ScrollArea::vertical()
                    .id_salt("unified_scheduled_uninstall_applications")
                    .max_height(190.0)
                    .show(ui, |ui| {
                        for entry in &self.uninstall_inventory.entries {
                            let matches = query.is_empty()
                                || entry.name.to_lowercase().contains(&query)
                                || entry.publisher.to_lowercase().contains(&query);
                            if !matches {
                                continue;
                            }
                            let blocked = matches!(
                                entry.risk_kind,
                                UninstallRiskKind::System | UninstallRiskKind::Critical
                            );
                            let key = entry.registry_path.to_ascii_lowercase();
                            let mut selected =
                                self.uninstall_selected_registry_paths.contains(&key);
                            ui.horizontal_wrapped(|ui| {
                                let response = ui.add_enabled(
                                    !blocked || selected,
                                    egui::Checkbox::new(&mut selected, &entry.name),
                                );
                                if response.changed() {
                                    changes.push((key.clone(), selected));
                                }
                                let detail = [entry.version.as_str(), entry.publisher.as_str()]
                                    .into_iter()
                                    .filter(|value| !value.trim().is_empty())
                                    .collect::<Vec<_>>()
                                    .join(" · ");
                                if !detail.is_empty() {
                                    ui.small(detail);
                                }
                                if blocked {
                                    ui.colored_label(
                                        app_material::warning(),
                                        crate::language::text(
                                            language,
                                            "scheduled_cleanup_uninstall_blocked",
                                        ),
                                    );
                                }
                            });
                        }
                    });
                for (key, selected) in changes {
                    if selected {
                        self.uninstall_selected_registry_paths.insert(key);
                    } else {
                        self.uninstall_selected_registry_paths.remove(&key);
                    }
                }
                self.sync_uninstall_targets_from_selection();
            }
            if !self.uninstall_targets.is_empty() {
                let names = self
                    .uninstall_targets
                    .iter()
                    .take(5)
                    .map(|application| application.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                ui.small(interpolate(
                    language,
                    "scheduled_cleanup_uninstall_targets",
                    &[
                        ("names", names),
                        (
                            "suffix",
                            if self.uninstall_targets.len() > 5 {
                                ", …".to_owned()
                            } else {
                                String::new()
                            },
                        ),
                    ],
                ));
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::language::text(
                language,
                "scheduled_cleanup_deletion_mode",
            ));
            ui.radio_value(
                &mut self.deletion_mode,
                ScheduledCleanupDeletionMode::PermanentDelete,
                crate::language::text(language, "scheduled_cleanup_permanent_delete"),
            );
            ui.radio_value(
                &mut self.deletion_mode,
                ScheduledCleanupDeletionMode::RecycleBin,
                crate::language::text(language, "scheduled_cleanup_recycle_bin"),
            );
            ui.radio_value(
                &mut self.deletion_mode,
                ScheduledCleanupDeletionMode::RustQuarantine,
                crate::language::text(language, "scheduled_cleanup_rust_quarantine"),
            );
        });
        if self.deletion_mode == ScheduledCleanupDeletionMode::PermanentDelete {
            ui.colored_label(
                app_material::warning(),
                crate::language::text(language, "scheduled_cleanup_permanent_warning"),
            );
        }
        ui.small(crate::language::text(
            language,
            "scheduled_cleanup_uninstall_note",
        ));
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::language::text(
                language,
                "scheduled_cleanup_confirmation_phrase",
            ));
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
                crate::language::text(language, "scheduled_cleanup_update_task")
            } else {
                crate::language::text(language, "scheduled_cleanup_create_task")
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
                match self.task_from_form(language) {
                    Ok(task) => match self.uninstall_configuration_from_form(language) {
                        Ok(configuration) => {
                            self.start_command(TaskCommand::Create(task, configuration), language);
                        }
                        Err(error) => self.error = Some(error),
                    },
                    Err(error) => self.error = Some(error),
                }
                self.confirmation.clear();
            }
            if ui
                .add_enabled(
                    !self.busy() && !other_busy,
                    egui::Button::new(crate::language::text(
                        language,
                        "scheduled_cleanup_refresh_tasks",
                    )),
                )
                .clicked()
            {
                self.start_command(TaskCommand::Refresh, language);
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
                crate::language::text(language, "scheduled_cleanup_legacy_review"),
            );
            ui.horizontal(|ui| {
                ui.label(crate::language::text(
                    language,
                    "scheduled_cleanup_migration_phrase",
                ));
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
                        egui::Button::new(crate::language::text(
                            language,
                            "scheduled_cleanup_migrate_legacy",
                        )),
                    )
                    .clicked()
                {
                    match self.task_from_form(language) {
                        Ok(mut task) => {
                            if let Some(name) = self.selected_task.clone() {
                                task.name = name;
                                match self.uninstall_configuration_from_form(language) {
                                    Ok(configuration) => self.start_command(
                                        TaskCommand::ConvertLegacy(task, configuration),
                                        language,
                                    ),
                                    Err(error) => self.error = Some(error),
                                }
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

    fn show_task_list(
        &mut self,
        ui: &mut egui::Ui,
        other_busy: bool,
        language: crate::language::Language,
    ) {
        ui.strong(interpolate(
            language,
            "scheduled_cleanup_tasks_count",
            &[("count", self.tasks.len().to_string())],
        ));
        let mut selection = None;
        egui::ScrollArea::vertical()
            .id_salt("unified_scheduled_cleanup_tasks")
            .max_height(220.0)
            .show(ui, |ui| {
                if self.tasks.is_empty() {
                    ui.label(crate::language::text(
                        language,
                        "scheduled_cleanup_no_tasks",
                    ));
                }
                for task in &self.tasks {
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                !other_busy,
                                egui::Button::selectable(
                                    self.selected_task.as_ref() == Some(&task.name),
                                    format!(
                                        "{} · {}",
                                        task.name,
                                        scheduled_cleanup_state(language, &task.state)
                                    ),
                                ),
                            )
                            .clicked()
                        {
                            selection = Some(task.name.clone());
                        }
                        ui.small(interpolate(
                            language,
                            "scheduled_cleanup_task_details",
                            &[
                                ("next", nonempty(&task.next_run, language).to_owned()),
                                ("last", last_run_label(language, task.last_run_text())),
                                ("result", nonempty(&task.last_result, language).to_owned()),
                                (
                                    "schedule",
                                    localize_scheduled_cleanup_schedule(language, &task.schedule),
                                ),
                            ],
                        ));
                    });
                    if let Some(preset) = &task.preset {
                        ui.small(interpolate(
                            language,
                            "scheduled_cleanup_preset_summary",
                            &[
                                ("supported", preset.supported_features.len().to_string()),
                                ("targets", preset.uninstall_application_count.to_string()),
                                ("unsupported", preset.unsupported_features.len().to_string()),
                            ],
                        ));
                        if !preset.uninstall_applications.is_empty() {
                            let names = preset
                                .uninstall_applications
                                .iter()
                                .take(5)
                                .map(|application| application.name.as_str())
                                .collect::<Vec<_>>()
                                .join(", ");
                            ui.small(interpolate(
                                language,
                                "scheduled_cleanup_uninstall_targets",
                                &[
                                    ("names", names),
                                    (
                                        "suffix",
                                        if preset.uninstall_applications.len() > 5 {
                                            ", …".to_owned()
                                        } else {
                                            String::new()
                                        },
                                    ),
                                ],
                            ));
                        }
                    }
                }
            });
        if let Some(name) = selection {
            self.select_task(&name, language);
        }
    }

    fn show_task_actions(
        &mut self,
        ui: &mut egui::Ui,
        other_busy: bool,
        language: crate::language::Language,
    ) {
        ui.horizontal_wrapped(|ui| {
            let selected = self.selected_task.clone();
            let authorized = !self.busy()
                && !other_busy
                && selected.is_some()
                && self.confirmation == SCHEDULED_CLEANUP_TASK_CONFIRMATION;
            if ui
                .add_enabled(
                    authorized,
                    egui::Button::new(crate::language::text(language, "scheduled_cleanup_run_now")),
                )
                .clicked()
            {
                if let Some(name) = selected.clone() {
                    self.start_command(TaskCommand::Run(name), language);
                }
                self.confirmation.clear();
            }
            if ui
                .add_enabled(
                    authorized,
                    egui::Button::new(crate::language::text(
                        language,
                        "scheduled_cleanup_delete_task",
                    )),
                )
                .clicked()
            {
                if let Some(name) = selected {
                    self.start_command(TaskCommand::Delete(name), language);
                }
                self.confirmation.clear();
            }
            if ui
                .button(crate::language::text(
                    language,
                    "scheduled_cleanup_open_log_folder",
                ))
                .clicked()
            {
                match app_platform_windows::WindowsScheduledCleanupTaskManager.open_logs_directory()
                {
                    Ok(()) => {
                        self.notice = Some(
                            crate::language::text(language, "scheduled_cleanup_opened_log_folder")
                                .to_owned(),
                        )
                    }
                    Err(error) => self.log_error = Some(error.to_string()),
                }
            }
            if ui
                .add_enabled(
                    !self.busy() && !other_busy,
                    egui::Button::new(crate::language::text(
                        language,
                        "scheduled_cleanup_refresh_logs",
                    )),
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

    fn show_logs(&mut self, ui: &mut egui::Ui, language: crate::language::Language) {
        ui.strong(crate::language::text(language, "scheduled_cleanup_logs"));
        if let Some(error) = &self.log_error {
            ui.colored_label(
                app_material::error(),
                localize_scheduled_cleanup_message(language, error),
            );
        }
        let mut selected_log = None;
        egui::ScrollArea::vertical()
            .id_salt("unified_scheduled_cleanup_logs")
            .max_height(100.0)
            .show(ui, |ui| {
                if self.logs.is_empty() {
                    ui.small(crate::language::text(language, "scheduled_cleanup_no_logs"));
                }
                for log in &self.logs {
                    let source = match &log.source {
                        ScheduledCleanupLogSource::Current => {
                            crate::language::text(language, "scheduled_cleanup_log_source_current")
                                .to_owned()
                        }
                        ScheduledCleanupLogSource::LegacyConfig { directory } => interpolate(
                            language,
                            "scheduled_cleanup_log_source_legacy",
                            &[("directory", directory.to_string_lossy().into_owned())],
                        ),
                    };
                    if ui
                        .selectable_label(
                            self.selected_log.as_ref() == Some(log),
                            interpolate(
                                language,
                                "scheduled_cleanup_log_size",
                                &[
                                    ("filename", log.filename.clone()),
                                    ("bytes", log.size_bytes.to_string()),
                                    ("source", source.to_owned()),
                                ],
                            ),
                        )
                        .clicked()
                    {
                        selected_log = Some(log.clone());
                    }
                }
            });
        if let Some(log) = selected_log {
            self.selected_log = Some(log.clone());
            match app_platform_windows::WindowsScheduledCleanupTaskManager.read_log(&log) {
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

    fn task_from_form(
        &self,
        language: crate::language::Language,
    ) -> Result<ScheduledCleanupTask, String> {
        let schedule = match self.schedule_type.as_str() {
            "Daily" => ScheduledCleanupSchedule::Daily {
                interval: parse_interval(&self.interval, language)?,
                time: self.time.trim().to_owned(),
            },
            "Weekly" => ScheduledCleanupSchedule::Weekly {
                interval: parse_interval(&self.interval, language)?,
                weekday: self.weekday,
                time: self.time.trim().to_owned(),
            },
            "Hourly" => ScheduledCleanupSchedule::Hourly {
                interval: parse_interval(&self.interval, language)?,
                start_time: self.time.trim().to_owned(),
            },
            "Minute" => ScheduledCleanupSchedule::Minute {
                interval: parse_interval(&self.interval, language)?,
                start_time: self.time.trim().to_owned(),
            },
            "Logon" => ScheduledCleanupSchedule::Logon,
            _ => {
                return Err(crate::language::text(
                    language,
                    "scheduled_cleanup_error_invalid_trigger",
                )
                .to_owned())
            }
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
            if self.uninstall_targets.is_empty() {
                return Err(crate::language::text(
                    language,
                    "scheduled_cleanup_error_uninstall_targets",
                )
                .to_owned());
            }
            features.insert("uninstall_std");
        }
        if features.is_empty() {
            return Err(
                crate::language::text(language, "scheduled_cleanup_error_select_feature")
                    .to_owned(),
            );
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

    fn uninstall_configuration_from_form(
        &self,
        language: crate::language::Language,
    ) -> Result<Option<ScheduledCleanupUninstallConfiguration>, String> {
        if !self.feature_uninstall {
            return Ok(None);
        }
        if self.uninstall_targets.is_empty() {
            return Err(crate::language::text(
                language,
                "scheduled_cleanup_error_uninstall_targets",
            )
            .to_owned());
        }
        let timeout_minutes = self
            .uninstall_timeout_minutes
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|minutes| (1..=120).contains(minutes))
            .ok_or_else(|| {
                crate::language::text(language, "scheduled_cleanup_error_uninstall_timeout")
                    .to_owned()
            })?;
        Ok(Some(ScheduledCleanupUninstallConfiguration {
            applications: self.uninstall_targets.clone(),
            prefer_silent: self.uninstall_prefer_silent,
            timeout_seconds: Some(timeout_minutes.saturating_mul(60)),
        }))
    }

    fn sync_uninstall_targets_from_selection(&mut self) {
        let mut targets = self
            .uninstall_inventory
            .entries
            .iter()
            .filter(|entry| {
                self.uninstall_selected_registry_paths
                    .contains(&entry.registry_path.to_ascii_lowercase())
            })
            .map(|entry| LegacyScheduledUninstallApplication {
                name: entry.name.clone(),
                registry_path: entry.registry_path.clone(),
            })
            .collect::<Vec<_>>();
        let inventory_paths = self
            .uninstall_inventory
            .entries
            .iter()
            .map(|entry| entry.registry_path.to_ascii_lowercase())
            .collect::<BTreeSet<_>>();
        if self.uninstall_inventory.scan_error_count > 0
            || self.uninstall_inventory.omitted_count > 0
        {
            targets.extend(
                self.uninstall_targets
                    .iter()
                    .filter(|application| {
                        self.uninstall_selected_registry_paths
                            .contains(&application.registry_path.to_ascii_lowercase())
                            && !inventory_paths
                                .contains(&application.registry_path.to_ascii_lowercase())
                    })
                    .cloned(),
            );
        }
        targets.sort_by(|left, right| {
            left.name
                .to_lowercase()
                .cmp(&right.name.to_lowercase())
                .then_with(|| {
                    left.registry_path
                        .to_lowercase()
                        .cmp(&right.registry_path.to_lowercase())
                })
        });
        targets.dedup_by(|left, right| {
            left.registry_path
                .eq_ignore_ascii_case(&right.registry_path)
        });
        self.uninstall_targets = targets;
    }

    fn select_task(&mut self, name: &str, language: crate::language::Language) {
        let Some(task) = self.tasks.iter().find(|task| task.name == name).cloned() else {
            return;
        };
        self.selected_task = Some(task.name.clone());
        self.task_name = task.name.clone();
        self.legacy_schedule_reviewed = false;
        let preset = task.preset.as_ref();
        self.uninstall_targets = preset
            .map(|preset| preset.uninstall_applications.clone())
            .unwrap_or_default();
        self.uninstall_selected_registry_paths = self
            .uninstall_targets
            .iter()
            .map(|application| application.registry_path.to_ascii_lowercase())
            .collect();
        self.uninstall_prefer_silent = preset.is_some_and(|preset| preset.uninstall_prefer_silent);
        self.uninstall_timeout_minutes = preset
            .and_then(|preset| preset.uninstall_timeout_seconds)
            .unwrap_or(1200)
            .div_ceil(60)
            .clamp(1, 120)
            .to_string();
        if let Some(features) = rust_task_features(&task.command) {
            self.set_features(features);
            self.deletion_mode = rust_deletion_mode(&task.command)
                .unwrap_or(ScheduledCleanupDeletionMode::RustQuarantine);
            self.notice = Some(
                crate::language::text(language, "scheduled_cleanup_notice_loaded_rust").to_owned(),
            );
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
            self.notice =
                Some(crate::language::text(language, "scheduled_cleanup_notice_legacy").to_owned());
        } else if let Some(preset) = &task.preset {
            self.feature_clean = preset.supported_features.contains("clean");
            self.feature_empty_dirs = preset.supported_features.contains("empty_dirs");
            self.feature_shortcuts = preset.supported_features.contains("shortcuts");
            self.feature_registry = preset.supported_features.contains("registry_cleanup");
            self.feature_uninstall = false;
            self.notice = Some(interpolate(
                language,
                "scheduled_cleanup_notice_preset",
                &[("count", preset.unsupported_features.len().to_string())],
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

    fn start_command(&mut self, command: TaskCommand, language: crate::language::Language) {
        if self.busy() {
            return;
        }
        let kind = command.activity_kind();
        let title = crate::language::text(language, kind.title_key());
        let mut activity = self
            .activity_tasks
            .begin(title, crate::language::text(language, "nav_automation"));
        activity.progress(title, None, None, title);
        self.activity = Some(activity);
        self.activity_kind = Some(kind);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let manager = app_platform_windows::WindowsScheduledCleanupTaskManager;
            let result = match command {
                TaskCommand::Refresh => manager
                    .list_with_fallback_marker()
                    .map(|(items, fallback_used)| TaskCommandResult::Tasks {
                        items,
                        message: None,
                        fallback_used,
                    })
                    .map_err(|error| error.to_string()),
                TaskCommand::LoadApplications => {
                    app_platform_windows::scan_software_uninstall_inventory()
                        .map(TaskCommandResult::Applications)
                        .map_err(|error| error.to_string())
                }
                TaskCommand::Create(task, configuration) => {
                    let create = match configuration.as_ref() {
                        Some(configuration) => {
                            manager.create_with_uninstall_configuration(&task, configuration)
                        }
                        None => manager.create(&task),
                    };
                    create.map_err(|error| error.to_string()).and_then(|()| {
                        task_update_result(&manager, &task.name, "Created or updated")
                            .map_err(|error| error.to_string())
                    })
                }
                TaskCommand::ConvertLegacy(task, configuration) => {
                    let convert = match configuration.as_ref() {
                        Some(configuration) => manager
                            .convert_legacy_with_uninstall_configuration(&task, configuration),
                        None => manager.convert_legacy(&task),
                    };
                    convert.map_err(|error| error.to_string()).and_then(|()| {
                        task_update_result(&manager, &task.name, "Migrated legacy task")
                            .map_err(|error| error.to_string())
                    })
                }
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

    pub(super) fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
        let result = self.receiver.as_ref().map(Receiver::try_recv);
        match result {
            Some(Ok(Ok(TaskCommandResult::Tasks {
                items,
                message,
                fallback_used,
            }))) => {
                let count = items.len();
                if fallback_used {
                    self.activity_tasks.record_sampled_session_warning(
                        "Scheduled Cleanup COM fallback",
                        "Task Scheduler COM enumeration failed; the read-only schtasks CSV fallback was used.",
                        1,
                    );
                }
                if let Some(message) = &message {
                    self.history_events.push((
                        crate::language::text(language, "scheduled_cleanup_history_action")
                            .to_owned(),
                        crate::language::text(language, "scheduled_cleanup_history_target")
                            .to_owned(),
                        task_notice(language, message),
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
                self.notice = message.map(|message| task_notice(language, &message));
                self.error = None;
                self.receiver = None;
                let summary = match self.activity_kind {
                    Some(TaskActivityKind::Refresh) => interpolate(
                        language,
                        "scheduled_cleanup_activity_tasks_loaded",
                        &[("count", count.to_string())],
                    ),
                    _ => crate::language::text(language, "scheduled_cleanup_activity_completed")
                        .to_owned(),
                };
                self.finish_activity(OperationStatus::Success, summary);
            }
            Some(Ok(Ok(TaskCommandResult::Applications(audit)))) => {
                let issues = audit.scan_error_count;
                let omitted = audit.omitted_count;
                let status = if issues > 0 || omitted > 0 {
                    OperationStatus::Partial
                } else {
                    OperationStatus::Success
                };
                let summary = interpolate(
                    language,
                    "scheduled_cleanup_activity_inventory_loaded",
                    &[
                        ("count", audit.entries.len().to_string()),
                        ("issues", issues.to_string()),
                        ("omitted", omitted.to_string()),
                    ],
                );
                self.uninstall_inventory = audit;
                self.uninstall_inventory_loaded = true;
                self.sync_uninstall_targets_from_selection();
                self.notice = Some(
                    crate::language::text(language, "scheduled_cleanup_uninstall_inventory_loaded")
                        .to_owned(),
                );
                self.error = None;
                self.receiver = None;
                self.finish_activity(status, summary);
            }
            Some(Ok(Ok(TaskCommandResult::Message(message)))) => {
                self.history_events.push((
                    crate::language::text(language, "scheduled_cleanup_history_action").to_owned(),
                    crate::language::text(language, "scheduled_cleanup_history_target").to_owned(),
                    task_notice(language, &message),
                ));
                self.notice = Some(task_notice(language, &message));
                self.error = None;
                self.receiver = None;
                self.finish_activity(
                    OperationStatus::Partial,
                    crate::language::text(language, "scheduled_cleanup_activity_refresh_failed")
                        .to_owned(),
                );
            }
            Some(Ok(Err(error))) => {
                let status = if self
                    .activity_kind
                    .is_some_and(TaskActivityKind::may_have_changed_state)
                {
                    OperationStatus::Unknown
                } else {
                    OperationStatus::Failure
                };
                let summary_key = if status == OperationStatus::Unknown {
                    "scheduled_cleanup_activity_unknown"
                } else {
                    "scheduled_cleanup_activity_failed"
                };
                self.error = Some(error);
                self.receiver = None;
                self.finish_activity(
                    status,
                    crate::language::text(language, summary_key).to_owned(),
                );
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                let status = if self
                    .activity_kind
                    .is_some_and(TaskActivityKind::may_have_changed_state)
                {
                    OperationStatus::Unknown
                } else {
                    OperationStatus::Failure
                };
                let summary_key = if status == OperationStatus::Unknown {
                    "scheduled_cleanup_activity_unknown"
                } else {
                    "scheduled_cleanup_activity_failed"
                };
                self.error = Some(
                    crate::language::text(language, "scheduled_cleanup_error_disconnected")
                        .to_owned(),
                );
                self.receiver = None;
                self.finish_activity(
                    status,
                    crate::language::text(language, summary_key).to_owned(),
                );
            }
            Some(Err(mpsc::TryRecvError::Empty)) => {
                context.request_repaint_after(Duration::from_millis(120));
            }
            None => {}
        }
    }

    fn finish_activity(&mut self, status: OperationStatus, summary: String) {
        self.activity_kind = None;
        if let Some(mut activity) = self.activity.take() {
            activity.finish(status, summary);
        }
    }
}

fn task_update_result(
    manager: &app_platform_windows::WindowsScheduledCleanupTaskManager,
    name: &str,
    action: &str,
) -> Result<TaskCommandResult, app_core::error::AppError> {
    match manager.list_with_fallback_marker() {
        Ok((items, fallback_used)) => Ok(TaskCommandResult::Tasks {
            items,
            message: Some(format!("{action}: {name}.")),
            fallback_used,
        }),
        Err(error) => Ok(TaskCommandResult::Message(format!(
            "Task operation completed, but refreshing the list failed: {error}"
        ))),
    }
}

fn parse_interval(value: &str, language: crate::language::Language) -> Result<u16, String> {
    value
        .trim()
        .parse::<u16>()
        .map_err(|_| crate::language::text(language, "scheduled_cleanup_error_interval").to_owned())
}

fn schedule_label(language: crate::language::Language, value: &str) -> &'static str {
    match value {
        "Weekly" => crate::language::text(language, "scheduled_cleanup_weekly"),
        "Hourly" => crate::language::text(language, "scheduled_cleanup_hourly"),
        "Minute" => crate::language::text(language, "scheduled_cleanup_every_minutes"),
        "Logon" => crate::language::text(language, "scheduled_cleanup_at_logon"),
        _ => crate::language::text(language, "scheduled_cleanup_daily"),
    }
}

fn weekday_label(
    language: crate::language::Language,
    value: ScheduledCleanupWeekday,
) -> &'static str {
    match value {
        ScheduledCleanupWeekday::Sunday => {
            crate::language::text(language, "scheduled_cleanup_sunday")
        }
        ScheduledCleanupWeekday::Monday => {
            crate::language::text(language, "scheduled_cleanup_monday")
        }
        ScheduledCleanupWeekday::Tuesday => {
            crate::language::text(language, "scheduled_cleanup_tuesday")
        }
        ScheduledCleanupWeekday::Wednesday => {
            crate::language::text(language, "scheduled_cleanup_wednesday")
        }
        ScheduledCleanupWeekday::Thursday => {
            crate::language::text(language, "scheduled_cleanup_thursday")
        }
        ScheduledCleanupWeekday::Friday => {
            crate::language::text(language, "scheduled_cleanup_friday")
        }
        ScheduledCleanupWeekday::Saturday => {
            crate::language::text(language, "scheduled_cleanup_saturday")
        }
    }
}

fn nonempty<'a>(value: &'a str, language: crate::language::Language) -> &'a str {
    if value.trim().is_empty() {
        crate::language::text(language, "scheduled_cleanup_unknown")
    } else {
        value
    }
}

fn last_run_label(language: crate::language::Language, value: &str) -> String {
    match value {
        "尚未运行" => crate::language::text(language, "scheduled_cleanup_never_run").to_owned(),
        "未知" => crate::language::text(language, "scheduled_cleanup_unknown").to_owned(),
        value => value.to_owned(),
    }
}

fn interpolate(
    language: crate::language::Language,
    key: &str,
    replacements: &[(&str, String)],
) -> String {
    let template = crate::language::text(language, key);
    let mut output = String::with_capacity(template.len());
    let mut remaining = template;
    while let Some(start) = remaining.find('{') {
        output.push_str(&remaining[..start]);
        let Some(end) = remaining[start + 1..].find('}') else {
            output.push_str(&remaining[start..]);
            return output;
        };
        let key_end = start + 1 + end;
        let name = &remaining[start + 1..key_end];
        if let Some((_, value)) = replacements
            .iter()
            .find(|(candidate, _)| *candidate == name)
        {
            output.push_str(value);
        } else {
            output.push_str(&remaining[start..=key_end]);
        }
        remaining = &remaining[key_end + 1..];
    }
    output.push_str(remaining);
    output
}

fn task_notice(language: crate::language::Language, message: &str) -> String {
    for (prefix, key) in [
        ("Created or updated: ", "scheduled_cleanup_result_created"),
        (
            "Migrated legacy task: ",
            "scheduled_cleanup_result_migrated",
        ),
        (
            "Deleted task; existing logs were retained: ",
            "scheduled_cleanup_result_deleted",
        ),
        (
            "Triggered task; its log will be written after it runs: ",
            "scheduled_cleanup_result_triggered",
        ),
    ] {
        if let Some(name) = message
            .strip_prefix(prefix)
            .and_then(|message| message.strip_suffix('.'))
        {
            return interpolate(language, key, &[("name", name.to_owned())]);
        }
    }
    if let Some(error) =
        message.strip_prefix("Task operation completed, but refreshing the list failed: ")
    {
        return interpolate(
            language,
            "scheduled_cleanup_result_refresh_failed",
            &[("error", error.to_owned())],
        );
    }
    message.to_owned()
}

fn scheduled_cleanup_state(language: crate::language::Language, state: &str) -> String {
    let key = match state {
        "Disabled" => "scheduled_cleanup_state_disabled",
        "Queued" => "scheduled_cleanup_state_queued",
        "Ready" => "scheduled_cleanup_state_ready",
        "Running" => "scheduled_cleanup_state_running",
        "Unknown" => "scheduled_cleanup_unknown",
        _ => return state.to_owned(),
    };
    crate::language::text(language, key).to_owned()
}

fn localize_scheduled_cleanup_schedule(
    language: crate::language::Language,
    schedule: &str,
) -> String {
    schedule
        .split('；')
        .map(|trigger| localize_scheduled_cleanup_trigger(language, trigger))
        .collect::<Vec<_>>()
        .join(if language == crate::language::Language::English {
            "; "
        } else {
            "；"
        })
}

fn localize_scheduled_cleanup_trigger(
    language: crate::language::Language,
    schedule: &str,
) -> String {
    let mut parts = schedule.split(" · ").collect::<Vec<_>>();
    let base = if parts.is_empty() {
        ""
    } else {
        parts.remove(0)
    };
    let mut localized = match base {
        "一次性" => {
            crate::language::text(language, "scheduled_cleanup_schedule_once").to_owned()
        }
        "每月（日期规则未展开）" => {
            crate::language::text(language, "scheduled_cleanup_schedule_monthly").to_owned()
        }
        "每月按星期（周次规则未展开）" => {
            crate::language::text(language, "scheduled_cleanup_schedule_monthly_weekday").to_owned()
        }
        "系统空闲时" => {
            crate::language::text(language, "scheduled_cleanup_schedule_idle").to_owned()
        }
        "任务注册时" => {
            crate::language::text(language, "scheduled_cleanup_schedule_registered").to_owned()
        }
        "系统启动时" => {
            crate::language::text(language, "scheduled_cleanup_schedule_boot").to_owned()
        }
        "用户登录时" => {
            crate::language::text(language, "scheduled_cleanup_schedule_logon").to_owned()
        }
        "系统事件触发（筛选规则未展开）" => {
            crate::language::text(language, "scheduled_cleanup_schedule_event").to_owned()
        }
        "会话状态变化（类型未展开）" => {
            crate::language::text(language, "scheduled_cleanup_schedule_session_change").to_owned()
        }
        "无触发器" => {
            crate::language::text(language, "scheduled_cleanup_schedule_no_trigger").to_owned()
        }
        value => {
            if let Some(trigger_type) = value
                .strip_prefix("未知触发器类型 (")
                .and_then(|value| value.strip_suffix(')'))
            {
                interpolate(
                    language,
                    "scheduled_cleanup_schedule_unknown_trigger",
                    &[("type", trigger_type.to_owned())],
                )
            } else if let Some(rest) = value.strip_prefix("每 ") {
                let Some((interval, unit)) = rest.split_once(' ') else {
                    return schedule.to_owned();
                };
                let (key, unit_key) = match unit {
                    "天" => ("scheduled_cleanup_schedule_every_days", None),
                    "周" => (
                        "scheduled_cleanup_schedule_every_weeks",
                        Some("scheduled_cleanup_schedule_weekdays"),
                    ),
                    _ => return schedule.to_owned(),
                };
                let mut replacements = vec![("interval", interval.to_owned())];
                if let Some(weekdays_key) = unit_key {
                    let days = parts
                        .first()
                        .copied()
                        .unwrap_or_default()
                        .split('、')
                        .map(|day| scheduled_cleanup_weekday(language, day))
                        .collect::<Vec<_>>();
                    if !parts.is_empty() {
                        parts.remove(0);
                    }
                    replacements.push((
                        "days",
                        days.join(if language == crate::language::Language::English {
                            ", "
                        } else {
                            "、"
                        }),
                    ));
                    interpolate(language, weekdays_key, &replacements)
                } else {
                    interpolate(language, key, &replacements)
                }
            } else {
                return schedule.to_owned();
            }
        }
    };
    for detail in parts {
        if let Some(interval) = detail.strip_prefix("重复间隔 ") {
            localized.push_str(" · ");
            localized.push_str(&interpolate(
                language,
                "scheduled_cleanup_schedule_repetition",
                &[("interval", interval.to_owned())],
            ));
        } else {
            localized.push_str(" · ");
            localized.push_str(&interpolate(
                language,
                "scheduled_cleanup_schedule_start_boundary",
                &[("value", detail.to_owned())],
            ));
        }
    }
    localized
}

fn scheduled_cleanup_weekday(language: crate::language::Language, day: &str) -> String {
    let key = match day {
        "周日" => "scheduled_cleanup_sunday",
        "周一" => "scheduled_cleanup_monday",
        "周二" => "scheduled_cleanup_tuesday",
        "周三" => "scheduled_cleanup_wednesday",
        "周四" => "scheduled_cleanup_thursday",
        "周五" => "scheduled_cleanup_friday",
        "周六" => "scheduled_cleanup_saturday",
        _ => return day.to_owned(),
    };
    crate::language::text(language, key).to_owned()
}

fn localize_scheduled_cleanup_message(
    language: crate::language::Language,
    message: &str,
) -> String {
    let text = |key| crate::language::text(language, key);
    for (original, key) in [
        ("定时清理任务名包含不支持的字符。", "scheduled_cleanup_error_name_characters"),
        ("定时清理任务名不能超过 256 个字符。", "scheduled_cleanup_error_name_length"),
        ("定时清理触发时间必须使用 HH:MM。", "scheduled_cleanup_error_time_format"),
        ("定时清理触发时间必须是有效的 HH:MM。", "scheduled_cleanup_error_time_invalid"),
        ("至少需要选择一个定时清理功能。", "scheduled_cleanup_error_select_feature"),
        ("定时任务包含尚未迁移的清理功能。", "scheduled_cleanup_error_unmigrated_feature"),
        ("所选任务不是可识别的旧版 C Cleaner Plus 定时清理命令，拒绝迁移。", "scheduled_cleanup_error_legacy_unrecognized"),
        ("无法安全解析旧版任务功能。", "scheduled_cleanup_error_legacy_features"),
        ("迁移任务的功能与旧任务不一致。请刷新并按旧任务功能重新选择后再试。", "scheduled_cleanup_error_legacy_feature_mismatch"),
        ("迁移任务的删除方式与旧任务不一致。请重新选择旧任务显示的删除方式后再试。", "scheduled_cleanup_error_legacy_mode_mismatch"),
        ("旧任务缺少卸载目标预设，拒绝迁移。", "scheduled_cleanup_error_legacy_missing_targets"),
        ("旧任务卸载目标为空或存在无法识别的项目，拒绝迁移。", "scheduled_cleanup_error_legacy_invalid_targets"),
        ("同名任务不是由当前 Rust CLI 创建的，拒绝覆盖旧版或其他程序的任务。", "scheduled_cleanup_error_not_owned"),
        ("找不到可迁移的旧版计划任务，拒绝创建替代任务。", "scheduled_cleanup_error_legacy_missing"),
        ("找不到所选 C Cleaner Plus 计划任务。", "scheduled_cleanup_error_task_missing"),
        ("只允许运行当前 Rust ScheduledCleanup 任务。旧版、回收站模式或外部任务请先迁移或重新创建；无法安全映射的任务不会从 Rust UI 触发。", "scheduled_cleanup_error_run_unverified"),
        ("无法确定用户的本地应用数据目录。", "scheduled_cleanup_error_local_app_data"),
        ("计划清理任务路径缺少根目录前缀。", "scheduled_cleanup_error_task_path"),
        ("计划任务路径格式无效。", "scheduled_cleanup_error_task_path_invalid"),
        ("计划任务路径包含无效目录段。", "scheduled_cleanup_error_task_path_invalid"),
        ("计划清理任务缺少已验证的 Rust 命令。", "scheduled_cleanup_error_missing_verified_command"),
        ("计划清理任务路径在复核期间发生变化，拒绝运行。", "scheduled_cleanup_error_task_path_changed"),
        ("计划清理日志文件名无效。", "scheduled_cleanup_error_log_filename"),
        ("计划清理日志不是普通文件。", "scheduled_cleanup_error_log_type"),
        ("计划清理日志超过 2 MiB，只读预览已停止。", "scheduled_cleanup_error_log_limit"),
        ("计划清理日志在读取期间超过 2 MiB，只读预览已停止。", "scheduled_cleanup_error_log_limit"),
        ("C Cleaner Plus 计划任务仅支持 Windows。", "scheduled_cleanup_error_windows_only"),
        ("创建或删除 C Cleaner Plus 计划任务需要以管理员身份运行。", "scheduled_cleanup_error_admin"),
        ("无法通过 Windows API 获取系统目录。", "scheduled_cleanup_error_system_directory"),
        ("Rust 程序路径缺少父目录。", "scheduled_cleanup_error_rust_parent"),
        ("计划清理任务操作意外停止。", "scheduled_cleanup_error_disconnected"),
        ("计划清理任务当前未启用，拒绝立即运行。", "scheduled_cleanup_error_task_disabled"),
        ("计划清理任务必须恰好包含一个操作，拒绝运行。", "scheduled_cleanup_error_action_count"),
        ("计划清理任务包含非 Exec 操作，拒绝运行。", "scheduled_cleanup_error_action_type"),
        ("计划清理任务工作目录不是空值，拒绝运行。", "scheduled_cleanup_error_working_directory"),
        ("计划清理任务命令在复核期间发生变化，拒绝运行。", "scheduled_cleanup_error_command_changed"),
        ("计划清理任务程序路径为空或超过验证上限，拒绝运行。", "scheduled_cleanup_error_program_path_invalid"),
        ("计划清理任务程序路径超过验证上限，拒绝运行。", "scheduled_cleanup_error_program_path_limit"),
        ("计划清理任务参数超过验证上限，拒绝运行。", "scheduled_cleanup_error_arguments_limit"),
        ("计划清理任务账户与当前进程用户 SID 不匹配，拒绝运行。", "scheduled_cleanup_error_account_mismatch"),
        ("计划清理任务登录类型不是 InteractiveToken，拒绝运行。", "scheduled_cleanup_error_logon_type"),
        ("计划清理任务运行级别不是 HighestAvailable，拒绝运行。", "scheduled_cleanup_error_run_level"),
        ("计划清理任务不允许手动启动，拒绝运行。", "scheduled_cleanup_error_run_disabled"),
        ("计划任务操作已取消；未修改任务。", "scheduled_cleanup_error_cancelled"),
    ] {
        if message == original {
            return text(key).to_owned();
        }
    }
    if let Some(rest) = message.strip_prefix("定时清理间隔必须在 ") {
        if let Some((minimum, maximum)) = rest
            .strip_suffix(" 之间。")
            .and_then(|range| range.split_once(" 到 "))
        {
            return interpolate(
                language,
                "scheduled_cleanup_error_interval_range",
                &[
                    ("minimum", minimum.to_owned()),
                    ("maximum", maximum.to_owned()),
                ],
            );
        }
    }
    for (prefix, key) in [
        (
            "创建计划清理日志目录失败：",
            "scheduled_cleanup_error_create_log_directory",
        ),
        (
            "读取计划清理日志目录失败：",
            "scheduled_cleanup_error_read_log_directory",
        ),
        (
            "读取计划清理日志条目失败：",
            "scheduled_cleanup_error_read_log_entry",
        ),
        (
            "读取计划清理日志信息失败：",
            "scheduled_cleanup_error_read_log_metadata",
        ),
        ("读取计划清理日志失败：", "scheduled_cleanup_error_read_log"),
        (
            "读取计划清理任务列表失败：",
            "scheduled_cleanup_error_read_tasks",
        ),
        (
            "无法确定 Rust 程序路径：",
            "scheduled_cleanup_error_current_executable",
        ),
        (
            "无法启动 Windows 计划任务工具：",
            "scheduled_cleanup_error_start_scheduler",
        ),
        (
            "计划任务已创建或更新，但保存其 Rust 预设失败：",
            "scheduled_cleanup_error_save_preset",
        ),
        (
            "计划任务已删除，但清理对应预设失败：",
            "scheduled_cleanup_error_delete_preset",
        ),
        ("打开计划任务失败：", "scheduled_cleanup_error_open_task"),
        (
            "打开待删除计划任务失败：",
            "scheduled_cleanup_error_open_task",
        ),
        (
            "打开计划任务目录失败：",
            "scheduled_cleanup_error_open_task_folder",
        ),
        ("删除计划任务失败：", "scheduled_cleanup_error_delete_task"),
        (
            "立即运行计划清理任务失败：",
            "scheduled_cleanup_error_run_task",
        ),
        (
            "无法确认计划清理任务 Exec 操作：",
            "scheduled_cleanup_error_verify_exec",
        ),
    ] {
        if let Some(detail) = message.strip_prefix(prefix) {
            return interpolate(language, key, &[("detail", detail.to_owned())]);
        }
    }
    if let Some(path) = message.strip_prefix("未找到同目录的 Rust CLI：") {
        let path = path.strip_suffix('。').unwrap_or(path);
        return interpolate(
            language,
            "scheduled_cleanup_error_cli_missing",
            &[("path", path.to_owned())],
        );
    }
    if let Some(rest) = message.strip_prefix("打开计划清理日志目录失败（ShellExecute 返回 ")
    {
        if let Some(code) = rest.strip_suffix("）。") {
            return interpolate(
                language,
                "scheduled_cleanup_error_open_log_folder",
                &[("code", code.to_owned())],
            );
        }
    }
    if let Some(rest) = message.strip_prefix("检查计划清理日志路径失败：") {
        if let Some((path, detail)) = rest.rsplit_once('：') {
            return interpolate(
                language,
                "scheduled_cleanup_error_check_log_path",
                &[("path", path.to_owned()), ("detail", detail.to_owned())],
            );
        }
    }
    if let Some(path) = message.strip_prefix("计划清理日志路径包含重解析点：") {
        return interpolate(
            language,
            "scheduled_cleanup_error_log_reparse_path",
            &[("path", path.to_owned())],
        );
    }
    if let Some(rest) = message.strip_prefix("Windows 计划任务操作失败（退出码 ") {
        if let Some((code, detail)) = rest.split_once("）：") {
            return interpolate(
                language,
                "scheduled_cleanup_error_scheduler_command",
                &[
                    ("code", code.to_owned()),
                    ("detail", detail.trim().to_owned()),
                ],
            );
        }
    }
    if let Some(error) =
        message.strip_prefix("Task operation completed, but refreshing the list failed: ")
    {
        return task_notice(
            language,
            &format!("Task operation completed, but refreshing the list failed: {error}"),
        );
    }
    message.to_owned()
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
