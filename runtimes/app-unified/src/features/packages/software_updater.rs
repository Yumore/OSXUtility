use crate::{loading, material_card};
use app_core::kudu_config::{resolve_settings_for_locale, KuduSettingsProvider};
use app_core::kudu_software_updater::{
    partition_ignored_apps, software_app_key, KuduSoftwareUpdaterProvider, SoftwarePackageManager,
    SoftwareUpdateBatchReceipt, SoftwareUpdateProgress, SoftwareUpdateRequestItem,
    SoftwareUpdateRunResult, SoftwareUpdateSeverity, SoftwareUpdaterPreferences, UpdatableSoftware,
    WINDOWS_SOFTWARE_MANAGERS,
};
use app_material::ThemeMode;
use eframe::egui;
use std::sync::{mpsc, Arc};
use std::time::Instant;

type CheckResult = Result<app_core::kudu_software_updater::SoftwareUpdateCheckResult, String>;
type UpdateResult = Result<SoftwareUpdateRunResult, String>;

enum WorkerMessage {
    Checked(CheckResult),
    Progress(SoftwareUpdateProgress),
    Updated(UpdateResult),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SeverityFilter {
    All,
    Major,
    Minor,
    Patch,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SortField {
    Name,
    Severity,
    Source,
}

pub struct SoftwareUpdaterPanel {
    provider: Arc<dyn KuduSoftwareUpdaterProvider>,
    settings: Arc<dyn KuduSettingsProvider>,
    preferences: SoftwareUpdaterPreferences,
    preferences_error: Option<String>,
    pending_preferences: Option<SoftwareUpdaterPreferences>,
    preferences_receiver: Option<mpsc::Receiver<Result<(), String>>>,
    default_manager: Option<SoftwarePackageManager>,
    apps: Vec<UpdatableSoftware>,
    ignored_apps: Vec<UpdatableSoftware>,
    up_to_date: Vec<app_core::kudu_software_updater::UpToDateSoftware>,
    managers: Vec<app_core::kudu_software_updater::SoftwarePackageManagerStatus>,
    has_checked: bool,
    loading: bool,
    updating: bool,
    confirmation_open: bool,
    show_ignored: bool,
    show_up_to_date: bool,
    search: String,
    severity_filter: SeverityFilter,
    sort_field: SortField,
    sort_descending: bool,
    error: Option<String>,
    update_result: Option<SoftwareUpdateRunResult>,
    progress: Option<SoftwareUpdateProgress>,
    pending_items: Vec<SoftwareUpdateRequestItem>,
    active_apps: Vec<UpdatableSoftware>,
    update_started_at: Option<Instant>,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    completed_update: Option<SoftwareUpdateBatchReceipt>,
}

impl SoftwareUpdaterPanel {
    pub fn new(
        provider: Arc<dyn KuduSoftwareUpdaterProvider>,
        settings: Arc<dyn KuduSettingsProvider>,
    ) -> Self {
        let (preferences, preferences_error) = load_preferences(settings.as_ref());
        Self {
            provider,
            settings,
            preferences,
            preferences_error,
            pending_preferences: None,
            preferences_receiver: None,
            default_manager: None,
            apps: Vec::new(),
            ignored_apps: Vec::new(),
            up_to_date: Vec::new(),
            managers: Vec::new(),
            has_checked: false,
            loading: false,
            updating: false,
            confirmation_open: false,
            show_ignored: false,
            show_up_to_date: false,
            search: String::new(),
            severity_filter: SeverityFilter::All,
            sort_field: SortField::Name,
            sort_descending: false,
            error: None,
            update_result: None,
            progress: None,
            pending_items: Vec::new(),
            active_apps: Vec::new(),
            update_started_at: None,
            receiver: None,
            completed_update: None,
        }
    }

    pub fn set_default_manager(&mut self, manager: Option<SoftwarePackageManager>) {
        self.default_manager = manager;
    }

    pub fn is_busy(&self) -> bool {
        self.loading || self.updating
    }

    pub fn poll(&mut self, context: &egui::Context) {
        self.poll_preferences(context);
        self.poll_worker(context);
    }

    pub fn take_completed_update(&mut self) -> Option<SoftwareUpdateBatchReceipt> {
        self.completed_update.take()
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        host_busy: bool,
    ) {
        let text = |key| crate::language::text(language, key);
        if self.is_busy() || self.preferences_receiver.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(120));
        }

        material_card(ui, theme, |ui| {
            ui.heading(text("software_updater_title"));
            ui.label(text("software_updater_description"));

            let busy = host_busy || self.is_busy() || self.preferences_receiver.is_some();
            ui.horizontal_wrapped(|ui| {
                let check_label = if self.has_checked {
                    text("software_updater_rescan")
                } else {
                    text("software_updater_check")
                };
                if ui
                    .add_enabled(!busy, egui::Button::new(check_label))
                    .clicked()
                {
                    self.start_check(language);
                }
                ui.separator();
                ui.label(text("software_updater_managers"));
                for manager in WINDOWS_SOFTWARE_MANAGERS {
                    let mut enabled = self.preferences.enabled_managers.contains(&manager);
                    let available = self
                        .managers
                        .iter()
                        .find(|status| status.name == manager)
                        .map(|status| status.available);
                    let label = if available == Some(false) {
                        format!(
                            "{} · {}",
                            manager.label(),
                            text("software_updater_manager_not_installed")
                        )
                    } else {
                        manager.label().to_owned()
                    };
                    if ui
                        .add_enabled(
                            !busy && self.default_manager.is_none(),
                            egui::Checkbox::new(&mut enabled, label),
                        )
                        .changed()
                    {
                        self.toggle_manager(manager, enabled, language);
                    }
                }
            });

            if self.default_manager.is_some() {
                ui.small(
                    text("software_updater_default_manager").replace(
                        "{manager}",
                        self.default_manager
                            .map_or("", SoftwarePackageManager::label),
                    ),
                );
            }
            if self.preferences_receiver.is_some() {
                loading(ui, text("software_updater_saving_preferences"));
            }
            if let Some(error) = &self.preferences_error {
                ui.colored_label(
                    app_material::error(),
                    if error.is_empty() {
                        text("software_updater_settings_failed")
                    } else {
                        error
                    },
                );
            }
            if let Some(error) = &self.error {
                ui.colored_label(
                    app_material::error(),
                    if error.is_empty() {
                        text("software_updater_task_stopped")
                    } else {
                        error
                    },
                );
            }
            if self.loading {
                loading(ui, text("software_updater_scanning"));
            }
            if self.updating {
                if let Some(progress) = &self.progress {
                    let label = text("software_updater_progress")
                        .replace("{current}", &progress.current.to_string())
                        .replace("{total}", &progress.total.to_string())
                        .replace("{name}", &progress.current_app)
                        .replace("{percent}", &progress.percent.to_string());
                    loading(ui, &label);
                } else {
                    loading(ui, text("software_updater_updating"));
                }
            }

            for manager in &self.managers {
                if let Some(error) = &manager.error {
                    ui.colored_label(
                        app_material::warning(),
                        format!("{} · {error}", manager.name.label()),
                    );
                }
            }
            if self.has_checked
                && self.error.is_none()
                && !self.managers.iter().any(|manager| manager.available)
            {
                ui.colored_label(app_material::warning(), text("software_updater_no_manager"));
            }
            if self.preferences.ignored_ids.len() >= 10_000 {
                ui.small(text("software_updater_ignore_limit"));
            }
            self.render_update_result(ui, language);

            if self.has_checked {
                let major = self
                    .apps
                    .iter()
                    .filter(|app| app.severity == SoftwareUpdateSeverity::Major)
                    .count();
                let minor = self
                    .apps
                    .iter()
                    .filter(|app| app.severity == SoftwareUpdateSeverity::Minor)
                    .count();
                let patch = self
                    .apps
                    .iter()
                    .filter(|app| app.severity == SoftwareUpdateSeverity::Patch)
                    .count();
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        text("software_updater_update_counts")
                            .replace("{count}", &self.apps.len().to_string()),
                    );
                    ui.separator();
                    ui.label(text("software_updater_major").replace("{count}", &major.to_string()));
                    ui.label(text("software_updater_minor").replace("{count}", &minor.to_string()));
                    ui.label(text("software_updater_patch").replace("{count}", &patch.to_string()));
                });
            }

