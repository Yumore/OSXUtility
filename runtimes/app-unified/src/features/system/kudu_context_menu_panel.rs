use crate::activity_task_handle::ActivityTaskHandle;
use crate::activity_task_reporter::ActivityTaskReporter;
use app_core::cancellation::CancellationToken;
use app_core::kudu_config::KuduSettingsProvider;
use app_core::kudu_context_menu::{
    apply_kudu_context_menu_updates, filter_kudu_context_menu_entries,
    group_kudu_context_menu_entries, kudu_context_menu_base_entries,
    prepare_kudu_context_menu_apply, selected_kudu_context_menu_actions, KuduContextMenuAction,
    KuduContextMenuActionRequest, KuduContextMenuApplyProgress, KuduContextMenuApplyResult,
    KuduContextMenuEntry, KuduContextMenuFilters, KuduContextMenuProvider,
    KuduContextMenuScanProgress, KuduContextMenuScanResult, KuduContextMenuScope,
    KuduContextMenuSource, KuduContextMenuStatus,
};
use app_core::status::OperationStatus;
use eframe::egui;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

type ScanResultReceiver = mpsc::Receiver<Result<KuduContextMenuScanResult, String>>;
type ScanProgressReceiver = mpsc::Receiver<KuduContextMenuScanProgress>;
type ApplyResultReceiver = mpsc::Receiver<Result<KuduContextMenuApplyResult, String>>;
type ApplyProgressReceiver = mpsc::Receiver<KuduContextMenuApplyProgress>;
type SettingsReceiver = mpsc::Receiver<Result<bool, String>>;

pub(super) struct KuduContextMenuPanel {
    activity_tasks: ActivityTaskHandle,
    scan_activity: Option<ActivityTaskReporter>,
    apply_activity: Option<ActivityTaskReporter>,
    provider: Arc<dyn KuduContextMenuProvider>,
    settings: Arc<dyn KuduSettingsProvider>,
    scan: Option<KuduContextMenuScanResult>,
    scan_receiver: Option<ScanResultReceiver>,
    scan_progress_receiver: Option<ScanProgressReceiver>,
    scan_progress: Option<KuduContextMenuScanProgress>,
    scan_cancellation: CancellationToken,
    scan_requested: bool,
    scan_started: bool,
    apply_receiver: Option<ApplyResultReceiver>,
    apply_progress_receiver: Option<ApplyProgressReceiver>,
    apply_progress: Option<KuduContextMenuApplyProgress>,
    apply_cancellation: CancellationToken,
    running_action: Option<KuduContextMenuAction>,
    filters: KuduContextMenuFilters,
    selected_ids: HashSet<String>,
    expanded_groups: HashSet<String>,
    pending_delete: Option<Vec<KuduContextMenuActionRequest>>,
    apply_result: Option<KuduContextMenuApplyResult>,
    error: Option<String>,
    notice_dismissed: bool,
    notice_loaded: bool,
    notice_load_started: bool,
    notice_receiver: Option<SettingsReceiver>,
    notice_save_receiver: Option<mpsc::Receiver<Result<(), String>>>,
    show_errors: bool,
    history_events: Vec<(String, String, String)>,
}

