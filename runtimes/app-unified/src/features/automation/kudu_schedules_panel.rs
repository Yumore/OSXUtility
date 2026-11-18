use crate::{language, material_card};
use app_core::kudu_schedule::{
    next_schedule_occurrence, validate_schedule_conditions, validate_schedule_list,
    KuduLocalDateTime, KuduScheduleConditions, KuduScheduleEntry, KuduScheduleFrequency,
    KuduScheduleMissedRunPolicy, KuduScheduleRunStatus, KuduScheduleRuntime,
    KuduScheduleRuntimeProvider, KuduScheduleStore, KuduScheduleTaskType as Task,
    MAX_KUDU_SCHEDULES,
};
use app_material::ThemeMode;
use eframe::egui::{self, Color32};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

type EntriesResult = Result<Vec<KuduScheduleEntry>, String>;
type RuntimeResult = Result<Vec<KuduScheduleRuntime>, String>;

const TASKS: [Task; 9] = [
    Task::CleanerSystem,
    Task::CleanerBrowsers,
    Task::CleanerApps,
    Task::CleanerGaming,
    Task::CleanerRecycleBin,
    Task::CleanerDatabases,
    Task::Registry,
    Task::Drivers,
    Task::SoftwareUpdate,
];
const CLEANER_TASKS: [Task; 6] = [
    Task::CleanerSystem,
    Task::CleanerBrowsers,
    Task::CleanerApps,
    Task::CleanerGaming,
    Task::CleanerRecycleBin,
    Task::CleanerDatabases,
];

#[derive(Clone)]
struct Draft {
    entry: KuduScheduleEntry,
    subcategories_enabled: BTreeSet<Task>,
    subcategories: BTreeMap<Task, String>,
}

enum PendingSave {
    Editor,
    List,
}

pub(super) struct KuduSchedulesPanel {
    store: Arc<dyn KuduScheduleStore>,
    runtime: Arc<dyn KuduScheduleRuntimeProvider>,
    features: KuduSchedulesFeatures,
    entries: Vec<KuduScheduleEntry>,
    runtime_values: Vec<KuduScheduleRuntime>,
    entries_loaded: bool,
    entries_receiver: Option<Receiver<EntriesResult>>,
    runtime_receiver: Option<Receiver<RuntimeResult>>,
    run_receiver: Option<Receiver<Result<Option<KuduScheduleRuntime>, String>>>,
    save_receiver: Option<Receiver<EntriesResult>>,
    pending_save: Option<PendingSave>,
    editor: Option<Draft>,
    delete_confirmation: Option<String>,
    run_confirmation: Option<String>,
    error: Option<String>,
    notice: Option<String>,
    startup_error: Option<String>,
    runner_messages: Vec<String>,
    next_runtime_refresh: Instant,
    next_load_retry: Instant,
}

pub(super) struct KuduSchedulesFeatures {
    pub supported_tasks: Vec<Task>,
    pub show_presets: bool,
    pub allow_conditions: bool,
    pub allow_auto_apply: bool,
    pub scan_only: bool,
}

impl KuduSchedulesFeatures {
    #[cfg(windows)]
    pub(super) fn windows() -> Self {
        Self {
            supported_tasks: TASKS.to_vec(),
            show_presets: true,
            allow_conditions: true,
            allow_auto_apply: true,
            scan_only: false,
        }
    }

    pub(super) fn posix_scan_only() -> Self {
        Self {
            supported_tasks: vec![Task::CleanerSystem],
            show_presets: false,
            allow_conditions: false,
            allow_auto_apply: false,
            scan_only: true,
        }
    }
}