            ui.horizontal_wrapped(|ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search)
                            .hint_text(text("software_updater_search_hint")),
                    );
                    egui::ComboBox::from_id_salt("software_updater_severity")
                        .selected_text(severity_filter_label(self.severity_filter, language))
                        .show_ui(ui, |ui| {
                            for filter in [
                                SeverityFilter::All,
                                SeverityFilter::Major,
                                SeverityFilter::Minor,
                                SeverityFilter::Patch,
                            ] {
                                ui.selectable_value(
                                    &mut self.severity_filter,
                                    filter,
                                    severity_filter_label(filter, language),
                                );
                            }
                        });
                    egui::ComboBox::from_id_salt("software_updater_sort")
                        .selected_text(sort_field_label(self.sort_field, language))
                        .show_ui(ui, |ui| {
                            for field in [SortField::Name, SortField::Severity, SortField::Source] {
                                ui.selectable_value(
                                    &mut self.sort_field,
                                    field,
                                    sort_field_label(field, language),
                                );
                            }
                        });
                });
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(sort_direction_label(self.sort_descending, language)),
                    )
                    .clicked()
                {
                    self.sort_descending = !self.sort_descending;
                }
            });

            if !self.apps.is_empty() {
                let all_selected = self.apps.iter().all(|app| app.selected);
                let selected_count = self.apps.iter().filter(|app| app.selected).count();
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            !busy,
                            egui::Button::new(if all_selected {
                                text("software_updater_deselect_all")
                            } else {
                                text("software_updater_select_all")
                            }),
                        )
                        .clicked()
                    {
                        for app in &mut self.apps {
                            app.selected = !all_selected;
                        }
                    }
                    if ui
                        .add_enabled(
                            !busy && selected_count > 0,
                            egui::Button::new(
                                text("software_updater_update_selected")
                                    .replace("{count}", &selected_count.to_string()),
                            ),
                        )
                        .clicked()
                    {
                        self.request_update(&self.apps.clone());
                    }
                });
            }

            self.render_update_apps(ui, theme, language, busy);
            self.render_ignored(ui, language, busy);
            self.render_up_to_date(ui, language);
        });

        if self.confirmation_open {
            self.render_confirmation(ui.ctx(), language, host_busy);
        }
    }

    fn render_update_apps(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        busy: bool,
    ) {
        if !self.has_checked || self.loading {
            return;
        }
        let query = self.search.trim().to_lowercase();
        let mut apps = self
            .apps
            .iter()
            .filter(|app| match self.severity_filter {
                SeverityFilter::All => true,
                SeverityFilter::Major => app.severity == SoftwareUpdateSeverity::Major,
                SeverityFilter::Minor => app.severity == SoftwareUpdateSeverity::Minor,
                SeverityFilter::Patch => app.severity == SoftwareUpdateSeverity::Patch,
            })
            .filter(|app| {
                query.is_empty()
                    || app.name.to_lowercase().contains(&query)
                    || app.id.to_lowercase().contains(&query)
            })
            .cloned()
            .collect::<Vec<_>>();
        apps.sort_by(|left, right| {
            let order = match self.sort_field {
                SortField::Name => left.name.to_lowercase().cmp(&right.name.to_lowercase()),
                SortField::Severity => left.severity.rank().cmp(&right.severity.rank()),
                SortField::Source => left.source.to_lowercase().cmp(&right.source.to_lowercase()),
            };
            if self.sort_descending {
                order.reverse()
            } else {
                order
            }
        });
        if apps.is_empty() {
            if self.apps.is_empty() && self.ignored_apps.is_empty() {
                if self.managers.iter().any(|manager| manager.available)
                    && !self.managers.iter().any(|manager| manager.error.is_some())
                {
                    ui.colored_label(
                        app_material::success(),
                        crate::language::text(language, "software_updater_no_updates"),
                    );
                }
            } else {
                ui.label(crate::language::text(
                    language,
                    "software_updater_no_matches",
                ));
            }
            return;
        }
        let mut requested = None;
        let mut ignore = None;
        egui::ScrollArea::vertical()
            .id_salt("software_updater_results")
            .max_height(460.0)
            .show(ui, |ui| {
                for app in apps {
                    material_card(ui, theme, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let mut selected = app.selected;
                            if ui
                                .add_enabled(!busy, egui::Checkbox::new(&mut selected, ""))
                                .changed()
                            {
                                if let Some(current) = self.apps.iter_mut().find(|current| {
                                    current.id == app.id && current.source == app.source
                                }) {
                                    current.selected = selected;
                                }
                            }
                            ui.vertical(|ui| {
                                ui.strong(&app.name);
                                ui.small(format!(
                                    "{} · {} → {}",
                                    app.id, app.current_version, app.available_version
                                ));
                            });
                            ui.label(severity_label(app.severity, language));
                            ui.small(&app.source);
                            if ui
                                .add_enabled(
                                    !busy,
                                    egui::Button::new(crate::language::text(
                                        language,
                                        "software_updater_update_one",
                                    )),
                                )
                                .clicked()
                            {
                                requested = Some(app.clone());
                            }
                            if ui
                                .add_enabled(
                                    !busy,
                                    egui::Button::new(crate::language::text(
                                        language,
                                        "software_updater_ignore",
                                    )),
                                )
                                .clicked()
                            {
                                ignore = Some(app.clone());
                            }
                        });
                    });
                }
            });
        if let Some(app) = requested {
            self.request_update(std::slice::from_ref(&app));
        }
        if let Some(app) = ignore {
            if self.preferences.ignored_ids.len() < 10_000 {
                self.preferences.ignore(&app.source, &app.id);
                self.ignored_apps.push(app.clone());
                self.apps
                    .retain(|current| current.id != app.id || current.source != app.source);
                self.save_preferences();
            }
        }
    }

    fn render_ignored(
        &mut self,
        ui: &mut egui::Ui,
        language: crate::language::Language,
        busy: bool,
    ) {
        if self.ignored_apps.is_empty() {
            return;
        }
        let title = crate::language::text(language, "software_updater_ignored")
            .replace("{count}", &self.ignored_apps.len().to_string());
        if ui
            .button(if self.show_ignored {
                format!("▾ {title}")
            } else {
                format!("▸ {title}")
            })
            .clicked()
        {
            self.show_ignored = !self.show_ignored;
        }
        if !self.show_ignored {
            return;
        }
        let mut restore = None;
        for app in &self.ignored_apps {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "{} · {} · {} → {}",
                    app.name, app.source, app.current_version, app.available_version
                ));
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(crate::language::text(
                            language,
                            "software_updater_unignore",
                        )),
                    )
                    .clicked()
                {
                    restore = Some(app.clone());
                }
            });
        }
        if let Some(app) = restore {
            self.preferences.unignore(&app.source, &app.id);
            self.ignored_apps
                .retain(|current| current.id != app.id || current.source != app.source);
            self.apps.push(app);
            self.save_preferences();
        }
    }

    fn render_up_to_date(&mut self, ui: &mut egui::Ui, language: crate::language::Language) {
        if self.up_to_date.is_empty() {
            return;
        }
        let title = crate::language::text(language, "software_updater_up_to_date")
            .replace("{count}", &self.up_to_date.len().to_string());
        if ui
            .button(if self.show_up_to_date {
                format!("▾ {title}")
            } else {
                format!("▸ {title}")
            })
            .clicked()
        {
            self.show_up_to_date = !self.show_up_to_date;
        }
        if self.show_up_to_date {
            for app in &self.up_to_date {
                ui.small(format!("{} · {} · {}", app.name, app.version, app.source));
            }
        }
    }

    fn render_update_result(&self, ui: &mut egui::Ui, language: crate::language::Language) {
        if let Some(result) = &self.update_result {
            ui.colored_label(
                if result.failed == 0 {
                    app_material::success()
                } else {
                    app_material::warning()
                },
                crate::language::text(language, "software_updater_result")
                    .replace("{succeeded}", &result.succeeded.to_string())
                    .replace("{failed}", &result.failed.to_string()),
            );
            for failure in &result.errors {
                ui.colored_label(
                    app_material::error(),
                    format!("{} · {}", failure.name, failure.reason),
                );
                for command in &failure.suggested_commands {
                    ui.small(
                        crate::language::text(language, "software_updater_manual_command")
                            .replace("{command}", command),
                    );
                }
            }
        }
    }

    fn render_confirmation(
        &mut self,
        context: &egui::Context,
        language: crate::language::Language,
        host_busy: bool,
    ) {
        let mut open = true;
        egui::Window::new(crate::language::text(
            language,
            "software_updater_confirm_title",
        ))
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(context, |ui| {
            ui.label(
                crate::language::text(language, "software_updater_confirm_prompt")
                    .replace("{count}", &self.pending_items.len().to_string()),
            );
            ui.small(crate::language::text(
                language,
                "software_updater_confirm_note",
            ));
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !host_busy && !self.is_busy(),
                        egui::Button::new(crate::language::text(
                            language,
                            "software_updater_start",
                        )),
                    )
                    .clicked()
                {
                    self.confirmation_open = false;
                    self.start_update(host_busy);
                }
                if ui
                    .button(crate::language::text(language, "cancel"))
                    .clicked()
                {
                    self.confirmation_open = false;
                    self.pending_items.clear();
                }
            });
        });
        if !open {
            self.confirmation_open = false;
            self.pending_items.clear();
        }
    }

    fn start_check(&mut self, language: crate::language::Language) {
        if self.is_busy() {
            return;
        }
        self.error = None;
        self.update_result = None;
        self.apps.clear();
        self.ignored_apps.clear();
        self.up_to_date.clear();
        self.managers.clear();
        let managers = match self.default_manager {
            Some(manager)
                if self
                    .preferences
                    .normalized_windows_managers()
                    .contains(&manager) =>
            {
                vec![manager]
            }
            Some(manager) => {
                self.error = Some(
                    crate::language::text(language, "software_updater_default_disabled")
                        .replace("{manager}", manager.label()),
                );
                self.has_checked = true;
                return;
            }
            None => self.preferences.normalized_windows_managers(),
        };
        self.loading = true;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        std::thread::spawn(move || {
            let result = provider
                .check_for_updates(
                    &managers,
                    &app_core::cancellation::CancellationToken::default(),
                )
                .map_err(|error| error.to_string());
            let _ = sender.send(WorkerMessage::Checked(result));
        });
    }

    fn request_update(&mut self, apps: &[UpdatableSoftware]) {
        self.pending_items = apps
            .iter()
            .map(|app| SoftwareUpdateRequestItem {
                id: app.id.clone(),
                source: app.source.clone(),
            })
            .collect();
        self.confirmation_open = !self.pending_items.is_empty();
    }

    fn start_update(&mut self, host_busy: bool) {
        if host_busy || self.is_busy() || self.pending_items.is_empty() {
            return;
        }
        self.updating = true;
        self.progress = None;
        self.update_result = None;
        self.error = None;
        self.active_apps = self
            .apps
            .iter()
            .filter(|app| {
                self.pending_items
                    .iter()
                    .any(|item| item.id == app.id && item.source == app.source)
            })
            .cloned()
            .collect();
        self.update_started_at = Some(Instant::now());
        let items = self.pending_items.clone();
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        std::thread::spawn(move || {
            let progress_sender = sender.clone();
            let mut on_progress = move |progress| {
                let _ = progress_sender.send(WorkerMessage::Progress(progress));
            };
            let result = provider
                .update_selected(
                    &items,
                    &app_core::cancellation::CancellationToken::default(),
                    &mut on_progress,
                )
                .map_err(|error| error.to_string());
            let _ = sender.send(WorkerMessage::Updated(result));
        });
    }

    fn poll_worker(&mut self, context: &egui::Context) {
        let Some(receiver) = &self.receiver else {
            return;
        };
        let mut messages = Vec::new();
        let disconnected = loop {
            match receiver.try_recv() {
                Ok(message) => messages.push(message),
                Err(mpsc::TryRecvError::Empty) => break false,
                Err(mpsc::TryRecvError::Disconnected) => break true,
            }
        };
        if messages.is_empty() && self.is_busy() {
            context.request_repaint_after(std::time::Duration::from_millis(120));
        }
        for message in messages {
            match message {
                WorkerMessage::Checked(Ok(result)) => {
                    let (apps, ignored) = partition_ignored_apps(result.apps, &self.preferences);
                    self.apps = apps;
                    self.ignored_apps = ignored;
                    self.up_to_date = result.up_to_date;
                    self.managers = result.managers;
                    self.has_checked = true;
                    self.loading = false;
                }
                WorkerMessage::Checked(Err(error)) => {
                    self.error = Some(error);
                    self.has_checked = true;
                    self.loading = false;
                }
                WorkerMessage::Progress(progress) => self.progress = Some(progress),
                WorkerMessage::Updated(Ok(result)) => {
                    self.remove_successfully_updated(&result);
                    self.completed_update = Some(SoftwareUpdateBatchReceipt {
                        apps: std::mem::take(&mut self.active_apps),
                        result: result.clone(),
                        elapsed_milliseconds: self
                            .update_started_at
                            .take()
                            .map_or(0, |started| started.elapsed().as_millis()),
                    });
                    self.update_result = Some(result);
                    self.pending_items.clear();
                    self.updating = false;
                    self.progress = None;
                }
                WorkerMessage::Updated(Err(error)) => {
                    self.error = Some(error);
                    self.active_apps.clear();
                    self.pending_items.clear();
                    self.update_started_at = None;
                    self.updating = false;
                    self.progress = None;
                }
            }
        }
        if disconnected && self.is_busy() {
            self.error = Some(String::new());
            self.loading = false;
            self.updating = false;
            self.active_apps.clear();
            self.pending_items.clear();
            self.update_started_at = None;
            self.progress = None;
        }
        if !self.loading && !self.updating {
            self.receiver = None;
        }
    }

    fn remove_successfully_updated(&mut self, result: &SoftwareUpdateRunResult) {
        if result.succeeded == 0 {
            return;
        }
        let failed = result
            .errors
            .iter()
            .map(|error| {
                error
                    .source
                    .as_ref()
                    .map(|source| software_app_key(source, &error.app_id))
                    .unwrap_or_else(|| error.app_id.clone())
            })
            .collect::<std::collections::BTreeSet<_>>();
        let succeeded = self
            .pending_items
            .iter()
            .filter(|item| {
                let composite = software_app_key(&item.source, &item.id);
                !failed.contains(&composite) && !failed.contains(&item.id)
            })
            .map(|item| software_app_key(&item.source, &item.id))
            .collect::<std::collections::BTreeSet<_>>();
        self.apps
            .retain(|app| !succeeded.contains(&software_app_key(&app.source, &app.id)));
    }

    fn toggle_manager(
        &mut self,
        manager: SoftwarePackageManager,
        enabled: bool,
        language: crate::language::Language,
    ) {
        let mut managers = self.preferences.normalized_windows_managers();
        if enabled && !managers.contains(&manager) {
            managers.push(manager);
        } else if !enabled {
            managers.retain(|current| *current != manager);
        }
        if managers.is_empty() {
            return;
        }
        self.preferences.enabled_managers = WINDOWS_SOFTWARE_MANAGERS
            .into_iter()
            .filter(|candidate| managers.contains(candidate))
            .collect();
        self.save_preferences();
        self.has_checked = false;
        self.start_check(language);
    }

    fn save_preferences(&mut self) {
        self.pending_preferences = Some(self.preferences.clone());
        self.start_preferences_save();
    }

    fn start_preferences_save(&mut self) {
        if self.preferences_receiver.is_some() {
            return;
        }
        let Some(preferences) = self.pending_preferences.take() else {
            return;
        };
        let settings = Arc::clone(&self.settings);
        let managers = preferences
            .enabled_managers
            .iter()
            .map(|manager| manager.as_str())
            .collect::<Vec<_>>();
        let ignored = preferences.ignored_ids.clone();
        let (sender, receiver) = mpsc::channel();
        self.preferences_receiver = Some(receiver);
        std::thread::spawn(move || {
            let result = settings
                .update_setting("windowsPackageManagers", serde_json::json!(managers))
                .and_then(|_| {
                    settings
                        .update_setting("ignoredSoftwareUpdates", serde_json::json!(ignored))
                        .map(|_| ())
                })
                .map(|_| ());
            let _ = sender.send(result);
        });
    }

    fn poll_preferences(&mut self, context: &egui::Context) {
        let Some(receiver) = &self.preferences_receiver else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(())) => {
                self.preferences_receiver = None;
                self.preferences_error = None;
                self.start_preferences_save();
            }
            Ok(Err(error)) => {
                self.preferences_receiver = None;
                self.preferences_error = Some(error);
                self.start_preferences_save();
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.preferences_receiver = None;
                self.preferences_error = Some(String::new());
                self.start_preferences_save();
            }
            Err(mpsc::TryRecvError::Empty) => {
                context.request_repaint_after(std::time::Duration::from_millis(120))
            }
        }
    }
}

