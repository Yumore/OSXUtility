use crate::activity_task_handle::ActivityTaskHandle;
use crate::{language, material_card};
use app_core::cancellation::CancellationToken;
use app_core::pause_token::PauseToken;
use app_core::process_management::{
    build_process_management_snapshot, stop_selected_process_trees, OpenResourceSearcher,
    ProcessManagementEnvironment, ProcessManagementProvider, ProcessManagementRow,
};
use app_core::status::OperationStatus;
use app_core::windows_clear::{
    self, WindowsClearCandidate, WindowsClearCopySettings, WindowsClearMigrationBatchResult,
    WindowsClearMigrationExecutor, WindowsClearMigrationProgress, WindowsClearMigrationRecord,
    WindowsClearMigrationRequest, WindowsClearRestoreBatchResult, WindowsClearScan,
    WindowsClearScanSource, WindowsClearScanner, WindowsClearSettingsProvider,
};
use app_material::ThemeMode;
use eframe::egui;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

type ScanResult = Result<WindowsClearScan, String>;
type HistoryResult = Result<Vec<WindowsClearMigrationRecord>, String>;
type MigrationResult = Result<WindowsClearMigrationBatchResult, String>;
type RestoreResult = Result<WindowsClearRestoreBatchResult, String>;

struct LockingProcess {
    row: ProcessManagementRow,
    resource_paths: Vec<String>,
}

struct LockScan {
    processes: Vec<LockingProcess>,
    scan_errors: Vec<String>,
    skipped_process_ids: Vec<u32>,
    candidate_count: usize,
}

pub(super) struct WindowsClearPanel {
    scanner: Arc<dyn WindowsClearScanner>,
    migration: Arc<dyn WindowsClearMigrationExecutor>,
    activity_tasks: ActivityTaskHandle,
    settings: Arc<dyn WindowsClearSettingsProvider>,
    process_provider: Arc<dyn ProcessManagementProvider>,
    resource_searcher: Arc<dyn OpenResourceSearcher>,
    sources: Vec<WindowsClearScanSource>,
    target_root: String,
    copy_settings: WindowsClearCopySettings,
    scan: Option<WindowsClearScan>,
    scan_receiver: Option<Receiver<ScanResult>>,
    history: Vec<WindowsClearMigrationRecord>,
    history_receiver: Option<Receiver<HistoryResult>>,
    history_refresh_requested: bool,
    history_loaded: bool,
    selected: BTreeMap<String, bool>,
    scan_error: Option<String>,
    settings_error: Option<String>,
    history_error: Option<String>,
    scan_busy: bool,
    migration_receiver: Option<Receiver<MigrationResult>>,
    migration_progress: Arc<Mutex<WindowsClearMigrationProgress>>,
    migration_cancellation: CancellationToken,
    migration_pause: PauseToken,
    migration_busy: bool,
    migration_cancelled: bool,
    migration_result: Option<Vec<app_core::windows_clear::WindowsClearMigrationOutcome>>,
    existing_target_confirmed: bool,
    migrate_confirmed: bool,
    migrate_phrase: String,
    restore_receiver: Option<Receiver<RestoreResult>>,
    restore_busy: bool,
    restore_result: Option<String>,
    restore_confirmed: BTreeMap<String, bool>,
    restore_phrases: BTreeMap<String, String>,
    restore_batch_confirmed: BTreeMap<String, bool>,
    restore_batch_phrases: BTreeMap<String, String>,
    remove_history_confirmed: BTreeMap<String, bool>,
    remove_history_phrases: BTreeMap<String, String>,
    lock_scan: Option<LockScan>,
    lock_scan_receiver: Option<Receiver<Result<LockScan, String>>>,
    lock_scan_cancellation: CancellationToken,
    lock_scan_busy: bool,
    lock_selection: BTreeSet<u32>,
    lock_stop_confirmed: bool,
    lock_stop_phrase: String,
    lock_stop_receiver:
        Option<Receiver<Result<app_core::process_management::StopProcessTreeResult, String>>>,
    lock_stop_busy: bool,
    lock_stop_result: Option<app_core::process_management::StopProcessTreeResult>,
    lock_error: Option<String>,
}

impl WindowsClearPanel {
    pub(super) fn new(activity_tasks: ActivityTaskHandle) -> Self {
        Self::with_providers(
            Arc::new(app_platform_windows::WindowsClearFolderScanner),
            Arc::new(app_platform_windows::WindowsClearMigration),
            Arc::new(app_platform_windows::WindowsClearSettings),
            Arc::new(app_platform_windows::WindowsProcessProvider),
            Arc::new(app_platform_windows::WindowsOpenResourceSearcher),
            activity_tasks,
        )
    }