impl KuduSchedulesPanel {
    pub(super) fn new(
        store: Arc<dyn KuduScheduleStore>,
        runtime: Arc<dyn KuduScheduleRuntimeProvider>,
        startup_error: Option<String>,
        features: KuduSchedulesFeatures,
    ) -> Self {
        Self {
            store,
            runtime,
            features,
            entries: Vec::new(),
            runtime_values: Vec::new(),
            entries_loaded: false,
            entries_receiver: None,
            runtime_receiver: None,
            run_receiver: None,
            save_receiver: None,
            pending_save: None,
            editor: None,
            delete_confirmation: None,
            run_confirmation: None,
            error: None,
            notice: None,
            startup_error,
            runner_messages: Vec::new(),
            next_runtime_refresh: Instant::now(),
            next_load_retry: Instant::now(),
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.entries_receiver.is_some()
            || self.runtime_receiver.is_some()
            || self.run_receiver.is_some()
            || self.save_receiver.is_some()
    }

    #[cfg(windows)]
    pub(super) fn enable_onboarding_weekly_schedule(
        &self,
        language_id: language::Language,
    ) -> Result<(), String> {
        const ONBOARDING_SCHEDULE_ID: &str = "osxutility-first-run-weekly-clean";
        let mut entries = self.store.list()?;
        if entries
            .iter()
            .any(|entry| entry.id == ONBOARDING_SCHEDULE_ID || entry.enabled)
        {
            return Ok(());
        }
        if entries.len() >= MAX_KUDU_SCHEDULES {
            return Err(format!(
                "The weekly cleanup schedule could not be created because the limit of {MAX_KUDU_SCHEDULES} schedules has been reached."
            ));
        }
        entries.push(KuduScheduleEntry {
            id: ONBOARDING_SCHEDULE_ID.to_owned(),
            name: language::text(language_id, "onboarding_schedule_name").to_owned(),
            enabled: true,
            frequency: KuduScheduleFrequency::Weekly,
            day: 1,
            hour: 9,
            minute: 0,
            tasks: CLEANER_TASKS.to_vec(),
            auto_apply: false,
            last_run_at: None,
            last_run_status: KuduScheduleRunStatus::Never,
            created_at: utc_now_iso(),
            conditions: None,
            missed_run: Some(KuduScheduleMissedRunPolicy::Once),
            cleaner_subcategories: None,
            last_due_at: None,
            extra: BTreeMap::new(),
        });
        self.store.save(&entries)?;
        Ok(())
    }

    pub(super) fn poll(&mut self, context: &egui::Context, language_id: language::Language) {
        if !self.entries_loaded
            && self.entries_receiver.is_none()
            && Instant::now() >= self.next_load_retry
        {
            self.start_load();
        }
        if let Some(receiver) = &self.entries_receiver {
            match receiver.try_recv() {
                Ok(Ok(entries)) => {
                    self.entries = entries;
                    self.entries_loaded = true;
                    self.entries_receiver = None;
                    self.error = None;
                }
                Ok(Err(error)) => {
                    self.error = Some(error);
                    self.entries_receiver = None;
                    self.next_load_retry = Instant::now() + Duration::from_secs(5);
                }
                Err(TryRecvError::Disconnected) => {
                    self.error = Some(
                        language::text(language_id, "kudu_schedules_load_worker_exited").to_owned(),
                    );
                    self.entries_receiver = None;
                    self.next_load_retry = Instant::now() + Duration::from_secs(5);
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.save_receiver {
            match receiver.try_recv() {
                Ok(Ok(entries)) => {
                    self.entries = entries;
                    self.save_receiver = None;
                    let pending = self.pending_save.take();
                    if matches!(pending, Some(PendingSave::Editor)) {
                        self.editor = None;
                    }
                    self.notice =
                        Some(language::text(language_id, "kudu_schedules_saved_notice").to_owned());
                    self.error = None;
                }
                Ok(Err(error)) => {
                    self.error = Some(error);
                    self.save_receiver = None;
                    self.pending_save = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.error = Some(
                        language::text(language_id, "kudu_schedules_save_worker_exited").to_owned(),
                    );
                    self.save_receiver = None;
                    self.pending_save = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.runtime_receiver {
            match receiver.try_recv() {
                Ok(Ok(runtime)) => {
                    self.runtime_values = runtime;
                    self.runtime_receiver = None;
                }
                Ok(Err(error)) => {
                    self.error = Some(error);
                    self.runtime_receiver = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.error = Some(
                        language::text(language_id, "kudu_schedules_runtime_worker_exited")
                            .to_owned(),
                    );
                    self.runtime_receiver = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.run_receiver {
            match receiver.try_recv() {
                Ok(Ok(_)) => {
                    self.run_receiver = None;
                    self.notice = Some(
                        language::text(language_id, "kudu_schedules_run_requested_notice")
                            .to_owned(),
                    );
                    self.next_runtime_refresh = Instant::now() + Duration::from_secs(1);
                }
                Ok(Err(error)) => {
                    self.error = Some(error);
                    self.run_receiver = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.error = Some(
                        language::text(language_id, "kudu_schedules_run_worker_exited").to_owned(),
                    );
                    self.run_receiver = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if self.runtime_receiver.is_none()
            && !self.is_busy()
            && Instant::now() >= self.next_runtime_refresh
        {
            self.start_runtime_refresh();
        }
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(120));
        }
    }

    pub(super) fn append_runner_messages(&mut self, messages: Vec<String>) {
        self.runner_messages.extend(messages);
        if self.runner_messages.len() > 30 {
            self.runner_messages
                .drain(..self.runner_messages.len() - 30);
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language_id: language::Language,
        other_busy: bool,
    ) {
        self.poll(ui.ctx(), language_id);
        material_card(ui, theme, |ui| {
            ui.heading(language::text(language_id, "kudu_schedules_title"));
            ui.label(language::text(language_id, "kudu_schedules_description"));
            if let Some(error) = &self.startup_error {
                ui.colored_label(
                    app_material::error(),
                    language::text_with_values(
                        language_id,
                        "kudu_schedules_startup_failed",
                        &[("detail", error.clone())],
                    ),
                );
            }
            if let Some(error) = &self.error {
                ui.colored_label(app_material::error(), localized_detail(language_id, error));
            }
            if let Some(notice) = &self.notice {
                ui.colored_label(app_material::success(), notice);
            }
            if !self.runner_messages.is_empty() {
                ui.strong(language::text(language_id, "kudu_schedules_activity"));
            }
            for message in self.runner_messages.iter().rev().take(5) {
                ui.small(localize_runner_message(language_id, message));
            }
            if !self.entries_loaded && self.entries_receiver.is_some() {
                crate::loading(ui, language::text(language_id, "kudu_schedules_loading"));
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !self.is_busy() && !other_busy,
                        egui::Button::new(language::text(language_id, "kudu_schedules_refresh")),
                    )
                    .clicked()
                {
                    self.start_load();
                    self.start_runtime_refresh();
                }
                if ui
                    .add_enabled(
                        self.entries_loaded
                            && !self.is_busy()
                            && !other_busy
                            && self.entries.len() < MAX_KUDU_SCHEDULES,
                        egui::Button::new(language::text(language_id, "kudu_schedules_new")),
                    )
                    .clicked()
                {
                    self.editor = Some(Draft::from_entry(new_entry(
                        language_id,
                        Preset::Custom,
                        &self.features,
                    )));
                }
                if self.features.show_presets {
                    for preset in [Preset::WeeklyFull, Preset::DailyLight, Preset::MonthlyDeep] {
                        let key = match preset {
                            Preset::WeeklyFull => "kudu_schedules_preset_weekly",
                            Preset::DailyLight => "kudu_schedules_preset_daily",
                            Preset::MonthlyDeep => "kudu_schedules_preset_monthly",
                            Preset::Custom => unreachable!(),
                        };
                        if ui
                            .add_enabled(
                                !self.is_busy()
                                    && self.entries_loaded
                                    && !other_busy
                                    && self.entries.len() < MAX_KUDU_SCHEDULES,
                                egui::Button::new(language::text(language_id, key)),
                            )
                            .clicked()
                        {
                            self.editor = Some(Draft::from_entry(new_entry(
                                language_id,
                                preset,
                                &self.features,
                            )));
                        }
                    }
                }
            });
            ui.label(language::text(language_id, "kudu_schedules_residency"));
            if self.features.scan_only {
                ui.small(language::text(
                    language_id,
                    "kudu_schedules_posix_scan_only",
                ));
            }
            ui.separator();
            if self.entries.is_empty() && self.entries_loaded {
                ui.label(language::text(language_id, "kudu_schedules_empty"));
            }
            for entry in self.entries.clone() {
                self.render_entry(ui, entry, language_id, other_busy);
            }
        });
        self.render_editor(ui.ctx(), language_id, other_busy);
        self.render_confirmations(ui.ctx(), language_id, other_busy);
    }

    fn start_load(&mut self) {
        if self.entries_receiver.is_some() || self.save_receiver.is_some() {
            return;
        }
        let store = Arc::clone(&self.store);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(store.list());
        });
        self.entries_receiver = Some(receiver);
        self.next_load_retry = Instant::now() + Duration::from_secs(5);
        self.error = None;
    }

    fn start_save(&mut self, entries: Vec<KuduScheduleEntry>, editor: bool) {
        if self.is_busy() {
            return;
        }
        if let Err(error) = validate_schedule_list(&entries) {
            self.error = Some(error);
            return;
        }
        let store = Arc::clone(&self.store);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(store.save(&entries));
        });
        self.pending_save = Some(if editor {
            PendingSave::Editor
        } else {
            PendingSave::List
        });
        self.save_receiver = Some(receiver);
        self.error = None;
        self.notice = None;
    }

    fn start_runtime_refresh(&mut self) {
        if self.runtime_receiver.is_some() || self.run_receiver.is_some() {
            return;
        }
        self.next_runtime_refresh = Instant::now() + Duration::from_secs(15);
        let runtime = Arc::clone(&self.runtime);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(
                app_core::kudu_schedule::KuduScheduleRuntimeProvider::runtime(runtime.as_ref()),
            );
        });
        self.runtime_receiver = Some(receiver);
    }

    fn render_entry(
        &mut self,
        ui: &mut egui::Ui,
        entry: KuduScheduleEntry,
        language_id: language::Language,
        other_busy: bool,
    ) {
        let runtime = self
            .runtime_values
            .iter()
            .find(|item| item.id == entry.id)
            .cloned();
        let running = runtime.as_ref().is_some_and(|item| item.running);
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(&entry.name);
                if entry.auto_apply {
                    ui.colored_label(
                        Color32::from_rgb(180, 110, 22),
                        language::text(language_id, "kudu_schedules_auto_apply"),
                    );
                    if !self.features.allow_auto_apply {
                        ui.small(language::text(
                            language_id,
                            "kudu_schedules_auto_apply_ignored",
                        ));
                    }
                }
                ui.label(format_frequency(language_id, &entry));
            });
            ui.label(format_runtime(language_id, runtime.as_ref()));
            ui.horizontal_wrapped(|ui| {
                for task in &entry.tasks {
                    ui.label(task_label(language_id, *task));
                }
            });
            if entry
                .tasks
                .iter()
                .any(|task| !self.features.supported_tasks.contains(task))
            {
                ui.small(language::text(
                    language_id,
                    "kudu_schedules_unsupported_tasks",
                ));
            }
            if let Some(next) = next_schedule_occurrence(&entry, local_now()) {
                ui.small(format!(
                    "{} {:04}-{:02}-{:02} {:02}:{:02}",
                    language::text(language_id, "kudu_schedules_next"),
                    next.year,
                    next.month,
                    next.day,
                    next.hour,
                    next.minute
                ));
            }
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    status_color(entry.last_run_status),
                    format_last_run(language_id, &entry),
                );
                if ui
                    .add_enabled(
                        !self.is_busy() && !other_busy,
                        egui::Button::new(language::text(language_id, "kudu_schedules_edit")),
                    )
                    .clicked()
                {
                    self.editor = Some(Draft::from_entry(entry.clone()));
                }
                if ui
                    .add_enabled(
                        self.entries_loaded
                            && !self.is_busy()
                            && !other_busy
                            && self.entries.len() < MAX_KUDU_SCHEDULES,
                        egui::Button::new(language::text(language_id, "kudu_schedules_duplicate")),
                    )
                    .clicked()
                {
                    let mut copy = entry.clone();
                    copy.id = new_schedule_id();
                    copy.name = format!(
                        "{} {}",
                        entry.name,
                        language::text(language_id, "kudu_schedules_copy_suffix")
                    );
                    copy.last_due_at = None;
                    copy.last_run_at = None;
                    copy.last_run_status = KuduScheduleRunStatus::Never;
                    copy.created_at = utc_now_iso();
                    let mut entries = self.entries.clone();
                    entries.push(copy);
                    self.start_save(entries, false);
                }
                if ui
                    .add_enabled(
                        !self.is_busy() && !other_busy,
                        egui::Button::new(if entry.enabled {
                            language::text(language_id, "kudu_schedules_disable")
                        } else {
                            language::text(language_id, "kudu_schedules_enable")
                        }),
                    )
                    .clicked()
                {
                    let mut entries = self.entries.clone();
                    if let Some(target) = entries.iter_mut().find(|item| item.id == entry.id) {
                        target.enabled = !target.enabled;
                    }
                    self.start_save(entries, false);
                }
                if ui
                    .add_enabled(
                        entry.enabled && !running && !self.is_busy() && !other_busy,
                        egui::Button::new(language::text(language_id, "kudu_schedules_run_now")),
                    )
                    .clicked()
                {
                    self.run_confirmation = Some(entry.id.clone());
                }
                if ui
                    .add_enabled(
                        !self.is_busy() && !other_busy,
                        egui::Button::new(language::text(language_id, "kudu_schedules_delete")),
                    )
                    .clicked()
                {
                    self.delete_confirmation = Some(entry.id.clone());
                }
            });
        });
    }

    fn render_editor(
        &mut self,
        context: &egui::Context,
        language_id: language::Language,
        other_busy: bool,
    ) {
        let Some(mut draft) = self.editor.take() else {
            return;
        };
        let editing = self.entries.iter().any(|entry| entry.id == draft.entry.id);
        let mut open = true;
        let mut save = false;
        let mut cancel = false;
        egui::Window::new(language::text(
            language_id,
            if editing {
                "kudu_schedules_edit_title"
            } else {
                "kudu_schedules_new_title"
            },
        ))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(620.0)
        .show(context, |ui| {
            ui.label(language::text(language_id, "kudu_schedules_name"));
            ui.text_edit_singleline(&mut draft.entry.name);
            ui.horizontal_wrapped(|ui| {
                ui.label(language::text(language_id, "kudu_schedules_frequency"));
                let mut frequency_changed = false;
                egui::ComboBox::from_id_salt("unified_kudu_schedule_frequency")
                    .selected_text(frequency_label(language_id, draft.entry.frequency))
                    .show_ui(ui, |ui| {
                        for (frequency, label) in [
                            (KuduScheduleFrequency::Daily, "kudu_schedules_daily"),
                            (KuduScheduleFrequency::Weekly, "kudu_schedules_weekly"),
                            (KuduScheduleFrequency::Monthly, "kudu_schedules_monthly"),
                        ] {
                            frequency_changed |= ui
                                .selectable_value(
                                    &mut draft.entry.frequency,
                                    frequency,
                                    language::text(language_id, label),
                                )
                                .changed();
                        }
                    });
                if frequency_changed {
                    draft.entry.day = match draft.entry.frequency {
                        KuduScheduleFrequency::Daily => 0,
                        KuduScheduleFrequency::Weekly => draft.entry.day.min(6),
                        KuduScheduleFrequency::Monthly => draft.entry.day.clamp(1, 31),
                    };
                }
                if draft.entry.frequency != KuduScheduleFrequency::Daily {
                    ui.add(egui::DragValue::new(&mut draft.entry.day).range(
                        if draft.entry.frequency == KuduScheduleFrequency::Weekly {
                            0..=6
                        } else {
                            1..=31
                        },
                    ));
                    ui.label(if draft.entry.frequency == KuduScheduleFrequency::Weekly {
                        language::text(language_id, "kudu_schedules_weekday_hint")
                    } else {
                        language::text(language_id, "kudu_schedules_monthday_hint")
                    });
                }
                ui.add(
                    egui::DragValue::new(&mut draft.entry.hour)
                        .range(0..=23)
                        .suffix(" h"),
                );
                ui.add(
                    egui::DragValue::new(&mut draft.entry.minute)
                        .range(0..=59)
                        .suffix(" min"),
                );
            });
            ui.separator();
            ui.label(language::text(language_id, "kudu_schedules_tasks"));
            for row in self.features.supported_tasks.chunks(3) {
                ui.horizontal_wrapped(|ui| {
                    for task in row {
                        let mut selected = draft.entry.tasks.contains(task);
                        if ui
                            .checkbox(&mut selected, task_label(language_id, *task))
                            .changed()
                        {
                            if selected {
                                draft.entry.tasks.push(*task);
                            } else {
                                draft.entry.tasks.retain(|item| item != task);
                            }
                        }
                    }
                });
            }
            for task in self
                .features
                .supported_tasks
                .iter()
                .copied()
                .filter(|task| task.supports_subcategories() && draft.entry.tasks.contains(task))
            {
                let mut enabled = draft.subcategories_enabled.contains(&task);
                ui.horizontal_wrapped(|ui| {
                    ui.label(task_label(language_id, task));
                    if ui
                        .checkbox(
                            &mut enabled,
                            language::text(language_id, "kudu_schedules_limit_categories"),
                        )
                        .changed()
                    {
                        if enabled {
                            draft.subcategories_enabled.insert(task);
                        } else {
                            draft.subcategories_enabled.remove(&task);
                        }
                    }
                });
                if enabled {
                    ui.text_edit_singleline(draft.subcategories.entry(task).or_default());
                    ui.small(language::text(
                        language_id,
                        "kudu_schedules_categories_hint",
                    ));
                }
            }
            ui.separator();
            let conditions = draft
                .entry
                .conditions
                .get_or_insert_with(|| KuduScheduleConditions {
                    pause_for_game_mode: Some(self.features.allow_conditions),
                    ..Default::default()
                });
            if self.features.allow_conditions {
                ui.label(language::text(language_id, "kudu_schedules_conditions"));
                let mut ac = conditions.ac_only.unwrap_or(false);
                if ui
                    .checkbox(
                        &mut ac,
                        language::text(language_id, "kudu_schedules_ac_only"),
                    )
                    .changed()
                {
                    conditions.ac_only = Some(ac);
                }
                let mut pause_game = conditions.pause_for_game_mode != Some(false);
                if ui
                    .checkbox(
                        &mut pause_game,
                        language::text(language_id, "kudu_schedules_pause_game"),
                    )
                    .changed()
                {
                    conditions.pause_for_game_mode = Some(pause_game);
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(language::text(language_id, "kudu_schedules_idle_minutes"));
                    let mut idle = conditions.idle_minutes.unwrap_or(0);
                    if ui
                        .add(egui::DragValue::new(&mut idle).range(0..=120))
                        .changed()
                    {
                        conditions.idle_minutes = (idle > 0).then_some(idle);
                    }
                });
                let mut window = conditions.window_start.is_some();
                if ui
                    .checkbox(
                        &mut window,
                        language::text(language_id, "kudu_schedules_time_window"),
                    )
                    .changed()
                {
                    if window {
                        conditions.window_start = Some(0);
                        conditions.window_end = Some(360);
                    } else {
                        conditions.window_start = None;
                        conditions.window_end = None;
                    }
                }
                if window {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(language::text(language_id, "kudu_schedules_window_start"));
                        let mut start = conditions.window_start.unwrap_or(0);
                        if ui
                            .add(egui::DragValue::new(&mut start).range(0..=1439))
                            .changed()
                        {
                            conditions.window_start = Some(start);
                        }
                        ui.label(language::text(language_id, "kudu_schedules_window_end"));
                        let mut end = conditions.window_end.unwrap_or(360);
                        if ui
                            .add(egui::DragValue::new(&mut end).range(0..=1439))
                            .changed()
                        {
                            conditions.window_end = Some(end);
                        }
                    });
                }
                let mut disk = conditions.free_below_percent.unwrap_or(0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(language::text(language_id, "kudu_schedules_disk_threshold"));
                    if ui
                        .add(egui::DragValue::new(&mut disk).range(0..=100).suffix("%"))
                        .changed()
                    {
                        conditions.free_below_percent = (disk > 0).then_some(disk);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(language::text(language_id, "kudu_schedules_missed_policy"));
                    egui::ComboBox::from_id_salt("unified_kudu_missed_run")
                        .selected_text(language::text(
                            language_id,
                            match draft.entry.missed_run.unwrap_or_default() {
                                KuduScheduleMissedRunPolicy::Skip => "kudu_schedules_missed_skip",
                                KuduScheduleMissedRunPolicy::Once => "kudu_schedules_missed_once",
                            },
                        ))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut draft.entry.missed_run,
                                Some(KuduScheduleMissedRunPolicy::Skip),
                                language::text(language_id, "kudu_schedules_missed_skip"),
                            );
                            ui.selectable_value(
                                &mut draft.entry.missed_run,
                                Some(KuduScheduleMissedRunPolicy::Once),
                                language::text(language_id, "kudu_schedules_missed_once"),
                            );
                        });
                });
                if let Err(error) = validate_schedule_conditions(conditions) {
                    ui.colored_label(app_material::error(), localized_detail(language_id, &error));
                }
            } else {
                ui.small(language::text(
                    language_id,
                    "kudu_schedules_conditions_unsupported",
                ));
            }
            ui.separator();
            if self.features.allow_auto_apply {
                ui.checkbox(
                    &mut draft.entry.auto_apply,
                    language::text(language_id, "kudu_schedules_auto_apply"),
                );
            } else {
                ui.small(language::text(
                    language_id,
                    "kudu_schedules_auto_apply_ignored",
                ));
            }
            if draft.entry.auto_apply && self.features.allow_auto_apply {
                ui.colored_label(
                    Color32::from_rgb(180, 110, 22),
                    language::text(language_id, "kudu_schedules_auto_apply_warning"),
                );
                if draft.entry.tasks.contains(&Task::Drivers) {
                    ui.colored_label(
                        Color32::from_rgb(180, 110, 22),
                        language::text(language_id, "kudu_schedules_driver_warning"),
                    );
                }
            }
            if let Some(error) = &self.error {
                ui.colored_label(app_material::error(), localized_detail(language_id, error));
            }
            ui.horizontal(|ui| {
                if ui.button(language::text(language_id, "cancel")).clicked() {
                    cancel = true;
                }
                if ui
                    .add_enabled(
                        !self.is_busy() && !other_busy,
                        egui::Button::new(language::text(language_id, "save")),
                    )
                    .clicked()
                {
                    save = true;
                }
            });
        });
        if save {
            draft.entry.tasks.sort();
            draft.entry.tasks.dedup();
            if !self.features.allow_auto_apply {
                draft.entry.auto_apply = false;
            }
            if !self.features.allow_conditions {
                draft.entry.conditions = Some(KuduScheduleConditions {
                    pause_for_game_mode: Some(false),
                    ..Default::default()
                });
            }
            let mut subcategories = BTreeMap::new();
            for task in draft.subcategories_enabled.iter().copied() {
                let values = draft
                    .subcategories
                    .get(&task)
                    .map(String::as_str)
                    .unwrap_or_default()
                    .split([',', ';', '\n', '\r'])
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned)
                    .collect::<Vec<_>>();
                subcategories.insert(task, values);
            }
            draft.entry.cleaner_subcategories =
                (!subcategories.is_empty()).then_some(subcategories);
            draft.entry.name = draft.entry.name.trim().to_owned();
            if draft.entry.name.is_empty() || draft.entry.tasks.is_empty() {
                self.error = Some(
                    language::text(
                        language_id,
                        if draft.entry.name.is_empty() {
                            "kudu_schedules_name_required"
                        } else {
                            "kudu_schedules_task_required"
                        },
                    )
                    .to_owned(),
                );
                self.editor = Some(draft);
            } else {
                let mut entries = self.entries.clone();
                if let Some(existing) = entries.iter_mut().find(|entry| entry.id == draft.entry.id)
                {
                    *existing = draft.entry.clone();
                } else if entries.len() < MAX_KUDU_SCHEDULES {
                    entries.push(draft.entry.clone());
                } else {
                    self.error = Some(
                        language::text(language_id, "kudu_schedules_limit_reached").to_owned(),
                    );
                    self.editor = Some(draft);
                    return;
                }
                self.editor = Some(draft);
                self.start_save(entries, true);
            }
        } else if !cancel && open {
            self.editor = Some(draft);
        }
    }

    fn render_confirmations(
        &mut self,
        context: &egui::Context,
        language_id: language::Language,
        other_busy: bool,
    ) {
        if let Some(id) = self.run_confirmation.clone() {
            let mut open = true;
            let name = self
                .entries
                .iter()
                .find(|entry| entry.id == id)
                .map(|entry| entry.name.clone())
                .unwrap_or_default();
            let body_key = if self.features.scan_only {
                "kudu_schedules_confirm_run_body_scan_only"
            } else {
                "kudu_schedules_confirm_run_body"
            };
            egui::Window::new(language::text(
                language_id,
                "kudu_schedules_confirm_run_title",
            ))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(context, |ui| {
                ui.label(language::text_with_values(
                    language_id,
                    body_key,
                    &[("name", name)],
                ));
                ui.horizontal(|ui| {
                    if ui.button(language::text(language_id, "cancel")).clicked() {
                        self.run_confirmation = None;
                    }
                    if ui
                        .add_enabled(
                            !self.is_busy() && !other_busy,
                            egui::Button::new(language::text(
                                language_id,
                                "kudu_schedules_confirm_run",
                            )),
                        )
                        .clicked()
                    {
                        self.run_confirmation = None;
                        let runtime = Arc::clone(&self.runtime);
                        let (sender, receiver) = mpsc::channel();
                        std::thread::spawn(move || {
                            let _ = sender.send(
                                app_core::kudu_schedule::KuduScheduleRuntimeProvider::run_now(
                                    runtime.as_ref(),
                                    &id,
                                ),
                            );
                        });
                        self.run_receiver = Some(receiver);
                    }
                });
            });
            if !open {
                self.run_confirmation = None;
            }
        }
        if let Some(id) = self.delete_confirmation.clone() {
            let mut open = true;
            let name = self
                .entries
                .iter()
                .find(|entry| entry.id == id)
                .map(|entry| entry.name.clone())
                .unwrap_or_default();
            egui::Window::new(language::text(
                language_id,
                "kudu_schedules_confirm_delete_title",
            ))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(context, |ui| {
                ui.label(language::text_with_values(
                    language_id,
                    "kudu_schedules_confirm_delete_body",
                    &[("name", name)],
                ));
                ui.horizontal(|ui| {
                    if ui.button(language::text(language_id, "cancel")).clicked() {
                        self.delete_confirmation = None;
                    }
                    if ui
                        .add_enabled(
                            !self.is_busy() && !other_busy,
                            egui::Button::new(language::text(language_id, "kudu_schedules_delete")),
                        )
                        .clicked()
                    {
                        self.delete_confirmation = None;
                        self.start_save(
                            self.entries
                                .iter()
                                .filter(|entry| entry.id != id)
                                .cloned()
                                .collect(),
                            false,
                        );
                    }
                });
            });
            if !open {
                self.delete_confirmation = None;
            }
        }
    }
}