impl KuduContextMenuPanel {
    pub(super) fn new(
        provider: Arc<dyn KuduContextMenuProvider>,
        settings: Arc<dyn KuduSettingsProvider>,
        activity_tasks: ActivityTaskHandle,
    ) -> Self {
        Self {
            activity_tasks,
            scan_activity: None,
            apply_activity: None,
            provider,
            settings,
            scan: None,
            scan_receiver: None,
            scan_progress_receiver: None,
            scan_progress: None,
            scan_cancellation: CancellationToken::default(),
            scan_requested: false,
            scan_started: false,
            apply_receiver: None,
            apply_progress_receiver: None,
            apply_progress: None,
            apply_cancellation: CancellationToken::default(),
            running_action: None,
            filters: KuduContextMenuFilters::default(),
            selected_ids: HashSet::new(),
            expanded_groups: HashSet::new(),
            pending_delete: None,
            apply_result: None,
            error: None,
            notice_dismissed: false,
            notice_loaded: false,
            notice_load_started: false,
            notice_receiver: None,
            notice_save_receiver: None,
            show_errors: false,
            history_events: Vec::new(),
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.scan_receiver.is_some() || self.apply_receiver.is_some()
    }

    pub(super) fn take_history_event(&mut self) -> Option<(String, String, String)> {
        if self.history_events.is_empty() {
            None
        } else {
            Some(self.history_events.remove(0))
        }
    }

    pub(super) fn refresh_on_entry(&mut self) {
        self.scan_requested = true;
    }

    pub(super) fn poll(
        &mut self,
        context: &egui::Context,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        if !self.notice_load_started {
            self.load_notice_preference();
        }
        self.poll_notice_preference(language);
        self.poll_notice_save(language);
        self.poll_scan_progress(language);
        self.poll_scan(language);
        self.poll_apply_progress(language);
        self.poll_apply(language);
        if self.scan_requested && !other_operations_busy && !self.busy() {
            self.scan_requested = false;
            self.start_scan(language);
        }
        if self.busy() {
            context.request_repaint_after(Duration::from_millis(150));
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        if !self.scan_started && !self.busy() {
            self.scan_requested = true;
        }
        egui::ScrollArea::vertical()
            .id_salt("unified_windows_context_menu_page")
            .show(ui, |ui| {
                crate::material_card(ui, theme, |ui| {
                    ui.heading(context_text(language, "context_menu_title"));
                    ui.label(context_text(language, "context_menu_description"));
                    if let Some(error) = &self.error {
                        ui.colored_label(app_material::error(), error);
                    }
                    self.render_windows_11_notice(ui, language);
                    self.render_scan_controls(ui, other_operations_busy, language);
                    self.render_progress(ui, language);
                    self.render_apply_result(ui, language);
                    ui.separator();
                    self.render_entries(ui, theme, other_operations_busy, language);
                    self.render_admin_prompt(ui, other_operations_busy, language);
                    self.render_bulk_actions(ui, other_operations_busy, language);
                    self.render_delete_confirmation(ui, theme, other_operations_busy, language);
                });
            });
    }

    fn load_notice_preference(&mut self) {
        self.notice_load_started = true;
        let settings = Arc::clone(&self.settings);
        let (sender, receiver) = mpsc::channel();
        self.notice_receiver = Some(receiver);
        thread::spawn(move || {
            let result = settings.read_config().map(|config| {
                config
                    .and_then(|root| {
                        root.pointer("/settings/ui/contextMenuWin11NoticeDismissed")
                            .cloned()
                    })
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false)
            });
            let _ = sender.send(result);
        });
    }

    fn poll_notice_preference(&mut self, language: crate::language::Language) {
        let Some(receiver) = self.notice_receiver.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(dismissed)) => {
                self.notice_dismissed = dismissed;
                self.notice_loaded = true;
                self.notice_receiver = None;
            }
            Ok(Err(error)) => {
                self.error = Some(error);
                self.notice_loaded = true;
                self.notice_receiver = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error =
                    Some(context_text(language, "context_menu_error_settings_reader").to_owned());
                self.notice_loaded = true;
                self.notice_receiver = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn poll_notice_save(&mut self, language: crate::language::Language) {
        let Some(receiver) = self.notice_save_receiver.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(())) => {
                self.notice_save_receiver = None;
            }
            Ok(Err(error)) => {
                self.error = Some(
                    context_text(language, "context_menu_error_save_notice")
                        .replace("{error}", &error),
                );
                self.notice_save_receiver = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error =
                    Some(context_text(language, "context_menu_error_settings_writer").to_owned());
                self.notice_save_receiver = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn poll_scan(&mut self, language: crate::language::Language) {
        let Some(receiver) = self.scan_receiver.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(scan)) => {
                let (system, third_party, unknown) = context_menu_source_counts(&scan.entries);
                let summary = context_text(language, "context_menu_activity_scan_summary")
                    .replace("{total}", &scan.entries.len().to_string())
                    .replace("{system}", &system.to_string())
                    .replace("{third_party}", &third_party.to_string())
                    .replace("{unknown}", &unknown.to_string())
                    .replace("{duration}", &scan.scan_duration_ms.to_string());
                let status = if scan.cancelled {
                    OperationStatus::Cancelled
                } else {
                    OperationStatus::Success
                };
                self.finish_scan_activity(status, summary);
                self.scan = Some(scan);
                self.selected_ids.clear();
                self.expanded_groups.clear();
                self.scan_receiver = None;
                self.scan_progress_receiver = None;
                self.scan_progress = None;
                self.apply_result = None;
                self.error = None;
            }
            Ok(Err(error)) => {
                if let Some(activity) = self.scan_activity.as_ref() {
                    activity.log(crate::activity_task_reporter::bounded_activity_detail(
                        &error,
                    ));
                }
                self.finish_scan_activity(
                    OperationStatus::Failure,
                    context_text(language, "context_menu_activity_scan_failed"),
                );
                self.error = Some(error);
                self.scan_receiver = None;
                self.scan_progress_receiver = None;
                self.scan_progress = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.finish_scan_activity(
                    OperationStatus::Unknown,
                    context_text(language, "context_menu_activity_scan_unknown"),
                );
                self.error =
                    Some(context_text(language, "context_menu_error_scan_worker").to_owned());
                self.scan_receiver = None;
                self.scan_progress_receiver = None;
                self.scan_progress = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn poll_scan_progress(&mut self, language: crate::language::Language) {
        if let Some(receiver) = &self.scan_progress_receiver {
            while let Ok(progress) = receiver.try_recv() {
                if let Some(activity) = self.scan_activity.as_mut() {
                    let stage = context_text(language, "context_menu_scanning");
                    activity.progress(
                        stage,
                        Some(progress.current as u64),
                        Some(progress.total as u64),
                        "",
                    );
                }
                self.scan_progress = Some(progress);
            }
        }
    }

    fn poll_apply(&mut self, language: crate::language::Language) {
        let Some(receiver) = self.apply_receiver.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(result)) => {
                if let Some(scan) = &mut self.scan {
                    apply_kudu_context_menu_updates(scan, &result);
                }
                for update in &result.updates {
                    self.selected_ids.remove(&update.entry_id);
                }
                let action = self.running_action.take();
                let summary = context_text(language, "context_menu_history_result")
                    .replace("{succeeded}", &result.succeeded.to_string())
                    .replace("{failed}", &result.failed.to_string())
                    .replace(
                        "{cancelled}",
                        if result.cancelled {
                            context_text(language, "context_menu_history_cancelled")
                        } else {
                            ""
                        },
                    );
                let status = context_menu_apply_status(&result);
                const MAX_ACTIVITY_DETAILS: usize = 40;
                let mut logged = 0usize;
                if let Some(activity) = self.apply_activity.as_ref() {
                    for error in result.errors.iter().take(MAX_ACTIVITY_DETAILS) {
                        activity.log(crate::activity_task_reporter::bounded_activity_detail(
                            &format!("{}: {}", error.display_name, error.reason),
                        ));
                        logged += 1;
                    }
                    let remaining = MAX_ACTIVITY_DETAILS.saturating_sub(logged);
                    for update in result.updates.iter().take(remaining) {
                        let name = self
                            .scan
                            .as_ref()
                            .and_then(|scan| {
                                scan.entries
                                    .iter()
                                    .find(|entry| entry.id == update.entry_id)
                            })
                            .map(|entry| entry.display_name.as_str())
                            .unwrap_or(&update.entry_id);
                        let outcome = if update.deleted {
                            "deleted"
                        } else {
                            update.status.as_str()
                        };
                        activity.log(crate::activity_task_reporter::bounded_activity_detail(
                            &format!("{name}: {outcome}"),
                        ));
                        logged += 1;
                    }
                    let omitted = result
                        .errors
                        .len()
                        .saturating_add(result.updates.len())
                        .saturating_sub(logged);
                    if omitted > 0 {
                        activity.log(
                            crate::activity_task_reporter::activity_output_truncated_notice(
                                language, omitted,
                            ),
                        );
                    }
                }
                self.finish_apply_activity(status, summary);
                self.history_events.push((
                    context_text(language, "context_menu_history_action")
                        .replace("{action}", context_action_label(language, action)),
                    context_text(language, "context_menu_title").to_owned(),
                    context_text(language, "context_menu_history_result")
                        .replace("{succeeded}", &result.succeeded.to_string())
                        .replace("{failed}", &result.failed.to_string())
                        .replace(
                            "{cancelled}",
                            if result.cancelled {
                                context_text(language, "context_menu_history_cancelled")
                            } else {
                                ""
                            },
                        ),
                ));
                self.apply_result = Some(result);
                self.apply_receiver = None;
                self.apply_progress_receiver = None;
                self.apply_progress = None;
                self.error = None;
            }
            Ok(Err(error)) => {
                self.running_action = None;
                if let Some(activity) = self.apply_activity.as_ref() {
                    activity.log(crate::activity_task_reporter::bounded_activity_detail(
                        &error,
                    ));
                }
                self.finish_apply_activity(
                    OperationStatus::Failure,
                    context_text(language, "context_menu_history_failed_detail"),
                );
                self.history_events.push((
                    context_text(language, "context_menu_history_failed").to_owned(),
                    context_text(language, "context_menu_title").to_owned(),
                    context_text(language, "context_menu_history_failed_detail").to_owned(),
                ));
                self.error = Some(error);
                self.apply_receiver = None;
                self.apply_progress_receiver = None;
                self.apply_progress = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.running_action = None;
                self.finish_apply_activity(
                    OperationStatus::Unknown,
                    context_text(language, "context_menu_activity_apply_unknown"),
                );
                self.history_events.push((
                    context_text(language, "context_menu_history_failed").to_owned(),
                    context_text(language, "context_menu_title").to_owned(),
                    context_text(language, "context_menu_error_operation_worker").to_owned(),
                ));
                self.error =
                    Some(context_text(language, "context_menu_error_operation_worker").to_owned());
                self.apply_receiver = None;
                self.apply_progress_receiver = None;
                self.apply_progress = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn poll_apply_progress(&mut self, language: crate::language::Language) {
        if let Some(receiver) = &self.apply_progress_receiver {
            while let Ok(progress) = receiver.try_recv() {
                if let Some(activity) = self.apply_activity.as_mut() {
                    activity.progress(
                        context_text(language, "context_menu_activity_applying"),
                        Some(progress.current as u64),
                        Some(progress.total as u64),
                        "",
                    );
                }
                self.apply_progress = Some(progress);
            }
        }
    }

    fn start_scan(&mut self, language: crate::language::Language) {
        if self.busy() {
            return;
        }
        self.scan_started = true;
        self.scan = None;
        self.selected_ids.clear();
        self.pending_delete = None;
        self.apply_result = None;
        self.error = None;
        self.scan_progress = None;
        self.scan_cancellation = CancellationToken::default();
        let cancellation = self.scan_cancellation.clone();
        let mut activity = self.activity_tasks.begin_cancellable(
            context_text(language, "context_menu_scanning"),
            context_text(language, "context_menu_title"),
            cancellation.clone(),
        );
        activity.progress(
            context_text(language, "context_menu_scanning"),
            None,
            None,
            "",
        );
        self.scan_activity = Some(activity);
        let provider = Arc::clone(&self.provider);
        let (result_sender, result_receiver) = mpsc::channel();
        let (progress_sender, progress_receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = provider.scan(&cancellation, &|progress| {
                let _ = progress_sender.send(progress);
            });
            let _ = result_sender.send(result);
        });
        self.scan_receiver = Some(result_receiver);
        self.scan_progress_receiver = Some(progress_receiver);
    }

    fn cancel_scan(&mut self) {
        self.scan_cancellation.cancel();
    }

    fn begin_apply(
        &mut self,
        actions: Vec<KuduContextMenuActionRequest>,
        delete_confirmed: bool,
        language: crate::language::Language,
    ) {
        if self.busy() {
            return;
        }
        let Some(scan) = &self.scan else {
            return;
        };
        let request = match prepare_kudu_context_menu_apply(scan, &actions, delete_confirmed) {
            Ok(request) => request,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        self.running_action = request.actions.first().map(|request| request.action);
        self.error = None;
        self.apply_result = None;
        self.apply_progress = None;
        self.apply_cancellation = CancellationToken::default();
        let cancellation = self.apply_cancellation.clone();
        let activity_title = context_text(language, "context_menu_history_action").replace(
            "{action}",
            context_action_label(language, self.running_action),
        );
        let mut activity = self.activity_tasks.begin_cancellable(
            activity_title,
            context_text(language, "context_menu_title"),
            cancellation.clone(),
        );
        activity.progress(
            context_text(language, "context_menu_activity_applying"),
            None,
            None,
            "",
        );
        self.apply_activity = Some(activity);
        let provider = Arc::clone(&self.provider);
        let (result_sender, result_receiver) = mpsc::channel();
        let (progress_sender, progress_receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = provider.apply(&request, &cancellation, &|progress| {
                let _ = progress_sender.send(progress);
            });
            let _ = result_sender.send(result);
        });
        self.apply_receiver = Some(result_receiver);
        self.apply_progress_receiver = Some(progress_receiver);
    }

    fn request_action(
        &mut self,
        actions: Vec<KuduContextMenuActionRequest>,
        language: crate::language::Language,
    ) {
        if actions
            .iter()
            .any(|action| action.action == KuduContextMenuAction::Delete)
        {
            self.pending_delete = Some(actions);
        } else {
            self.begin_apply(actions, false, language);
        }
    }

    fn finish_scan_activity(&mut self, status: OperationStatus, summary: impl Into<String>) {
        if let Some(mut activity) = self.scan_activity.take() {
            activity.finish(status, summary);
        }
    }

    fn finish_apply_activity(&mut self, status: OperationStatus, summary: impl Into<String>) {
        if let Some(mut activity) = self.apply_activity.take() {
            activity.finish(status, summary);
        }
    }

    fn render_windows_11_notice(&mut self, ui: &mut egui::Ui, language: crate::language::Language) {
        if self.notice_dismissed || !self.notice_loaded {
            return;
        }
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.strong(context_text(language, "context_menu_windows_11_note"));
                    ui.label(context_text(
                        language,
                        "context_menu_windows_11_description",
                    ));
                });
                if ui
                    .button(context_text(language, "context_menu_got_it"))
                    .clicked()
                {
                    self.notice_dismissed = true;
                    let settings = Arc::clone(&self.settings);
                    let (sender, receiver) = mpsc::channel();
                    thread::spawn(move || {
                        let result = settings
                            .update_setting("ui.contextMenuWin11NoticeDismissed", Value::Bool(true))
                            .map(|_| ());
                        let _ = sender.send(result);
                    });
                    self.notice_save_receiver = Some(receiver);
                }
            });
        });
        ui.add_space(8.0);
    }

    fn render_scan_controls(
        &mut self,
        ui: &mut egui::Ui,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        ui.horizontal_wrapped(|ui| {
            let label = if self.scan.is_some() {
                context_text(language, "context_menu_rescan")
            } else {
                context_text(language, "context_menu_scan")
            };
            if ui
                .add_enabled(
                    !self.busy() && !other_operations_busy,
                    egui::Button::new(label),
                )
                .clicked()
            {
                self.start_scan(language);
            }
            if self.scan_receiver.is_some()
                && ui
                    .button(context_text(language, "context_menu_cancel_scan"))
                    .clicked()
            {
                self.cancel_scan();
            }
            if let Some(scan) = &self.scan {
                ui.small(
                    context_text(language, "context_menu_scan_summary")
                        .replace("{count}", &scan.scanned.to_string())
                        .replace("{duration}", &scan.scan_duration_ms.to_string()),
                );
            }
        });
        if let Some(scan) = &self.scan {
            if scan.cancelled {
                ui.colored_label(
                    app_material::error(),
                    context_text(language, "context_menu_scan_cancelled"),
                );
            }
        } else if self.scan_receiver.is_some() {
            crate::loading(ui, context_text(language, "context_menu_scanning"));
        } else if !self.scan_started {
            ui.label(context_text(language, "context_menu_run_scan_prompt"));
        }
    }

    fn render_progress(&self, ui: &mut egui::Ui, language: crate::language::Language) {
        if let Some(progress) = &self.scan_progress {
            ui.add(
                egui::ProgressBar::new(progress_ratio(progress.current, progress.total)).text(
                    context_text(language, "context_menu_scan_progress")
                        .replace("{current}", &progress.current.to_string())
                        .replace("{total}", &progress.total.to_string())
                        .replace("{label}", &progress.current_label),
                ),
            );
        }
        if let Some(progress) = &self.apply_progress {
            ui.add(
                egui::ProgressBar::new(progress_ratio(progress.current, progress.total)).text(
                    context_text(language, "context_menu_update_progress")
                        .replace("{current}", &progress.current.to_string())
                        .replace("{total}", &progress.total.to_string())
                        .replace("{label}", &progress.current_label),
                ),
            );
        }
    }

    fn render_apply_result(&mut self, ui: &mut egui::Ui, language: crate::language::Language) {
        let Some(result) = self.apply_result.clone() else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.strong(
                context_text(language, "context_menu_result_summary")
                    .replace("{succeeded}", &result.succeeded.to_string())
                    .replace("{failed}", &result.failed.to_string()),
            );
            if result.failed > 0
                && ui
                    .button(if self.show_errors {
                        context_text(language, "context_menu_hide_failure_details")
                    } else {
                        context_text(language, "context_menu_show_failure_details")
                    })
                    .clicked()
            {
                self.show_errors = !self.show_errors;
            }
        });
        if self.show_errors {
            for error in &result.errors {
                ui.colored_label(
                    app_material::error(),
                    format!("{}: {}", error.display_name, error.reason),
                );
            }
        }
    }

    fn render_entries(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        let Some(scan) = &self.scan else {
            return;
        };
        let base_entries = kudu_context_menu_base_entries(&scan.entries);
        self.render_filters(ui, &base_entries, language);
        let visible = filter_kudu_context_menu_entries(&base_entries, &self.filters);
        if visible.is_empty() {
            ui.label(context_text(language, "context_menu_no_filter_matches"));
            return;
        }
        let groups = group_kudu_context_menu_entries(&visible);
        for group in groups {
            let group_id = format!("binary:{}", group.binary);
            let expanded = self.expanded_groups.contains(&group_id);
            crate::material_card(ui, theme, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let mut selected = !group.entries.is_empty()
                        && group
                            .entries
                            .iter()
                            .all(|entry| self.selected_ids.contains(&entry.id));
                    if ui
                        .add_enabled(
                            !self.busy() && !other_operations_busy,
                            egui::Checkbox::new(&mut selected, ""),
                        )
                        .changed()
                    {
                        for entry in &group.entries {
                            if selected {
                                self.selected_ids.insert(entry.id.clone());
                            } else {
                                self.selected_ids.remove(&entry.id);
                            }
                        }
                    }
                    ui.strong(&group.binary);
                    ui.small(
                        context_text(language, "context_menu_group_count")
                            .replace("{count}", &group.entries.len().to_string()),
                    );
                    if ui
                        .button(if expanded {
                            context_text(language, "context_menu_collapse")
                        } else {
                            context_text(language, "context_menu_expand")
                        })
                        .clicked()
                    {
                        if expanded {
                            self.expanded_groups.remove(&group_id);
                        } else {
                            self.expanded_groups.insert(group_id.clone());
                        }
                    }
                });
                if expanded {
                    ui.separator();
                    for entry in &group.entries {
                        self.render_entry(ui, entry, other_operations_busy, language);
                    }
                }
            });
            ui.add_space(6.0);
        }
    }

    fn render_filters(
        &mut self,
        ui: &mut egui::Ui,
        entries: &[KuduContextMenuEntry],
        language: crate::language::Language,
    ) {
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.filters.search)
                    .desired_width(240.0)
                    .hint_text(context_text(language, "context_menu_search_hint")),
            );
            egui::ComboBox::from_id_salt("unified_context_menu_scope")
                .selected_text(
                    self.filters
                        .scope
                        .map(|scope| context_scope_label(language, scope))
                        .unwrap_or(context_text(language, "context_menu_all_scopes")),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.filters.scope,
                        None,
                        context_text(language, "context_menu_all_scopes"),
                    );
                    for scope in available_scopes(entries, language) {
                        ui.selectable_value(
                            &mut self.filters.scope,
                            Some(scope),
                            context_scope_label(language, scope),
                        );
                    }
                });
            egui::ComboBox::from_id_salt("unified_context_menu_source")
                .selected_text(
                    self.filters
                        .source
                        .map(|source| context_source_label(language, source))
                        .unwrap_or(context_text(language, "context_menu_all_sources")),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.filters.source,
                        None,
                        context_text(language, "context_menu_all_sources"),
                    );
                    for source in available_sources(entries) {
                        ui.selectable_value(
                            &mut self.filters.source,
                            Some(source),
                            context_source_label(language, source),
                        );
                    }
                });
            egui::ComboBox::from_id_salt("unified_context_menu_status")
                .selected_text(
                    self.filters
                        .status
                        .map(|status| context_status_label(language, status))
                        .unwrap_or(context_text(language, "context_menu_all_statuses")),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.filters.status,
                        None,
                        context_text(language, "context_menu_all_statuses"),
                    );
                    ui.selectable_value(
                        &mut self.filters.status,
                        Some(KuduContextMenuStatus::Enabled),
                        context_text(language, "context_menu_enabled"),
                    );
                    ui.selectable_value(
                        &mut self.filters.status,
                        Some(KuduContextMenuStatus::Disabled),
                        context_text(language, "context_menu_disabled"),
                    );
                });
        });
    }

    fn render_entry(
        &mut self,
        ui: &mut egui::Ui,
        entry: &KuduContextMenuEntry,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        ui.horizontal_wrapped(|ui| {
            let mut selected = self.selected_ids.contains(&entry.id);
            if ui
                .add_enabled(
                    !entry.protected && !self.busy() && !other_operations_busy,
                    egui::Checkbox::new(&mut selected, ""),
                )
                .changed()
            {
                if selected {
                    self.selected_ids.insert(entry.id.clone());
                } else {
                    self.selected_ids.remove(&entry.id);
                }
            }
            ui.strong(&entry.display_name);
            ui.small(context_scope_label(language, entry.scope));
            if entry.kind == app_core::kudu_context_menu::KuduContextMenuKind::Handler {
                ui.small(context_text(language, "context_menu_handler"));
            }
            if entry.requires_admin {
                ui.colored_label(
                    app_material::warning(),
                    context_text(language, "context_menu_administrator"),
                );
            }
            ui.small(context_status_label(language, entry.status));
            ui.small(context_source_label(language, entry.source));
            let detail = entry
                .command
                .as_deref()
                .or(entry.dll_path.as_deref())
                .or(entry.clsid.as_deref())
                .unwrap_or(&entry.key_path);
            ui.label(egui::RichText::new(detail).monospace().small().weak());
            if !entry.protected {
                let action = if entry.status == KuduContextMenuStatus::Enabled {
                    KuduContextMenuAction::Disable
                } else {
                    KuduContextMenuAction::Enable
                };
                let action_label = context_action_label(language, Some(action));
                if ui
                    .add_enabled(
                        !self.busy() && !other_operations_busy,
                        egui::Button::new(action_label),
                    )
                    .clicked()
                {
                    self.request_action(
                        vec![KuduContextMenuActionRequest {
                            entry_id: entry.id.clone(),
                            action,
                        }],
                        language,
                    );
                }
                if ui
                    .add_enabled(
                        !self.busy() && !other_operations_busy,
                        egui::Button::new(context_text(language, "context_menu_delete_ellipsis")),
                    )
                    .clicked()
                {
                    self.request_action(
                        vec![KuduContextMenuActionRequest {
                            entry_id: entry.id.clone(),
                            action: KuduContextMenuAction::Delete,
                        }],
                        language,
                    );
                }
            }
        });
        ui.separator();
    }

    fn render_admin_prompt(
        &mut self,
        ui: &mut egui::Ui,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        if self.selected_ids.is_empty() || self.provider.is_elevated() {
            return;
        }
        let needs_admin = self.scan.as_ref().is_some_and(|scan| {
            scan.entries.iter().any(|entry| {
                self.selected_ids.contains(&entry.id) && entry.requires_admin && !entry.protected
            })
        });
        if !needs_admin {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                app_material::warning(),
                context_text(language, "context_menu_admin_required"),
            );
            if ui
                .add_enabled(
                    !other_operations_busy && !self.busy(),
                    egui::Button::new(context_text(language, "context_menu_relaunch_admin")),
                )
                .clicked()
            {
                if let Err(error) = self.provider.relaunch_as_admin() {
                    self.error = Some(error);
                }
            }
        });
    }

    fn render_bulk_actions(
        &mut self,
        ui: &mut egui::Ui,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        let count = self.selected_ids.len();
        if count == 0 {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(
                context_text(language, "context_menu_selected_count")
                    .replace("{count}", &count.to_string()),
            );
            for (label, action) in [
                (
                    context_text(language, "context_menu_disable_selected"),
                    KuduContextMenuAction::Disable,
                ),
                (
                    context_text(language, "context_menu_enable_selected"),
                    KuduContextMenuAction::Enable,
                ),
                (
                    context_text(language, "context_menu_delete_selected"),
                    KuduContextMenuAction::Delete,
                ),
            ] {
                if ui
                    .add_enabled(
                        !self.busy() && !other_operations_busy,
                        egui::Button::new(label),
                    )
                    .clicked()
                {
                    let Some(scan) = &self.scan else {
                        return;
                    };
                    let actions = selected_kudu_context_menu_actions(
                        &scan.entries,
                        &self.selected_ids,
                        action,
                    );
                    self.request_action(actions, language);
                }
            }
        });
    }

    fn render_delete_confirmation(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        let Some(requests) = self.pending_delete.as_ref() else {
            return;
        };
        let count = requests.len();
        egui::Window::new(context_text(language, "context_menu_confirm_delete_title"))
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                crate::material_card(ui, theme, |ui| {
                    ui.colored_label(
                        app_material::error(),
                        context_text(language, "context_menu_delete_warning")
                            .replace("{count}", &count.to_string()),
                    );
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !other_operations_busy && !self.busy(),
                                egui::Button::new(context_text(
                                    language,
                                    "context_menu_confirm_delete",
                                )),
                            )
                            .clicked()
                        {
                            if let Some(actions) = self.pending_delete.take() {
                                self.begin_apply(actions, true, language);
                            }
                        }
                        if ui
                            .button(context_text(language, "context_menu_cancel"))
                            .clicked()
                        {
                            self.pending_delete = None;
                        }
                    });
                });
            });
    }
}