    fn with_providers(
        scanner: Arc<dyn WindowsClearScanner>,
        migration: Arc<dyn WindowsClearMigrationExecutor>,
        settings: Arc<dyn WindowsClearSettingsProvider>,
        process_provider: Arc<dyn ProcessManagementProvider>,
        resource_searcher: Arc<dyn OpenResourceSearcher>,
        activity_tasks: ActivityTaskHandle,
    ) -> Self {
        let (history_sender, history_receiver) = mpsc::channel();
        let history_provider = Arc::clone(&migration);
        std::thread::spawn(move || {
            let _ = history_sender.send(
                history_provider
                    .history()
                    .map_err(|error| error.to_string()),
            );
        });
        Self {
            scanner,
            migration,
            activity_tasks,
            settings,
            process_provider,
            resource_searcher,
            sources: app_platform_windows::windows_clear_default_scan_sources(),
            target_root: app_platform_windows::windows_clear_default_target_root(),
            copy_settings: app_platform_windows::windows_clear_default_copy_settings(),
            scan: None,
            scan_receiver: None,
            history: Vec::new(),
            history_receiver: Some(history_receiver),
            history_refresh_requested: false,
            history_loaded: false,
            selected: BTreeMap::new(),
            scan_error: None,
            settings_error: None,
            history_error: None,
            scan_busy: false,
            migration_receiver: None,
            migration_progress: Arc::new(Mutex::new(WindowsClearMigrationProgress::default())),
            migration_cancellation: CancellationToken::default(),
            migration_pause: PauseToken::default(),
            migration_busy: false,
            migration_cancelled: false,
            migration_result: None,
            existing_target_confirmed: false,
            migrate_confirmed: false,
            migrate_phrase: String::new(),
            restore_receiver: None,
            restore_busy: false,
            restore_result: None,
            restore_confirmed: BTreeMap::new(),
            restore_phrases: BTreeMap::new(),
            restore_batch_confirmed: BTreeMap::new(),
            restore_batch_phrases: BTreeMap::new(),
            remove_history_confirmed: BTreeMap::new(),
            remove_history_phrases: BTreeMap::new(),
            lock_scan: None,
            lock_scan_receiver: None,
            lock_scan_cancellation: CancellationToken::default(),
            lock_scan_busy: false,
            lock_selection: BTreeSet::new(),
            lock_stop_confirmed: false,
            lock_stop_phrase: String::new(),
            lock_stop_receiver: None,
            lock_stop_busy: false,
            lock_stop_result: None,
            lock_error: None,
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.scan_busy
            || self.migration_busy
            || self.restore_busy
            || self.lock_scan_busy
            || self.lock_stop_busy
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language_id: language::Language,
        other_busy: bool,
    ) {
        material_card(ui, theme, |ui| {
            ui.heading(text(language_id, "windows_clear_title"));
            ui.label(text(language_id, "windows_clear_description"));
            ui.label(text(language_id, "windows_clear_safety"));
            self.show_sources(ui, language_id, other_busy);
            self.show_scan(ui, language_id, other_busy);
            self.show_lock_scan(ui, language_id, other_busy);
            self.show_migration(ui, language_id, other_busy);
            self.show_history(ui, language_id, other_busy);
        });
        if self.is_busy() {
            ui.ctx().request_repaint_after(Duration::from_millis(120));
        }
    }

    pub(super) fn poll(&mut self, context: &egui::Context, language_id: language::Language) {
        if let Some(receiver) = &self.history_receiver {
            match receiver.try_recv() {
                Ok(Ok(history)) => {
                    self.history = history;
                    self.history_loaded = true;
                    self.history_receiver = None;
                }
                Ok(Err(error)) => {
                    self.history_error = Some(error);
                    self.history_receiver = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.history_error =
                        Some(text(language_id, "windows_clear_history_worker_exited").to_owned());
                    self.history_receiver = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if self.history_receiver.is_none() && self.history_refresh_requested {
            self.history_refresh_requested = false;
            self.refresh_history();
        }
        if let Some(receiver) = &self.scan_receiver {
            match receiver.try_recv() {
                Ok(Ok(scan)) => {
                    self.scan = Some(scan);
                    self.scan_receiver = None;
                    self.scan_busy = false;
                }
                Ok(Err(error)) => {
                    self.scan_error = Some(error);
                    self.scan_receiver = None;
                    self.scan_busy = false;
                }
                Err(TryRecvError::Disconnected) => {
                    self.scan_error =
                        Some(text(language_id, "windows_clear_scan_worker_exited").to_owned());
                    self.scan_receiver = None;
                    self.scan_busy = false;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.migration_receiver {
            match receiver.try_recv() {
                Ok(Ok(result)) => {
                    self.migration_cancelled = result.cancelled;
                    self.migration_result = Some(result.outcomes);
                    self.migration_receiver = None;
                    self.migration_busy = false;
                    self.migrate_confirmed = false;
                    self.migrate_phrase.clear();
                    self.existing_target_confirmed = false;
                    self.refresh_history();
                }
                Ok(Err(error)) => {
                    self.scan_error = Some(error);
                    self.migration_receiver = None;
                    self.migration_busy = false;
                    self.migrate_confirmed = false;
                    self.migrate_phrase.clear();
                    self.existing_target_confirmed = false;
                }
                Err(TryRecvError::Disconnected) => {
                    self.scan_error =
                        Some(text(language_id, "windows_clear_migration_worker_exited").to_owned());
                    self.migration_receiver = None;
                    self.migration_busy = false;
                    self.migrate_confirmed = false;
                    self.migrate_phrase.clear();
                    self.existing_target_confirmed = false;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.restore_receiver {
            match receiver.try_recv() {
                Ok(Ok(result)) => {
                    self.restore_result = Some(
                        result
                            .outcomes
                            .iter()
                            .map(|item| item.message.as_str())
                            .collect::<Vec<_>>()
                            .join("\n"),
                    );
                    self.restore_receiver = None;
                    self.restore_busy = false;
                    self.refresh_history();
                }
                Ok(Err(error)) => {
                    self.history_error = Some(error);
                    self.restore_receiver = None;
                    self.restore_busy = false;
                }
                Err(TryRecvError::Disconnected) => {
                    self.history_error =
                        Some(text(language_id, "windows_clear_restore_worker_exited").to_owned());
                    self.restore_receiver = None;
                    self.restore_busy = false;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.lock_scan_receiver {
            match receiver.try_recv() {
                Ok(Ok(scan)) => {
                    self.lock_scan = Some(scan);
                    self.lock_scan_receiver = None;
                    self.lock_scan_busy = false;
                }
                Ok(Err(error)) => {
                    self.lock_error = Some(error);
                    self.lock_scan_receiver = None;
                    self.lock_scan_busy = false;
                }
                Err(TryRecvError::Disconnected) => {
                    self.lock_error =
                        Some(text(language_id, "windows_clear_lock_worker_exited").to_owned());
                    self.lock_scan_receiver = None;
                    self.lock_scan_busy = false;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.lock_stop_receiver {
            match receiver.try_recv() {
                Ok(Ok(result)) => {
                    self.lock_stop_result = Some(result);
                    self.lock_stop_receiver = None;
                    self.lock_stop_busy = false;
                    self.lock_selection.clear();
                    self.lock_scan = None;
                    self.lock_stop_confirmed = false;
                    self.lock_stop_phrase.clear();
                }
                Ok(Err(error)) => {
                    self.lock_error = Some(error);
                    self.lock_stop_receiver = None;
                    self.lock_stop_busy = false;
                }
                Err(TryRecvError::Disconnected) => {
                    self.lock_error =
                        Some(text(language_id, "windows_clear_lock_worker_exited").to_owned());
                    self.lock_stop_receiver = None;
                    self.lock_stop_busy = false;
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(120));
        }
    }

    fn show_sources(
        &mut self,
        ui: &mut egui::Ui,
        language_id: language::Language,
        other_busy: bool,
    ) {
        ui.separator();
        ui.strong(text(language_id, "windows_clear_sources"));
        let mut changed = false;
        ui.add_enabled_ui(!self.is_busy() && !other_busy, |ui| {
            let mut remove = None;
            for (index, source) in self.sources.iter_mut().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    changed |= ui.checkbox(&mut source.enabled, &source.label).changed();
                    ui.small(&source.path);
                    if ui
                        .button(text(language_id, "windows_clear_remove_source"))
                        .clicked()
                    {
                        remove = Some(index);
                    }
                });
            }
            if let Some(index) = remove {
                self.sources.remove(index);
                changed = true;
            }
            if ui
                .button(text(language_id, "windows_clear_add_source"))
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                    let path = path.to_string_lossy().into_owned();
                    if !self
                        .sources
                        .iter()
                        .any(|source| source.path.eq_ignore_ascii_case(&path))
                    {
                        let label = Path::new(&path)
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .filter(|name| !name.trim().is_empty())
                            .unwrap_or_else(|| "Custom".to_owned());
                        let mut target_subdir = label.clone();
                        let mut suffix = 2usize;
                        while self
                            .sources
                            .iter()
                            .any(|source| source.target_subdir.eq_ignore_ascii_case(&target_subdir))
                        {
                            target_subdir = format!("{label}_{suffix}");
                            suffix += 1;
                        }
                        self.sources.push(WindowsClearScanSource {
                            enabled: true,
                            label,
                            path,
                            target_subdir,
                        });
                        changed = true;
                    }
                }
            }
        });
        let mut copy_settings_changed = false;
        ui.add_enabled_ui(!self.is_busy() && !other_busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                copy_settings_changed |= ui
                    .checkbox(
                        &mut self.copy_settings.parallel_copy,
                        text(language_id, "windows_clear_parallel_copy"),
                    )
                    .changed();
                if self.copy_settings.parallel_copy {
                    copy_settings_changed |= ui
                        .add(
                            egui::Slider::new(&mut self.copy_settings.parallelism, 2..=16)
                                .text(text(language_id, "windows_clear_parallelism")),
                        )
                        .changed();
                }
            });
        });
        if changed {
            self.scan = None;
            self.selected.clear();
            self.existing_target_confirmed = false;
            self.lock_scan = None;
            self.lock_selection.clear();
            self.lock_stop_confirmed = false;
            self.lock_stop_phrase.clear();
            self.lock_stop_result = None;
            self.migrate_confirmed = false;
            self.migrate_phrase.clear();
            self.save_settings();
        } else if copy_settings_changed {
            self.save_settings();
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !self.is_busy() && !other_busy,
                    egui::Button::new(text(language_id, "windows_clear_scan")),
                )
                .clicked()
            {
                self.start_scan(language_id);
            }
            if self.scan_busy {
                crate::loading(ui, text(language_id, "windows_clear_scanning"));
            }
        });
    }

    fn show_scan(&mut self, ui: &mut egui::Ui, language_id: language::Language, other_busy: bool) {
        let controls_busy = self.is_busy() || other_busy;
        if let Some(scan) = &self.scan {
            ui.separator();
            ui.strong(language::text_with_values(
                language_id,
                "windows_clear_scan_summary",
                &[
                    ("directories", scan.scanned_directory_count.to_string()),
                    ("candidates", scan.candidates.len().to_string()),
                    ("incomplete", scan.incomplete_parent_paths.len().to_string()),
                ],
            ));
            for error in &scan.scan_errors {
                ui.colored_label(app_material::warning(), error);
            }
            egui::ScrollArea::vertical()
                .max_height(240.0)
                .show(ui, |ui| {
                    for candidate in &scan.candidates {
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            let mut selected =
                                self.selected.get(&candidate.path).copied().unwrap_or(false);
                            if ui
                                .add_enabled(
                                    !controls_busy,
                                    egui::Checkbox::new(
                                        &mut selected,
                                        text(language_id, "windows_clear_select_candidate"),
                                    ),
                                )
                                .changed()
                            {
                                self.selected.insert(candidate.path.clone(), selected);
                                self.existing_target_confirmed = false;
                                self.migrate_confirmed = false;
                                self.migrate_phrase.clear();
                                self.lock_scan = None;
                                self.lock_selection.clear();
                                self.lock_stop_confirmed = false;
                                self.lock_stop_phrase.clear();
                                self.lock_stop_result = None;
                            }
                            ui.strong(&candidate.name);
                            ui.label(language::text_with_values(
                                language_id,
                                "windows_clear_candidate_summary",
                                &[
                                    ("source", candidate.label.clone()),
                                    ("size", format_bytes(candidate.byte_count)),
                                ],
                            ));
                            ui.small(&candidate.path);
                        });
                    }
                });
        }
        if let Some(error) = &self.scan_error {
            ui.colored_label(app_material::error(), detail(language_id, error));
        }
        if let Some(error) = &self.settings_error {
            ui.colored_label(app_material::error(), detail(language_id, error));
        }
        let selected = self.selected.values().any(|value| *value);
        if ui
            .add_enabled(
                selected && !controls_busy,
                egui::Button::new(text(language_id, "windows_clear_check_locks")),
            )
            .clicked()
        {
            self.start_lock_scan(language_id);
        }
    }

    fn show_lock_scan(
        &mut self,
        ui: &mut egui::Ui,
        language_id: language::Language,
        other_busy: bool,
    ) {
        let controls_busy = self.is_busy() || other_busy;
        ui.separator();
        ui.strong(text(language_id, "windows_clear_lock_title"));
        ui.label(text(language_id, "windows_clear_lock_description"));
        if self.lock_scan_busy {
            ui.horizontal(|ui| {
                crate::loading(ui, text(language_id, "windows_clear_lock_scanning"));
                if ui
                    .button(text(language_id, "windows_clear_cancel_lock_scan"))
                    .clicked()
                {
                    self.lock_scan_cancellation.cancel();
                }
            });
        }
        if let Some(error) = &self.lock_error {
            ui.colored_label(app_material::error(), detail(language_id, error));
        }
        let mut start_lock_stop = false;
        if let Some(scan) = self.lock_scan.as_ref() {
            ui.label(language::text_with_values(
                language_id,
                "windows_clear_lock_summary",
                &[
                    ("directories", scan.candidate_count.to_string()),
                    ("processes", scan.processes.len().to_string()),
                    ("errors", scan.scan_errors.len().to_string()),
                    ("skipped", scan.skipped_process_ids.len().to_string()),
                ],
            ));
            for error in &scan.scan_errors {
                ui.colored_label(app_material::warning(), error);
            }
            if scan.processes.is_empty() && scan.scan_errors.is_empty() {
                ui.label(text(language_id, "windows_clear_no_locking_processes"));
            }
            egui::ScrollArea::vertical()
                .max_height(220.0)
                .show(ui, |ui| {
                    for item in &scan.processes {
                        let process = &item.row.process;
                        let protected = !item.row.protection_reason.is_empty();
                        let mut checked = self.lock_selection.contains(&process.process_id);
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add_enabled(
                                    !protected && !controls_busy,
                                    egui::Checkbox::new(
                                        &mut checked,
                                        text(language_id, "windows_clear_select_to_stop"),
                                    ),
                                )
                                .changed()
                            {
                                if checked {
                                    self.lock_selection.insert(process.process_id);
                                } else {
                                    self.lock_selection.remove(&process.process_id);
                                }
                                self.lock_stop_confirmed = false;
                                self.lock_stop_phrase.clear();
                                self.lock_stop_result = None;
                            }
                            ui.strong(format!("{} · PID {}", process.name, process.process_id));
                            if protected {
                                ui.colored_label(
                                    app_material::warning(),
                                    &item.row.protection_reason,
                                );
                            }
                        });
                        for path in &item.resource_paths {
                            ui.small(path);
                        }
                    }
                });
            ui.checkbox(
                &mut self.lock_stop_confirmed,
                text(language_id, "windows_clear_stop_warning"),
            );
            ui.horizontal_wrapped(|ui| {
                ui.label(language::text_with_values(
                    language_id,
                    "windows_clear_enter_phrase",
                    &[("phrase", app_core::windows_clear::WINDOWS_CLEAR_STOP_PROCESSES_CONFIRMATION.to_owned())],
                ));
                ui.text_edit_singleline(&mut self.lock_stop_phrase);
                let stoppable_selected = scan.processes.iter().any(|item| {
                    self.lock_selection.contains(&item.row.process.process_id)
                        && item.row.protection_reason.is_empty()
                });
                if ui.add_enabled(
                    stoppable_selected
                        && self.lock_stop_confirmed
                        && self.lock_stop_phrase == app_core::windows_clear::WINDOWS_CLEAR_STOP_PROCESSES_CONFIRMATION
                        && !controls_busy,
                    egui::Button::new(text(language_id, "windows_clear_stop_selected")),
                ).clicked() {
                    start_lock_stop = true;
                }
            });
        }
        if start_lock_stop {
            self.start_lock_stop(language_id);
        }
        if let Some(result) = &self.lock_stop_result {
            for item in &result.results {
                ui.label(format!(
                    "PID {} {}: {}",
                    item.process_id, item.name, item.message
                ));
            }
        }
    }

    fn show_migration(
        &mut self,
        ui: &mut egui::Ui,
        language_id: language::Language,
        other_busy: bool,
    ) {
        let controls_busy = self.is_busy() || other_busy;
        ui.separator();
        ui.strong(text(language_id, "windows_clear_migrate_title"));
        let mut settings_changed = false;
        ui.add_enabled_ui(!controls_busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(text(language_id, "windows_clear_target_root"));
                settings_changed |= ui.text_edit_singleline(&mut self.target_root).changed();
                if ui
                    .button(text(language_id, "windows_clear_choose_folder"))
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new().pick_folder() {
                        self.target_root = path.to_string_lossy().into_owned();
                        settings_changed = true;
                    }
                }
            })
        });
        if settings_changed {
            self.existing_target_confirmed = false;
            self.migrate_confirmed = false;
            self.migrate_phrase.clear();
            self.save_settings();
        }
        let existing_target_selected = self.selected_candidates().iter().any(|candidate| {
            Path::new(&self.target_root)
                .join(&candidate.target_subdir)
                .join(&candidate.name)
                .exists()
        });
        if existing_target_selected {
            ui.colored_label(
                app_material::error(),
                text(language_id, "windows_clear_existing_target_warning"),
            );
            ui.add_enabled(
                !controls_busy,
                egui::Checkbox::new(
                    &mut self.existing_target_confirmed,
                    text(language_id, "windows_clear_allow_merge"),
                ),
            );
        }
        ui.add_enabled(
            !controls_busy,
            egui::Checkbox::new(
                &mut self.migrate_confirmed,
                text(language_id, "windows_clear_confirm_migrate"),
            ),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(language::text_with_values(
                language_id,
                "windows_clear_enter_phrase",
                &[(
                    "phrase",
                    app_core::windows_clear::WINDOWS_CLEAR_MIGRATE_CONFIRMATION.to_owned(),
                )],
            ));
            ui.text_edit_singleline(&mut self.migrate_phrase);
            if ui
                .add_enabled(
                    !self.selected_candidates().is_empty()
                        && (!existing_target_selected || self.existing_target_confirmed)
                        && self.migrate_confirmed
                        && self.migrate_phrase
                            == app_core::windows_clear::WINDOWS_CLEAR_MIGRATE_CONFIRMATION
                        && !controls_busy,
                    egui::Button::new(text(language_id, "windows_clear_migrate_selected")),
                )
                .clicked()
            {
                self.start_migration(language_id);
            }
        });
        if self.migration_busy {
            let progress = self
                .migration_progress
                .lock()
                .map(|p| p.clone())
                .unwrap_or_default();
            ui.label(language::text_with_values(
                language_id,
                "windows_clear_progress",
                &[
                    ("completed", progress.completed.to_string()),
                    ("total", progress.total.to_string()),
                    (
                        "current",
                        progress.current_name.unwrap_or_else(|| "—".to_owned()),
                    ),
                    ("copied", format_bytes(progress.copied_bytes)),
                    ("total_bytes", format_bytes(progress.total_bytes)),
                ],
            ));
            let fraction = if progress.total_bytes > 0 {
                progress.copied_bytes as f32 / progress.total_bytes as f32
            } else if progress.total > 0 {
                progress.completed as f32 / progress.total as f32
            } else {
                0.0
            };
            ui.add(egui::ProgressBar::new(fraction.clamp(0.0, 1.0)).show_percentage());
            ui.horizontal_wrapped(|ui| {
                if !self.migration_cancellation.is_cancelled()
                    && ui
                        .button(text(language_id, "windows_clear_stop_after_current"))
                        .clicked()
                {
                    self.migration_cancellation.cancel();
                    self.migration_pause.resume();
                }
                if self.migration_pause.is_paused() {
                    if ui
                        .button(text(language_id, "windows_clear_resume"))
                        .clicked()
                    {
                        self.migration_pause.resume();
                    }
                } else if !self.migration_cancellation.is_cancelled()
                    && ui
                        .button(text(language_id, "windows_clear_pause"))
                        .clicked()
                {
                    self.migration_pause.pause();
                }
            });
        }
        if self.migration_cancelled && !self.migration_busy {
            ui.colored_label(
                app_material::warning(),
                text(language_id, "windows_clear_cancelled"),
            );
        }
        if let Some(outcomes) = &self.migration_result {
            for outcome in outcomes {
                ui.colored_label(
                    if outcome.succeeded {
                        app_material::success()
                    } else {
                        app_material::error()
                    },
                    format!(
                        "{}: {}",
                        text(
                            language_id,
                            if outcome.succeeded {
                                "windows_clear_migration_succeeded"
                            } else {
                                "windows_clear_migration_failed"
                            }
                        ),
                        outcome.message
                    ),
                );
                if let Some(record) = &outcome.record {
                    ui.small(format!("{} → {}", record.source_path, record.target_path));
                }
            }
        }
        if let Some(result) = &self.restore_result {
            ui.label(result);
        }
    }

    fn show_history(
        &mut self,
        ui: &mut egui::Ui,
        language_id: language::Language,
        other_busy: bool,
    ) {
        let controls_busy = self.is_busy() || other_busy;
        ui.separator();
        ui.horizontal(|ui| {
            ui.strong(text(language_id, "windows_clear_history"));
            if ui
                .add_enabled(
                    !controls_busy,
                    egui::Button::new(text(language_id, "windows_clear_refresh_history")),
                )
                .clicked()
            {
                self.refresh_history();
            }
            if self.history_receiver.is_some() {
                crate::loading(ui, text(language_id, "windows_clear_loading_history"));
            }
        });
        if let Some(error) = &self.history_error {
            ui.colored_label(app_material::error(), detail(language_id, error));
        }
        if self.history.is_empty() && self.history_loaded {
            ui.label(text(language_id, "windows_clear_history_empty"));
        }
        let history = self.history.clone();
        let mut anchors = BTreeMap::<String, (String, usize)>::new();
        for record in &history {
            let key = record
                .batch_id
                .as_deref()
                .filter(|id| !id.trim().is_empty())
                .unwrap_or(&record.id)
                .to_owned();
            let item = anchors.entry(key).or_insert_with(|| (record.id.clone(), 0));
            item.1 += 1;
        }
        for record in history {
            let batch_key = record
                .batch_id
                .as_deref()
                .filter(|id| !id.trim().is_empty())
                .unwrap_or(&record.id)
                .to_owned();
            let (anchor_id, batch_size) = anchors
                .get(&batch_key)
                .cloned()
                .unwrap_or_else(|| (record.id.clone(), 1));
            let show_batch = batch_size > 1 && anchor_id == record.id;
            let mut restore_confirmed = self
                .restore_confirmed
                .get(&record.id)
                .copied()
                .unwrap_or(false);
            let mut restore_phrase = self
                .restore_phrases
                .get(&record.id)
                .cloned()
                .unwrap_or_default();
            let mut remove_confirmed = self
                .remove_history_confirmed
                .get(&record.id)
                .copied()
                .unwrap_or(false);
            let mut remove_phrase = self
                .remove_history_phrases
                .get(&record.id)
                .cloned()
                .unwrap_or_default();
            let mut batch_confirmed = self
                .restore_batch_confirmed
                .get(&batch_key)
                .copied()
                .unwrap_or(false);
            let mut batch_phrase = self
                .restore_batch_phrases
                .get(&batch_key)
                .cloned()
                .unwrap_or_default();
            let mut do_restore = false;
            let mut do_batch = false;
            let mut do_remove = false;
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.strong(format!("{} · {}", record.name, format_bytes(record.size_bytes)));
                ui.small(format!("{}: {}", text(language_id, "windows_clear_source"), record.source_path));
                ui.small(format!("{}: {}", text(language_id, "windows_clear_destination"), record.target_path));
                ui.checkbox(&mut restore_confirmed, text(language_id, "windows_clear_confirm_restore"));
                ui.horizontal_wrapped(|ui| {
                    ui.label(language::text_with_values(language_id, "windows_clear_enter_phrase", &[("phrase", app_core::windows_clear::WINDOWS_CLEAR_RESTORE_CONFIRMATION.to_owned())]));
                    ui.text_edit_singleline(&mut restore_phrase);
                    if ui.add_enabled(
                        restore_confirmed && restore_phrase == app_core::windows_clear::WINDOWS_CLEAR_RESTORE_CONFIRMATION && !controls_busy,
                        egui::Button::new(text(language_id, "windows_clear_restore_one")),
                    ).clicked() { do_restore = true; }
                });
                if show_batch {
                    ui.label(language::text_with_values(language_id, "windows_clear_batch_count", &[("count", batch_size.to_string())]));
                    ui.checkbox(&mut batch_confirmed, text(language_id, "windows_clear_confirm_restore_batch"));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(language::text_with_values(language_id, "windows_clear_enter_phrase", &[("phrase", app_core::windows_clear::WINDOWS_CLEAR_RESTORE_BATCH_CONFIRMATION.to_owned())]));
                        ui.text_edit_singleline(&mut batch_phrase);
                        if ui.add_enabled(batch_confirmed && batch_phrase == app_core::windows_clear::WINDOWS_CLEAR_RESTORE_BATCH_CONFIRMATION && !controls_busy, egui::Button::new(text(language_id, "windows_clear_restore_batch"))).clicked() { do_batch = true; }
                    });
                }
                ui.checkbox(&mut remove_confirmed, text(language_id, "windows_clear_confirm_remove_history"));
                ui.horizontal_wrapped(|ui| {
                    ui.label(language::text_with_values(language_id, "windows_clear_enter_phrase", &[("phrase", app_core::windows_clear::WINDOWS_CLEAR_REMOVE_HISTORY_CONFIRMATION.to_owned())]));
                    ui.text_edit_singleline(&mut remove_phrase);
                    if ui.add_enabled(remove_confirmed && remove_phrase == app_core::windows_clear::WINDOWS_CLEAR_REMOVE_HISTORY_CONFIRMATION && !controls_busy, egui::Button::new(text(language_id, "windows_clear_remove_history"))).clicked() { do_remove = true; }
                });
            });
            self.restore_confirmed
                .insert(record.id.clone(), restore_confirmed);
            self.restore_phrases
                .insert(record.id.clone(), restore_phrase.clone());
            self.remove_history_confirmed
                .insert(record.id.clone(), remove_confirmed);
            self.remove_history_phrases
                .insert(record.id.clone(), remove_phrase.clone());
            if show_batch {
                self.restore_batch_confirmed
                    .insert(batch_key.clone(), batch_confirmed);
                self.restore_batch_phrases
                    .insert(batch_key.clone(), batch_phrase.clone());
            }
            if do_restore {
                self.start_restore(
                    record.id.clone(),
                    restore_confirmed,
                    restore_phrase,
                    language_id,
                );
            }
            if do_batch {
                self.start_restore_batch(anchor_id, batch_confirmed, batch_phrase, language_id);
            }
            if do_remove {
                self.remove_history(
                    record.id.clone(),
                    remove_confirmed,
                    remove_phrase,
                    language_id,
                );
            }
        }
    }

    fn start_scan(&mut self, language_id: language::Language) {
        if self.is_busy() {
            return;
        }
        let scanner = Arc::clone(&self.scanner);
        let sources = self.sources.clone();
        let mut task = self.activity_tasks.begin(
            text(language_id, "windows_clear_task_scan"),
            text(language_id, "nav_cleanup"),
            false,
        );
        task.progress(
            text(language_id, "windows_clear_task_scan_stage"),
            None,
            None,
            "",
        );
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = windows_clear::scan_windows_clear_folders(scanner.as_ref(), &sources)
                .map_err(|error| error.to_string());
            match &result {
                Ok(scan) => {
                    let summary = language::text_with_values(
                        language_id,
                        "windows_clear_scan_summary",
                        &[
                            ("directories", scan.scanned_directory_count.to_string()),
                            ("candidates", scan.candidates.len().to_string()),
                            ("incomplete", scan.incomplete_parent_paths.len().to_string()),
                        ],
                    );
                    task.finish(
                        if scan.incomplete_parent_paths.is_empty() && scan.scan_errors.is_empty() {
                            OperationStatus::Success
                        } else {
                            OperationStatus::Partial
                        },
                        summary,
                    );
                }
                Err(error) => task.finish(OperationStatus::Failure, detail(language_id, error)),
            }
            let _ = sender.send(result);
        });
        self.scan_receiver = Some(receiver);
        self.scan_busy = true;
        self.scan = None;
        self.selected.clear();
        self.existing_target_confirmed = false;
        self.scan_error = None;
    }

    fn save_settings(&mut self) {
        self.settings_error = self
            .settings
            .save(&self.target_root, &self.sources, self.copy_settings)
            .err()
            .map(|error| error.to_string());
    }

    fn selected_candidates(&self) -> Vec<WindowsClearCandidate> {
        self.scan
            .as_ref()
            .map(|scan| {
                scan.candidates
                    .iter()
                    .filter(|candidate| {
                        self.selected.get(&candidate.path).copied().unwrap_or(false)
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    fn start_migration(&mut self, language_id: language::Language) {
        if self.is_busy() {
            return;
        }
        let candidates = self.selected_candidates();
        if candidates.is_empty() {
            return;
        }
        let target = self.target_root.clone();
        let confirmed = self.migrate_confirmed;
        let phrase = self.migrate_phrase.clone();
        let allow_merge = self.existing_target_confirmed;
        let cancellation = CancellationToken::default();
        let pause = PauseToken::default();
        self.migration_cancellation = cancellation.clone();
        self.migration_pause = pause.clone();
        let total_bytes = candidates.iter().fold(0u64, |sum, candidate| {
            sum.saturating_add(candidate.byte_count)
        });
        let progress = Arc::new(Mutex::new(WindowsClearMigrationProgress {
            completed: 0,
            total: candidates.len(),
            current_name: candidates.first().map(|item| item.name.clone()),
            copied_bytes: 0,
            total_bytes,
        }));
        self.migration_progress = Arc::clone(&progress);
        let executor = Arc::clone(&self.migration);
        let copy_settings = self.copy_settings;
        let mut task = self.activity_tasks.begin(
            text(language_id, "windows_clear_task_migrate"),
            text(language_id, "nav_cleanup"),
            true,
        );
        task.progress(
            text(language_id, "windows_clear_task_migration_stage"),
            Some(0),
            Some(total_bytes),
            "",
        );
        let task = Arc::new(Mutex::new(task));
        let progress_task = Arc::clone(&task);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = windows_clear::run_windows_clear_migrations_cancellable(
                executor.as_ref(),
                WindowsClearMigrationRequest {
                    candidates: &candidates,
                    target_root: &target,
                    confirmed,
                    phrase: &phrase,
                    allow_existing_target_merge: allow_merge,
                    cancellation: &cancellation,
                    pause: &pause,
                    copy_settings,
                },
                move |update| {
                    if let Ok(mut task) = progress_task.lock() {
                        task.progress(
                            text(language_id, "windows_clear_task_migration_stage"),
                            Some(update.copied_bytes),
                            Some(update.total_bytes),
                            update.current_name.clone().unwrap_or_default(),
                        );
                    }
                    if let Ok(mut current) = progress.lock() {
                        *current = update;
                    }
                },
            )
            .map_err(|error| error.to_string());
            match &result {
                Ok(batch) => {
                    let succeeded = batch.outcomes.iter().filter(|item| item.succeeded).count();
                    let failed = batch.outcomes.len().saturating_sub(succeeded);
                    let summary = language::text_with_values(
                        language_id,
                        "windows_clear_task_outcomes",
                        &[
                            ("succeeded", succeeded.to_string()),
                            ("failed", failed.to_string()),
                        ],
                    );
                    let status = if batch.cancelled {
                        OperationStatus::Cancelled
                    } else if failed == 0 {
                        OperationStatus::Success
                    } else if succeeded > 0 {
                        OperationStatus::Partial
                    } else {
                        OperationStatus::Failure
                    };
                    if let Ok(mut task) = task.lock() {
                        task.finish(status, summary);
                    }
                }
                Err(error) => {
                    if let Ok(mut task) = task.lock() {
                        task.finish(OperationStatus::Failure, detail(language_id, error));
                    }
                }
            }
            let _ = sender.send(result);
        });
        self.migration_receiver = Some(receiver);
        self.migration_busy = true;
        self.migration_cancelled = false;
        self.migration_result = None;
        self.existing_target_confirmed = false;
        self.migrate_confirmed = false;
        self.migrate_phrase.clear();
        self.scan_error = None;
    }

    fn refresh_history(&mut self) {
        if self.history_receiver.is_some() {
            self.history_refresh_requested = true;
            return;
        }
        let executor = Arc::clone(&self.migration);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(executor.history().map_err(|error| error.to_string()));
        });
        self.history_receiver = Some(receiver);
        self.history_error = None;
    }

    fn start_restore(
        &mut self,
        record_id: String,
        confirmed: bool,
        phrase: String,
        language_id: language::Language,
    ) {
        if self.is_busy() {
            return;
        }
        let executor = Arc::clone(&self.migration);
        let settings = self.copy_settings;
        let mut task = self.activity_tasks.begin(
            text(language_id, "windows_clear_task_restore"),
            text(language_id, "nav_cleanup"),
            false,
        );
        task.progress(
            text(language_id, "windows_clear_task_restore_stage"),
            None,
            None,
            "",
        );
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = windows_clear::run_windows_clear_restore(
                executor.as_ref(),
                &record_id,
                settings,
                confirmed,
                &phrase,
            )
            .map(|record| WindowsClearRestoreBatchResult {
                outcomes: vec![app_core::windows_clear::WindowsClearMigrationOutcome {
                    message: format!("{} restored.", record.name),
                    record: Some(record),
                    succeeded: true,
                }],
            })
            .map_err(|error| error.to_string());
            match &result {
                Ok(batch) => {
                    let succeeded = batch.outcomes.iter().filter(|item| item.succeeded).count();
                    let failed = batch.outcomes.len().saturating_sub(succeeded);
                    let summary = language::text_with_values(
                        language_id,
                        "windows_clear_task_outcomes",
                        &[
                            ("succeeded", succeeded.to_string()),
                            ("failed", failed.to_string()),
                        ],
                    );
                    task.finish(
                        if failed == 0 {
                            OperationStatus::Success
                        } else if succeeded > 0 {
                            OperationStatus::Partial
                        } else {
                            OperationStatus::Failure
                        },
                        summary,
                    );
                }
                Err(error) => task.finish(OperationStatus::Failure, detail(language_id, error)),
            }
            let _ = sender.send(result);
        });
        self.restore_receiver = Some(receiver);
        self.restore_busy = true;
        self.restore_result = None;
    }

    fn start_restore_batch(
        &mut self,
        anchor_id: String,
        confirmed: bool,
        phrase: String,
        language_id: language::Language,
    ) {
        if self.is_busy() {
            return;
        }
        let executor = Arc::clone(&self.migration);
        let settings = self.copy_settings;
        let mut task = self.activity_tasks.begin(
            text(language_id, "windows_clear_task_restore_batch"),
            text(language_id, "nav_cleanup"),
            false,
        );
        task.progress(
            text(language_id, "windows_clear_task_restore_stage"),
            None,
            None,
            "",
        );
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = windows_clear::run_windows_clear_restore_batch(
                executor.as_ref(),
                &anchor_id,
                settings,
                confirmed,
                &phrase,
            )
            .map_err(|error| error.to_string());
            match &result {
                Ok(batch) => {
                    let succeeded = batch.outcomes.iter().filter(|item| item.succeeded).count();
                    let failed = batch.outcomes.len().saturating_sub(succeeded);
                    let summary = language::text_with_values(
                        language_id,
                        "windows_clear_task_outcomes",
                        &[
                            ("succeeded", succeeded.to_string()),
                            ("failed", failed.to_string()),
                        ],
                    );
                    task.finish(
                        if failed == 0 {
                            OperationStatus::Success
                        } else if succeeded > 0 {
                            OperationStatus::Partial
                        } else {
                            OperationStatus::Failure
                        },
                        summary,
                    );
                }
                Err(error) => task.finish(OperationStatus::Failure, detail(language_id, error)),
            }
            let _ = sender.send(result);
        });
        self.restore_receiver = Some(receiver);
        self.restore_busy = true;
        self.restore_result = None;
    }

    fn remove_history(
        &mut self,
        record_id: String,
        confirmed: bool,
        phrase: String,
        language_id: language::Language,
    ) {
        if self.is_busy() {
            return;
        }
        match windows_clear::remove_windows_clear_history_record(
            self.migration.as_ref(),
            &record_id,
            confirmed,
            &phrase,
        ) {
            Ok(()) => {
                self.history.retain(|record| record.id != record_id);
                self.restore_confirmed.remove(&record_id);
                self.restore_phrases.remove(&record_id);
                self.remove_history_confirmed.remove(&record_id);
                self.remove_history_phrases.remove(&record_id);
                self.history_error = None;
            }
            Err(error) => self.history_error = Some(error.to_string()),
        }
        let _ = language_id;
    }

    fn start_lock_scan(&mut self, language_id: language::Language) {
        if self.is_busy() {
            return;
        }
        let candidates = self.selected_candidates();
        if candidates.is_empty() {
            return;
        }
        if candidates.len() > 50 {
            self.lock_error = Some(text(language_id, "windows_clear_lock_limit").to_owned());
            return;
        }
        let provider = Arc::clone(&self.process_provider);
        let searcher = Arc::clone(&self.resource_searcher);
        let cancellation = CancellationToken::default();
        self.lock_scan_cancellation = cancellation.clone();
        let worker_cancellation = cancellation;
        let mut task = self.activity_tasks.begin(
            text(language_id, "windows_clear_task_lock_scan"),
            text(language_id, "nav_cleanup"),
            true,
        );
        let candidate_total = candidates.len() as u64;
        task.progress(
            text(language_id, "windows_clear_task_lock_scan_stage"),
            Some(0),
            Some(candidate_total),
            "",
        );
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = (|| {
                let processes = provider.snapshot().map_err(|error| error.to_string())?;
                let environment = ProcessManagementEnvironment {
                    logical_processor_count: provider
                        .logical_processor_count()
                        .map_err(|error| error.to_string())?,
                    physical_memory_bytes: provider
                        .physical_memory_bytes()
                        .map_err(|error| error.to_string())?,
                    current_process_id: provider.current_process_id(),
                    windows_directory: provider.windows_directory(),
                    tool_root: provider.tool_root(),
                };
                let rows =
                    build_process_management_snapshot(&processes, &processes, 1.0, &environment);
                let by_id = rows
                    .into_iter()
                    .map(|row| (row.process.process_id, row))
                    .collect::<BTreeMap<_, _>>();
                let mut paths = BTreeMap::<u32, BTreeSet<String>>::new();
                let mut errors = Vec::new();
                let mut skipped = BTreeSet::new();
                for (index, candidate) in candidates.iter().enumerate() {
                    if worker_cancellation.is_cancelled() {
                        return Err("WindowsClear lock scan cancelled.".to_owned());
                    }
                    match searcher.search(&candidate.path, &worker_cancellation) {
                        Ok(matches) => {
                            for item in matches.into_iter().filter(|item| {
                                windows_clear::windows_clear_resource_is_within_source(
                                    &item.resource_path,
                                    &candidate.path,
                                )
                            }) {
                                if by_id.contains_key(&item.process_id) {
                                    paths
                                        .entry(item.process_id)
                                        .or_default()
                                        .insert(item.resource_path);
                                } else {
                                    skipped.insert(item.process_id);
                                }
                            }
                        }
                        Err(error) => errors.push(format!("{}: {error}", candidate.path)),
                    }
                    task.progress(
                        text(language_id, "windows_clear_task_lock_scan_stage"),
                        Some((index + 1) as u64),
                        Some(candidate_total),
                        candidate.label.clone(),
                    );
                }
                let locking = paths
                    .into_iter()
                    .filter_map(|(process_id, paths)| {
                        by_id.get(&process_id).cloned().map(|row| LockingProcess {
                            row,
                            resource_paths: paths.into_iter().collect(),
                        })
                    })
                    .collect();
                Ok(LockScan {
                    processes: locking,
                    scan_errors: errors,
                    skipped_process_ids: skipped.into_iter().collect(),
                    candidate_count: candidates.len(),
                })
            })();
            if worker_cancellation.is_cancelled() {
                task.finish(
                    OperationStatus::Cancelled,
                    text(language_id, "windows_clear_task_cancelled_summary"),
                );
            } else {
                match &result {
                    Ok(scan) => {
                        let summary = language::text_with_values(
                            language_id,
                            "windows_clear_lock_summary",
                            &[
                                ("directories", scan.candidate_count.to_string()),
                                ("processes", scan.processes.len().to_string()),
                                ("errors", scan.scan_errors.len().to_string()),
                                ("skipped", scan.skipped_process_ids.len().to_string()),
                            ],
                        );
                        task.finish(
                            if scan.scan_errors.is_empty() && scan.skipped_process_ids.is_empty() {
                                OperationStatus::Success
                            } else {
                                OperationStatus::Partial
                            },
                            summary,
                        );
                    }
                    Err(error) => task.finish(OperationStatus::Failure, detail(language_id, error)),
                }
            }
            let _ = sender.send(result);
        });
        self.lock_scan_receiver = Some(receiver);
        self.lock_scan_busy = true;
        self.lock_scan = None;
        self.lock_selection.clear();
        self.lock_stop_confirmed = false;
        self.lock_stop_phrase.clear();
        self.lock_error = None;
        self.lock_stop_result = None;
    }

    fn start_lock_stop(&mut self, language_id: language::Language) {
        if self.is_busy()
            || !self.lock_stop_confirmed
            || self.lock_stop_phrase
                != app_core::windows_clear::WINDOWS_CLEAR_STOP_PROCESSES_CONFIRMATION
        {
            return;
        }
        let Some(scan) = &self.lock_scan else {
            return;
        };
        let selected = scan
            .processes
            .iter()
            .filter(|item| {
                self.lock_selection.contains(&item.row.process.process_id)
                    && item.row.protection_reason.is_empty()
            })
            .map(|item| item.row.process.clone())
            .collect::<Vec<_>>();
        if selected.is_empty() {
            self.lock_error = Some(text(language_id, "windows_clear_select_process").to_owned());
            return;
        }
        let provider = Arc::clone(&self.process_provider);
        let mut task = self.activity_tasks.begin(
            text(language_id, "windows_clear_task_stop_processes"),
            text(language_id, "nav_cleanup"),
            false,
        );
        task.progress(
            text(language_id, "windows_clear_task_stop_processes_stage"),
            None,
            None,
            "",
        );
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = stop_selected_process_trees(provider.as_ref(), &selected);
            match &result {
                Ok(report) => {
                    let summary = language::text_with_values(
                        language_id,
                        "windows_clear_task_process_result",
                        &[
                            ("stopped", report.stopped_count.to_string()),
                            ("failed", report.failed_count.to_string()),
                        ],
                    );
                    task.finish(
                        if report.failed_count == 0 {
                            OperationStatus::Success
                        } else if report.stopped_count > 0 {
                            OperationStatus::Partial
                        } else {
                            OperationStatus::Failure
                        },
                        summary,
                    );
                }
                Err(error) => task.finish(
                    OperationStatus::Failure,
                    detail(language_id, &error.to_string()),
                ),
            }
            let _ = sender.send(result.map_err(|error| error.to_string()));
        });
        self.lock_stop_receiver = Some(receiver);
        self.lock_stop_busy = true;
        self.lock_error = None;
    }
}

fn text(language_id: language::Language, key: &str) -> &'static str {
    language::text(language_id, key)
}

fn detail(language_id: language::Language, error: &str) -> String {
    language::text_with_values(
        language_id,
        "windows_clear_error_detail",
        &[("detail", error.to_owned())],
    )
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1_073_741_824 {
        format!("{:.2} GiB", bytes as f64 / 1_073_741_824.0)
    } else if bytes >= 1_048_576 {
        format!("{:.1} MiB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1_024 {
        format!("{:.1} KiB", bytes as f64 / 1_024.0)
    } else {
        format!("{bytes} B")
    }
}