impl Draft {
    fn from_entry(entry: KuduScheduleEntry) -> Self {
        let subcategories_enabled = entry
            .cleaner_subcategories
            .as_ref()
            .map(|map| map.keys().copied().collect())
            .unwrap_or_default();
        let subcategories = entry
            .cleaner_subcategories
            .as_ref()
            .into_iter()
            .flat_map(|map| map.iter())
            .map(|(task, values)| (*task, values.join(", ")))
            .collect();
        Self {
            entry,
            subcategories_enabled,
            subcategories,
        }
    }
}

#[derive(Clone, Copy)]
enum Preset {
    WeeklyFull,
    DailyLight,
    MonthlyDeep,
    Custom,
}

fn new_entry(
    language_id: language::Language,
    preset: Preset,
    features: &KuduSchedulesFeatures,
) -> KuduScheduleEntry {
    let now = utc_now_iso();
    let (name_key, frequency, day, hour, tasks, auto_apply) = match preset {
        Preset::WeeklyFull => (
            "kudu_schedules_preset_name_weekly",
            KuduScheduleFrequency::Weekly,
            1,
            9,
            CLEANER_TASKS.to_vec(),
            true,
        ),
        Preset::DailyLight => (
            "kudu_schedules_preset_name_daily",
            KuduScheduleFrequency::Daily,
            0,
            8,
            vec![
                Task::CleanerSystem,
                Task::CleanerBrowsers,
                Task::CleanerRecycleBin,
            ],
            true,
        ),
        Preset::MonthlyDeep => (
            "kudu_schedules_preset_name_monthly",
            KuduScheduleFrequency::Monthly,
            1,
            10,
            TASKS.to_vec(),
            true,
        ),
        Preset::Custom => (
            "kudu_schedules_name_default",
            KuduScheduleFrequency::Weekly,
            1,
            9,
            CLEANER_TASKS.to_vec(),
            false,
        ),
    };
    let tasks = tasks
        .into_iter()
        .filter(|task| features.supported_tasks.contains(task))
        .collect();
    let auto_apply = auto_apply && features.allow_auto_apply;
    KuduScheduleEntry {
        id: new_schedule_id(),
        name: language::text(language_id, name_key).to_owned(),
        enabled: true,
        frequency,
        day,
        hour,
        minute: 0,
        tasks,
        auto_apply,
        last_run_at: None,
        last_run_status: KuduScheduleRunStatus::Never,
        created_at: now,
        conditions: Some(if features.allow_conditions {
            KuduScheduleConditions {
                pause_for_game_mode: Some(true),
                ac_only: Some(true),
                ..Default::default()
            }
        } else {
            KuduScheduleConditions {
                pause_for_game_mode: Some(false),
                ..Default::default()
            }
        }),
        missed_run: Some(KuduScheduleMissedRunPolicy::Once),
        cleaner_subcategories: None,
        last_due_at: None,
        extra: BTreeMap::new(),
    }
}