fn progress_ratio(current: usize, total: usize) -> f32 {
    if total == 0 {
        0.0
    } else {
        (current as f32 / total as f32).clamp(0.0, 1.0)
    }
}

fn context_text(language: crate::language::Language, key: &str) -> &'static str {
    crate::language::text(language, key)
}

fn context_action_label(
    language: crate::language::Language,
    action: Option<KuduContextMenuAction>,
) -> &'static str {
    match action {
        Some(KuduContextMenuAction::Disable) => context_text(language, "context_menu_disable"),
        Some(KuduContextMenuAction::Enable) => context_text(language, "context_menu_enable"),
        Some(KuduContextMenuAction::Delete) => context_text(language, "context_menu_delete"),
        None => context_text(language, "context_menu_update"),
    }
}

fn context_menu_source_counts(entries: &[KuduContextMenuEntry]) -> (usize, usize, usize) {
    let system = entries
        .iter()
        .filter(|entry| {
            matches!(
                entry.source,
                KuduContextMenuSource::Microsoft
                    | KuduContextMenuSource::Windows
                    | KuduContextMenuSource::Defender
            )
        })
        .count();
    let unknown = entries
        .iter()
        .filter(|entry| entry.source == KuduContextMenuSource::Unknown)
        .count();
    (
        system,
        entries.len().saturating_sub(system + unknown),
        unknown,
    )
}