fn load_preferences(
    provider: &dyn KuduSettingsProvider,
) -> (SoftwareUpdaterPreferences, Option<String>) {
    let result = (|| {
        let locale = provider.system_locale();
        let settings = resolve_settings_for_locale(provider.read_config()?, locale.as_deref())?;
        let enabled_managers = settings
            .get("windowsPackageManagers")
            .and_then(serde_json::Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .filter_map(SoftwarePackageManager::parse)
                    .filter(|manager| manager.is_windows_manager())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let ignored_ids = settings
            .get("ignoredSoftwareUpdates")
            .and_then(serde_json::Value::as_array)
            .map(|values| {
                values
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .filter(|value| !value.is_empty() && value.len() <= 2048)
                    .take(10_000)
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        Ok(SoftwareUpdaterPreferences {
            enabled_managers: if enabled_managers.is_empty() {
                WINDOWS_SOFTWARE_MANAGERS.to_vec()
            } else {
                enabled_managers
            },
            ignored_ids,
        })
    })();
    match result {
        Ok(preferences) => (preferences, None),
        Err(error) => (SoftwareUpdaterPreferences::default(), Some(error)),
    }
}

fn severity_filter_label(
    filter: SeverityFilter,
    language: crate::language::Language,
) -> &'static str {
    let key = match filter {
        SeverityFilter::All => "software_updater_filter_all",
        SeverityFilter::Major => "software_updater_filter_major",
        SeverityFilter::Minor => "software_updater_filter_minor",
        SeverityFilter::Patch => "software_updater_filter_patch",
    };
    crate::language::text(language, key)
}

fn sort_field_label(field: SortField, language: crate::language::Language) -> &'static str {
    let key = match field {
        SortField::Name => "software_updater_sort_name",
        SortField::Severity => "software_updater_sort_severity",
        SortField::Source => "software_updater_sort_source",
    };
    crate::language::text(language, key)
}

fn sort_direction_label(descending: bool, language: crate::language::Language) -> &'static str {
    crate::language::text(
        language,
        if descending {
            "software_updater_sort_descending"
        } else {
            "software_updater_sort_ascending"
        },
    )
}

fn severity_label(
    severity: SoftwareUpdateSeverity,
    language: crate::language::Language,
) -> &'static str {
    let key = match severity {
        SoftwareUpdateSeverity::Major => "software_updater_filter_major",
        SoftwareUpdateSeverity::Minor => "software_updater_filter_minor",
        SoftwareUpdateSeverity::Patch => "software_updater_filter_patch",
        SoftwareUpdateSeverity::Unknown => "software_updater_severity_unknown",
    };
    crate::language::text(language, key)
}