fn task_label(language_id: language::Language, task: Task) -> &'static str {
    let key = match task {
        Task::CleanerSystem => "kudu_schedules_task_system",
        Task::CleanerBrowsers => "kudu_schedules_task_browsers",
        Task::CleanerApps => "kudu_schedules_task_apps",
        Task::CleanerGaming => "kudu_schedules_task_gaming",
        Task::CleanerRecycleBin => "kudu_schedules_task_recycle_bin",
        Task::CleanerDatabases => "kudu_schedules_task_databases",
        Task::Registry => "kudu_schedules_task_registry",
        Task::Drivers => "kudu_schedules_task_drivers",
        Task::SoftwareUpdate => "kudu_schedules_task_software",
        Task::CveScan => "kudu_schedules_task_cve",
    };
    language::text(language_id, key)
}

fn frequency_label(
    language_id: language::Language,
    frequency: KuduScheduleFrequency,
) -> &'static str {
    language::text(
        language_id,
        match frequency {
            KuduScheduleFrequency::Daily => "kudu_schedules_daily",
            KuduScheduleFrequency::Weekly => "kudu_schedules_weekly",
            KuduScheduleFrequency::Monthly => "kudu_schedules_monthly",
        },
    )
}

fn format_frequency(language_id: language::Language, entry: &KuduScheduleEntry) -> String {
    let frequency = frequency_label(language_id, entry.frequency);
    match entry.frequency {
        KuduScheduleFrequency::Daily => {
            format!("{frequency} {:02}:{:02}", entry.hour, entry.minute)
        }
        KuduScheduleFrequency::Weekly => format!(
            "{frequency} {} {:02}:{:02}",
            language::text(language_id, weekday_key(entry.day)),
            entry.hour,
            entry.minute
        ),
        KuduScheduleFrequency::Monthly => format!(
            "{frequency} {} {:02}:{:02}",
            entry.day, entry.hour, entry.minute
        ),
    }
}