fn context_menu_apply_status(result: &KuduContextMenuApplyResult) -> OperationStatus {
    if (result.failed > 0 && result.succeeded > 0)
        || (result.cancelled && result.succeeded.saturating_add(result.failed) > 0)
    {
        OperationStatus::Partial
    } else if result.failed > 0 {
        OperationStatus::Failure
    } else if result.cancelled {
        OperationStatus::Cancelled
    } else {
        OperationStatus::Success
    }
}

fn available_scopes(
    entries: &[KuduContextMenuEntry],
    language: crate::language::Language,
) -> Vec<KuduContextMenuScope> {
    let mut scopes = entries.iter().map(|entry| entry.scope).collect::<Vec<_>>();
    scopes.sort_by_key(|scope| context_scope_label(language, *scope));
    scopes.dedup();
    scopes
}

fn context_scope_label(
    language: crate::language::Language,
    scope: KuduContextMenuScope,
) -> &'static str {
    match scope {
        KuduContextMenuScope::AllFiles => context_text(language, "context_menu_scope_all_files"),
        KuduContextMenuScope::Directory => context_text(language, "context_menu_scope_directories"),
        KuduContextMenuScope::DirectoryBackground => {
            context_text(language, "context_menu_scope_directory_background")
        }
        KuduContextMenuScope::Folder => context_text(language, "context_menu_scope_folders"),
        KuduContextMenuScope::Drive => context_text(language, "context_menu_scope_drives"),
        KuduContextMenuScope::AllFilesystemObjects => {
            context_text(language, "context_menu_scope_filesystem_objects")
        }
        KuduContextMenuScope::ProgId => context_text(language, "context_menu_scope_file_types"),
    }
}

fn context_status_label(
    language: crate::language::Language,
    status: KuduContextMenuStatus,
) -> &'static str {
    match status {
        KuduContextMenuStatus::Enabled => context_text(language, "context_menu_enabled"),
        KuduContextMenuStatus::Disabled => context_text(language, "context_menu_disabled"),
    }
}

fn context_source_label(
    language: crate::language::Language,
    source: KuduContextMenuSource,
) -> &'static str {
    match source {
        KuduContextMenuSource::Unknown => context_text(language, "context_menu_unknown_source"),
        _ => source.as_str(),
    }
}

fn available_sources(entries: &[KuduContextMenuEntry]) -> Vec<KuduContextMenuSource> {
    let mut sources = entries.iter().map(|entry| entry.source).collect::<Vec<_>>();
    sources.sort_by_key(|source| source.as_str());
    sources.dedup();
    sources
}