fn format_runtime(
    language_id: language::Language,
    runtime: Option<&KuduScheduleRuntime>,
) -> String {
    let Some(runtime) = runtime else {
        return language::text(language_id, "kudu_schedules_runtime_unknown").to_owned();
    };
    if runtime.running {
        return language::text(language_id, "kudu_schedules_runtime_running").to_owned();
    }
    let key = match runtime.reason {
        None => "kudu_schedules_runtime_ready",
        Some(app_core::kudu_schedule::KuduScheduleWaitingReason::Idle) => {
            "kudu_schedules_reason_idle"
        }
        Some(app_core::kudu_schedule::KuduScheduleWaitingReason::Power) => {
            "kudu_schedules_reason_power"
        }
        Some(app_core::kudu_schedule::KuduScheduleWaitingReason::GameMode) => {
            "kudu_schedules_reason_game_mode"
        }
        Some(app_core::kudu_schedule::KuduScheduleWaitingReason::Window) => {
            "kudu_schedules_reason_window"
        }
        Some(app_core::kudu_schedule::KuduScheduleWaitingReason::Disk) => {
            "kudu_schedules_reason_disk"
        }
        Some(app_core::kudu_schedule::KuduScheduleWaitingReason::Unknown) => {
            "kudu_schedules_reason_unknown"
        }
        Some(app_core::kudu_schedule::KuduScheduleWaitingReason::Busy) => {
            "kudu_schedules_reason_busy"
        }
        Some(app_core::kudu_schedule::KuduScheduleWaitingReason::Disabled) => {
            "kudu_schedules_reason_disabled"
        }
        Some(app_core::kudu_schedule::KuduScheduleWaitingReason::Changed) => {
            "kudu_schedules_reason_changed"
        }
        Some(app_core::kudu_schedule::KuduScheduleWaitingReason::Unavailable) => {
            "kudu_schedules_reason_unavailable"
        }
        Some(app_core::kudu_schedule::KuduScheduleWaitingReason::Interrupted) => {
            "kudu_schedules_reason_interrupted"
        }
    };
    language::text_with_values(
        language_id,
        "kudu_schedules_runtime_status",
        &[
            ("status", language::text(language_id, key).to_owned()),
            ("time", runtime.next_evaluation_at.clone()),
        ],
    )
}

fn format_last_run(language_id: language::Language, entry: &KuduScheduleEntry) -> String {
    let key = match entry.last_run_status {
        KuduScheduleRunStatus::Success => "kudu_schedules_status_success",
        KuduScheduleRunStatus::Partial => "kudu_schedules_status_partial",
        KuduScheduleRunStatus::Failed => "kudu_schedules_status_failed",
        KuduScheduleRunStatus::Never => "kudu_schedules_status_never",
        KuduScheduleRunStatus::Skipped => "kudu_schedules_status_skipped",
    };
    match &entry.last_run_at {
        Some(time) => language::text_with_values(
            language_id,
            "kudu_schedules_last_run",
            &[
                ("status", language::text(language_id, key).to_owned()),
                ("time", time.clone()),
            ],
        ),
        None => language::text(language_id, key).to_owned(),
    }
}

fn status_color(status: KuduScheduleRunStatus) -> Color32 {
    match status {
        KuduScheduleRunStatus::Success => app_material::success(),
        KuduScheduleRunStatus::Failed => app_material::error(),
        KuduScheduleRunStatus::Partial => Color32::from_rgb(180, 110, 22),
        KuduScheduleRunStatus::Never | KuduScheduleRunStatus::Skipped => {
            app_material::text_secondary()
        }
    }
}

fn localize_runner_message(language_id: language::Language, message: &str) -> String {
    if message == "Kudu 计划任务工作线程意外退出。"
        || message == "POSIX Kudu 计划任务工作线程意外退出。"
    {
        return language::text(language_id, "kudu_schedules_worker_exited").to_owned();
    }
    if let Some(detail) = message
        .strip_prefix("读取 Kudu 计划触发器失败：")
        .or_else(|| message.strip_prefix("读取 POSIX Kudu 计划触发器失败："))
    {
        return language::text_with_values(
            language_id,
            "kudu_schedules_trigger_read_failed",
            &[("detail", detail.to_owned())],
        );
    }
    if let Some(detail) = message.strip_prefix("写入 POSIX Kudu 扫描历史失败：") {
        return language::text_with_values(
            language_id,
            "kudu_schedules_history_write_failed",
            &[("detail", detail.to_owned())],
        );
    }
    if let Some(rest) = message.strip_prefix("计划 ") {
        if let Some(name) = rest.strip_suffix(" 因主程序任务繁忙而推迟。") {
            return language::text_with_values(
                language_id,
                "kudu_schedules_deferred_busy",
                &[("name", name.to_owned())],
            );
        }
        if let Some(name) = rest.strip_suffix(" 的触发器已失效，已忽略。") {
            return language::text_with_values(
                language_id,
                "kudu_schedules_trigger_stale",
                &[("name", name.to_owned())],
            );
        }
        if let Some(name) = rest.strip_suffix(" 执行完成。") {
            return language::text_with_values(
                language_id,
                "kudu_schedules_run_complete",
                &[("name", name.to_owned())],
            );
        }
        if let Some(name) = rest.strip_suffix(" 扫描完成。") {
            return language::text_with_values(
                language_id,
                "kudu_schedules_scan_complete",
                &[("name", name.to_owned())],
            );
        }
        if let Some((name, details)) = rest.split_once(" 执行结束，") {
            if let Some((count, detail)) = details.split_once(" 项需要关注：") {
                return language::text_with_values(
                    language_id,
                    "kudu_schedules_run_issues",
                    &[
                        ("name", name.to_owned()),
                        ("count", count.to_owned()),
                        ("detail", localize_posix_issue_list(language_id, detail)),
                    ],
                );
            }
        }
    }
    if let Some(rest) = message.strip_prefix("确认计划 ") {
        if let Some((name, detail)) = rest.split_once(" 的触发器失败：") {
            return language::text_with_values(
                language_id,
                "kudu_schedules_trigger_ack_failed",
                &[("name", name.to_owned()), ("detail", detail.to_owned())],
            );
        }
    }
    if let Some(rest) = message.strip_prefix("推迟计划 ") {
        if let Some((name, detail)) = rest.split_once(" 失败：") {
            return language::text_with_values(
                language_id,
                "kudu_schedules_defer_failed",
                &[("name", name.to_owned()), ("detail", detail.to_owned())],
            );
        }
    }
    message.to_owned()
}

fn localize_posix_issue_list(language_id: language::Language, detail: &str) -> String {
    detail
        .split('；')
        .map(|issue| localize_posix_issue(language_id, issue))
        .collect::<Vec<_>>()
        .join("；")
}

fn localize_posix_issue(language_id: language::Language, issue: &str) -> String {
    if issue == "此平台上的自动应用设置被忽略，仅执行扫描并记录数量。" {
        return language::text(language_id, "kudu_schedules_posix_auto_apply_notice").to_owned();
    }
    if let Some(task) = issue
        .strip_prefix("计划任务 ")
        .and_then(|rest| rest.strip_suffix(" 在此平台不可用，已跳过。"))
    {
        let task = localize_posix_task_key(language_id, task);
        return language::text_with_values(
            language_id,
            "kudu_schedules_task_unavailable",
            &[("task", task)],
        );
    }
    if let Some(reason) = issue
        .strip_prefix("计划条件或定义已变化（")
        .and_then(|rest| rest.strip_suffix("），停止扫描。"))
    {
        let reason = localize_posix_schedule_reason(language_id, reason);
        return language::text_with_values(
            language_id,
            "kudu_schedules_authorization_changed",
            &[("reason", reason)],
        );
    }
    for (prefix, key) in [
        (
            "计划扫描授权检查失败：",
            "kudu_schedules_authorization_failed",
        ),
        ("系统清理扫描结果无效：", "kudu_schedules_scan_invalid"),
        ("系统清理扫描失败：", "kudu_schedules_scan_failed"),
        ("提交计划完成状态失败：", "kudu_schedules_completion_failed"),
        (
            "写入 POSIX Kudu 扫描历史失败：",
            "kudu_schedules_history_write_failed",
        ),
    ] {
        if let Some(detail) = issue.strip_prefix(prefix) {
            return language::text_with_values(language_id, key, &[("detail", detail.to_owned())]);
        }
    }
    if issue == "计划定义或运行状态已变化，未提交扫描结果。" {
        return language::text(language_id, "kudu_schedules_completion_stale").to_owned();
    }
    for (prefix, suffix, key) in [
        (
            "",
            " 个需提升权限的系统目标已跳过。",
            "kudu_schedules_elevation_skipped",
        ),
        (
            "",
            " 个系统目标在此平台不受支持。",
            "kudu_schedules_unsupported_targets",
        ),
        (
            "",
            " 个托管维护动作未纳入计划扫描。",
            "kudu_schedules_managed_skipped",
        ),
    ] {
        if let Some(count) = issue
            .strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix(suffix))
        {
            return language::text_with_values(language_id, key, &[("count", count.to_owned())]);
        }
    }
    issue.to_owned()
}

fn localize_posix_task_key(language_id: language::Language, task: &str) -> String {
    let key = match task {
        "cleaner:system" => Some("kudu_schedules_task_system"),
        "cleaner:browsers" => Some("kudu_schedules_task_browsers"),
        "cleaner:apps" => Some("kudu_schedules_task_apps"),
        "cleaner:gaming" => Some("kudu_schedules_task_gaming"),
        "cleaner:recycleBin" => Some("kudu_schedules_task_recycle_bin"),
        "cleaner:databases" => Some("kudu_schedules_task_databases"),
        "cleaner:registry" => Some("kudu_schedules_task_registry"),
        "cleaner:drivers" => Some("kudu_schedules_task_drivers"),
        "cleaner:software" => Some("kudu_schedules_task_software"),
        "cleaner:cve" => Some("kudu_schedules_task_cve"),
        _ => None,
    };
    key.map_or_else(
        || task.to_owned(),
        |key| language::text(language_id, key).to_owned(),
    )
}

fn localize_posix_schedule_reason(language_id: language::Language, reason: &str) -> String {
    let reason = reason
        .strip_prefix("Some(")
        .and_then(|reason| reason.strip_suffix(')'))
        .unwrap_or(reason);
    let key = match reason {
        "Idle" => "kudu_schedules_reason_idle",
        "Power" => "kudu_schedules_reason_power",
        "GameMode" => "kudu_schedules_reason_game_mode",
        "Window" => "kudu_schedules_reason_window",
        "Disk" => "kudu_schedules_reason_disk",
        "Unknown" | "None" => "kudu_schedules_reason_unknown",
        "Busy" => "kudu_schedules_reason_busy",
        "Disabled" => "kudu_schedules_reason_disabled",
        "Changed" => "kudu_schedules_reason_changed",
        "Unavailable" => "kudu_schedules_reason_unavailable",
        "Interrupted" => "kudu_schedules_reason_interrupted",
        _ => return reason.to_owned(),
    };
    language::text(language_id, key).to_owned()
}

fn localized_detail(language_id: language::Language, detail: &str) -> String {
    language::text_with_values(
        language_id,
        "kudu_schedules_error_detail",
        &[("detail", detail.to_owned())],
    )
}

fn weekday_key(day: u8) -> &'static str {
    match day {
        0 => "kudu_schedules_sunday",
        1 => "kudu_schedules_monday",
        2 => "kudu_schedules_tuesday",
        3 => "kudu_schedules_wednesday",
        4 => "kudu_schedules_thursday",
        5 => "kudu_schedules_friday",
        6 => "kudu_schedules_saturday",
        _ => "kudu_schedules_unknown",
    }
}

#[cfg(windows)]
fn local_now() -> KuduLocalDateTime {
    let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    KuduLocalDateTime {
        year: i32::from(now.wYear),
        month: now.wMonth as u8,
        day: now.wDay as u8,
        hour: now.wHour as u8,
        minute: now.wMinute as u8,
    }
}

#[cfg(unix)]
fn local_now() -> KuduLocalDateTime {
    app_platform_posix::PosixKuduScheduleClock.local_now()
}

#[cfg(windows)]
fn utc_now_iso() -> String {
    let now = unsafe { windows::Win32::System::SystemInformation::GetSystemTime() };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond, now.wMilliseconds
    )
}

#[cfg(unix)]
fn utc_now_iso() -> String {
    let clock = app_platform_posix::PosixKuduScheduleClock;
    clock.format_utc(clock.utc_now_epoch_millis())
}

fn new_schedule_id() -> String {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        "schedule-{}-{timestamp}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    )
}
