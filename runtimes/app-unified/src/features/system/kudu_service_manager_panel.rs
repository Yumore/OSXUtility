use crate::activity_task_handle::ActivityTaskHandle;
use crate::activity_task_reporter::ActivityTaskReporter;
use app_core::kudu_service_manager::{
    matches_service_status_filter, select_recommended_services, validate_service_batch,
    validate_service_change, KuduServiceManagerProvider, ServiceBatchResult, ServiceCategory,
    ServiceRecoveryEntry, ServiceRecoveryStatus, ServiceSafety, ServiceScanReport,
    ServiceStartType, ServiceStatus, ServiceStatusFilter, WindowsService,
};
use app_core::status::OperationStatus;
use eframe::egui;
use std::collections::BTreeSet;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

type ScanReceiver = mpsc::Receiver<Result<ServiceScanReport, String>>;
type RecoveryReceiver =
    mpsc::Receiver<Result<app_core::kudu_service_manager::ServiceRecoveryListing, String>>;
type OperationReceiver = mpsc::Receiver<Result<ServiceBatchResult, String>>;

pub(super) struct KuduServiceManagerPanel {
    provider: Arc<dyn KuduServiceManagerProvider>,
    activity_tasks: ActivityTaskHandle,
    activity_language: crate::language::Language,
    report: Option<Arc<ServiceScanReport>>,
    scan_receiver: Option<ScanReceiver>,
    scan_activity: Option<ActivityTaskReporter>,
    scan_requested: bool,
    scan_started: bool,
    recovery_receiver: Option<RecoveryReceiver>,
    recovery_activity: Option<ActivityTaskReporter>,
    recovery_requested: bool,
    recovery_loaded: bool,
    recovery: Vec<ServiceRecoveryEntry>,
    recovery_unreadable: usize,
    operation_receiver: Option<OperationReceiver>,
    operation_activity: Option<ActivityTaskReporter>,
    operation_kind: Option<String>,
    target: ServiceStartType,
    selected: BTreeSet<String>,
    search: String,
    safety_filter: Option<ServiceSafety>,
    category_filter: Option<ServiceCategory>,
    status_filter: Option<ServiceStatusFilter>,
    shown: usize,
    pending_change: Option<(Vec<String>, ServiceStartType)>,
    pending_restore: Option<String>,
    pending_delete: Option<String>,
    message: Option<String>,
    error: Option<String>,
    history_events: Vec<(String, String, String)>,
}

impl KuduServiceManagerPanel {
    pub(super) fn new(
        provider: Arc<dyn KuduServiceManagerProvider>,
        activity_tasks: ActivityTaskHandle,
    ) -> Self {
        Self {
            provider,
            activity_tasks,
            activity_language: crate::language::Language::SimplifiedChinese,
            report: None,
            scan_receiver: None,
            scan_activity: None,
            scan_requested: false,
            scan_started: false,
            recovery_receiver: None,
            recovery_activity: None,
            recovery_requested: false,
            recovery_loaded: false,
            recovery: Vec::new(),
            recovery_unreadable: 0,
            operation_receiver: None,
            operation_activity: None,
            operation_kind: None,
            target: ServiceStartType::Manual,
            selected: BTreeSet::new(),
            search: String::new(),
            safety_filter: None,
            category_filter: None,
            status_filter: None,
            shown: 100,
            pending_change: None,
            pending_restore: None,
            pending_delete: None,
            message: None,
            error: None,
            history_events: Vec::new(),
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.scan_receiver.is_some()
            || self.recovery_receiver.is_some()
            || self.operation_receiver.is_some()
    }

    pub(super) fn refresh_on_entry(&mut self) {
        self.scan_requested = true;
        self.recovery_requested = true;
    }

    pub(super) fn take_history_event(&mut self) -> Option<(String, String, String)> {
        if self.history_events.is_empty() {
            None
        } else {
            Some(self.history_events.remove(0))
        }
    }

    pub(super) fn poll(
        &mut self,
        context: &egui::Context,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        self.poll_scan(language);
        self.poll_recovery(language);
        self.poll_operation(language);

        if !other_operations_busy && !self.busy() {
            if self.scan_requested {
                self.scan_requested = false;
                self.start_scan(language);
            } else if self.recovery_requested {
                self.recovery_requested = false;
                self.start_recovery_load(language);
            }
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
        if !self.scan_started {
            self.scan_requested = true;
            self.recovery_requested = true;
        }

        egui::ScrollArea::vertical()
            .id_salt("unified_windows_service_manager")
            .show(ui, |ui| {
                crate::material_card(ui, theme, |ui| {
                    ui.heading(service_text(language, "service_manager_title"));
                    ui.label(service_text(language, "service_manager_description"));
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                !self.busy() && !other_operations_busy,
                                egui::Button::new(if self.report.is_some() {
                                    service_text(language, "service_manager_rescan")
                                } else {
                                    service_text(language, "service_manager_scan")
                                }),
                            )
                            .clicked()
                        {
                            self.scan_requested = true;
                        }
                        if ui
                            .add_enabled(
                                self.recovery_receiver.is_none() && !other_operations_busy,
                                egui::Button::new(service_text(
                                    language,
                                    "service_manager_refresh_recovery",
                                )),
                            )
                            .clicked()
                        {
                            self.recovery_requested = true;
                        }
                    });
                    if self.scan_receiver.is_some() {
                        crate::loading(ui, service_text(language, "service_manager_scanning"));
                    }
                    if self.recovery_receiver.is_some() {
                        crate::loading(
                            ui,
                            service_text(language, "service_manager_reading_recovery"),
                        );
                    }
                    if let Some(message) = &self.message {
                        ui.colored_label(app_material::success(), message);
                    }
                    if let Some(error) = &self.error {
                        ui.colored_label(app_material::error(), error);
                    }
                    self.render_recovery(ui, theme, other_operations_busy, language);
                    self.render_services(ui, theme, other_operations_busy, language);
                });
            });

        self.render_confirmations(ui.ctx(), theme, other_operations_busy, language);
    }

    fn start_scan(&mut self, language: crate::language::Language) {
        if self.busy() {
            return;
        }
        self.activity_language = language;
        self.scan_started = true;
        self.report = None;
        self.selected.clear();
        self.shown = 100;
        self.pending_change = None;
        self.pending_restore = None;
        self.pending_delete = None;
        self.message = None;
        self.error = None;
        let mut activity = self.activity_tasks.begin(
            service_text(language, "service_manager_activity_scan_title"),
            service_text(language, "service_manager_title"),
        );
        activity.progress(
            service_text(language, "service_manager_activity_scan_stage"),
            None,
            None,
            service_text(language, "service_manager_scanning"),
        );
        self.scan_activity = Some(activity);
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(provider.scan());
        });
        self.scan_receiver = Some(receiver);
    }

    fn start_recovery_load(&mut self, language: crate::language::Language) {
        if self.busy() {
            return;
        }
        self.activity_language = language;
        self.error = None;
        let mut activity = self.activity_tasks.begin(
            service_text(language, "service_manager_activity_recovery_title"),
            service_text(language, "service_manager_title"),
        );
        activity.progress(
            service_text(language, "service_manager_activity_recovery_stage"),
            None,
            None,
            service_text(language, "service_manager_reading_recovery"),
        );
        self.recovery_activity = Some(activity);
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(provider.list_recovery());
        });
        self.recovery_receiver = Some(receiver);
    }

    fn poll_scan(&mut self, language: crate::language::Language) {
        let activity_language = self.activity_language;
        let Some(receiver) = self.scan_receiver.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(report)) => {
                let status = if report.truncated || !report.warnings.is_empty() {
                    OperationStatus::Partial
                } else {
                    OperationStatus::Success
                };
                let summary =
                    service_text(activity_language, "service_manager_activity_scan_summary")
                        .replace("{count}", &report.total_count.to_string())
                        .replace("{warnings}", &report.warnings.len().to_string());
                if let Some(mut activity) = self.scan_activity.take() {
                    activity.finish(status, summary);
                }
                self.report = Some(Arc::new(report));
                self.scan_receiver = None;
                self.error = None;
            }
            Ok(Err(error)) => {
                if let Some(mut activity) = self.scan_activity.take() {
                    activity.finish(
                        OperationStatus::Failure,
                        service_text(activity_language, "service_manager_activity_scan_failed"),
                    );
                }
                self.error = Some(error);
                self.scan_receiver = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                if let Some(mut activity) = self.scan_activity.take() {
                    activity.finish(
                        OperationStatus::Failure,
                        service_text(activity_language, "service_manager_activity_scan_failed"),
                    );
                }
                self.error =
                    Some(service_text(language, "service_manager_error_scan_worker").to_owned());
                self.scan_receiver = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn poll_recovery(&mut self, language: crate::language::Language) {
        let activity_language = self.activity_language;
        let Some(receiver) = self.recovery_receiver.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(listing)) => {
                let status = if listing.unreadable_count > 0 {
                    OperationStatus::Partial
                } else {
                    OperationStatus::Success
                };
                let summary = service_text(
                    activity_language,
                    "service_manager_activity_recovery_summary",
                )
                .replace("{count}", &listing.entries.len().to_string())
                .replace("{unreadable}", &listing.unreadable_count.to_string());
                if let Some(mut activity) = self.recovery_activity.take() {
                    activity.finish(status, summary);
                }
                self.recovery = listing.entries;
                self.recovery_unreadable = listing.unreadable_count;
                self.recovery_loaded = true;
                self.recovery_receiver = None;
            }
            Ok(Err(error)) => {
                if let Some(mut activity) = self.recovery_activity.take() {
                    activity.finish(
                        OperationStatus::Failure,
                        service_text(
                            activity_language,
                            "service_manager_activity_recovery_failed",
                        ),
                    );
                }
                self.error = Some(error);
                self.recovery_loaded = false;
                self.recovery_receiver = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                if let Some(mut activity) = self.recovery_activity.take() {
                    activity.finish(
                        OperationStatus::Failure,
                        service_text(
                            activity_language,
                            "service_manager_activity_recovery_failed",
                        ),
                    );
                }
                self.error = Some(
                    service_text(language, "service_manager_error_recovery_reader").to_owned(),
                );
                self.recovery_loaded = false;
                self.recovery_receiver = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn poll_operation(&mut self, language: crate::language::Language) {
        let activity_language = self.activity_language;
        let Some(receiver) = self.operation_receiver.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(result)) => {
                let action = self
                    .operation_kind
                    .take()
                    .unwrap_or_else(|| "update".to_owned());
                let status = if result.failed.is_empty() {
                    OperationStatus::Success
                } else if result.succeeded.is_empty() {
                    OperationStatus::Failure
                } else {
                    OperationStatus::Partial
                };
                let summary = service_text(
                    activity_language,
                    "service_manager_activity_operation_summary",
                )
                .replace("{succeeded}", &result.succeeded.len().to_string())
                .replace("{failed}", &result.failed.len().to_string());
                if let Some(mut activity) = self.operation_activity.take() {
                    activity.finish(status, summary);
                }
                self.history_events.push((
                    service_text(language, "service_manager_history_action")
                        .replace("{action}", service_action_label(language, &action)),
                    service_text(language, "service_manager_title").to_owned(),
                    service_text(language, "service_manager_history_result")
                        .replace("{succeeded}", &result.succeeded.len().to_string())
                        .replace("{failed}", &result.failed.len().to_string()),
                ));
                self.message = Some(if result.succeeded.len() == 1 && result.failed.is_empty() {
                    format!(
                        "{}: {}",
                        result.succeeded[0].name, result.succeeded[0].message
                    )
                } else {
                    service_text(language, "service_manager_operation_completed")
                        .replace("{succeeded}", &result.succeeded.len().to_string())
                        .replace("{failed}", &result.failed.len().to_string())
                });
                if !result.failed.is_empty() {
                    self.error = Some(
                        result
                            .failed
                            .iter()
                            .take(10)
                            .map(|(name, error)| format!("{name}: {error}"))
                            .collect::<Vec<_>>()
                            .join("\n"),
                    );
                } else {
                    self.error = None;
                }
                self.operation_receiver = None;
                self.scan_requested = true;
                self.recovery_requested = true;
            }
            Ok(Err(error)) => {
                let action = self
                    .operation_kind
                    .take()
                    .unwrap_or_else(|| "update".to_owned());
                if let Some(mut activity) = self.operation_activity.take() {
                    let summary = service_text(
                        activity_language,
                        "service_manager_activity_operation_failed",
                    )
                    .replace("{action}", service_action_label(activity_language, &action));
                    activity.finish(OperationStatus::Failure, summary);
                }
                self.error = Some(error);
                self.history_events.push((
                    service_text(language, "service_manager_history_failed").to_owned(),
                    service_text(language, "service_manager_title").to_owned(),
                    service_text(language, "service_manager_history_failed_detail").to_owned(),
                ));
                self.operation_receiver = None;
                self.scan_requested = true;
                self.recovery_requested = true;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                let action = self
                    .operation_kind
                    .take()
                    .unwrap_or_else(|| "update".to_owned());
                if let Some(mut activity) = self.operation_activity.take() {
                    let summary = service_text(
                        activity_language,
                        "service_manager_activity_operation_failed",
                    )
                    .replace("{action}", service_action_label(activity_language, &action));
                    activity.finish(OperationStatus::Failure, summary);
                }
                self.error = Some(
                    service_text(language, "service_manager_error_operation_worker").to_owned(),
                );
                self.history_events.push((
                    service_text(language, "service_manager_history_failed").to_owned(),
                    service_text(language, "service_manager_title").to_owned(),
                    service_text(language, "service_manager_error_operation_worker").to_owned(),
                ));
                self.operation_receiver = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn render_recovery(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        let entries = self.recovery.clone();
        if self.recovery_unreadable > 0 {
            ui.colored_label(
                app_material::error(),
                service_text(language, "service_manager_recovery_unreadable")
                    .replace("{count}", &self.recovery_unreadable.to_string()),
            );
        }
        if entries.is_empty() {
            if self.recovery_loaded && self.recovery_receiver.is_none() {
                ui.label(service_text(
                    language,
                    "service_manager_no_recovery_records",
                ));
            }
            return;
        }
        egui::CollapsingHeader::new(
            service_text(language, "service_manager_recovery_records")
                .replace("{count}", &entries.len().to_string()),
        )
        .default_open(false)
        .show(ui, |ui| {
            for entry in &entries {
                crate::material_card(ui, theme, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.monospace(format!(
                            "{} [{}]",
                            entry.name,
                            entry.id.get(..8).unwrap_or(&entry.id)
                        ));
                        ui.label(format!(
                            "{} → {} · {}",
                            service_start_type_label(language, entry.before.start_type),
                            service_start_type_label(language, entry.after.start_type),
                            recovery_status_label(language, entry.status)
                        ));
                        if ui
                            .add_enabled(
                                self.operation_receiver.is_none()
                                    && !other_operations_busy
                                    && matches!(
                                        entry.status,
                                        ServiceRecoveryStatus::Pending
                                            | ServiceRecoveryStatus::Ready
                                            | ServiceRecoveryStatus::Failed
                                    ),
                                egui::Button::new(service_text(
                                    language,
                                    "service_manager_restore_ellipsis",
                                )),
                            )
                            .clicked()
                        {
                            self.pending_restore = Some(entry.id.clone());
                        }
                        if ui
                            .add_enabled(
                                self.operation_receiver.is_none()
                                    && !other_operations_busy
                                    && entry.status != ServiceRecoveryStatus::Pending,
                                egui::Button::new(service_text(
                                    language,
                                    "service_manager_delete_record_ellipsis",
                                )),
                            )
                            .clicked()
                        {
                            self.pending_delete = Some(entry.id.clone());
                        }
                    });
                    ui.small(
                        service_text(language, "service_manager_recovery_snapshot")
                            .replace(
                                "{before_start}",
                                service_start_type_label(language, entry.before.start_type),
                            )
                            .replace(
                                "{before_delay}",
                                service_delay_label(language, entry.before.delayed_auto_start),
                            )
                            .replace(
                                "{before_run}",
                                service_running_label(language, entry.before.running),
                            )
                            .replace(
                                "{after_start}",
                                service_start_type_label(language, entry.after.start_type),
                            )
                            .replace(
                                "{after_delay}",
                                service_delay_label(language, entry.after.delayed_auto_start),
                            )
                            .replace(
                                "{after_run}",
                                service_running_label(language, entry.after.running),
                            ),
                    );
                });
            }
        });
    }

    fn render_services(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        let Some(report) = self.report.clone() else {
            if !self.scan_started {
                ui.label(service_text(language, "service_manager_scan_prompt"));
            }
            return;
        };
        ui.separator();
        ui.label(
            service_text(language, "service_manager_scan_summary")
                .replace("{total}", &report.total_count.to_string())
                .replace("{running}", &report.running_count.to_string())
                .replace("{disabled}", &report.disabled_count.to_string())
                .replace("{safe}", &report.safe_to_disable_count.to_string()),
        );
        if report.truncated {
            ui.colored_label(
                app_material::error(),
                service_text(language, "service_manager_incomplete_scan"),
            );
        }
        for warning in &report.warnings {
            ui.colored_label(app_material::warning(), warning);
        }

        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("unified_service_target")
                .selected_text(service_start_type_label(language, self.target))
                .show_ui(ui, |ui| {
                    for target in [
                        ServiceStartType::Manual,
                        ServiceStartType::Automatic,
                        ServiceStartType::AutomaticDelayed,
                        ServiceStartType::Disabled,
                    ] {
                        if ui
                            .selectable_value(
                                &mut self.target,
                                target,
                                service_start_type_label(language, target),
                            )
                            .changed()
                        {
                            self.selected.clear();
                        }
                    }
                });
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .desired_width(220.0)
                    .hint_text(service_text(language, "service_manager_search_hint")),
            );
            self.render_safety_filter(ui, language);
            self.render_category_filter(ui, language);
            self.render_status_filter(ui, language);
        });

        let query = self.search.trim().to_lowercase();
        let visible = report
            .services
            .iter()
            .filter(|service| {
                self.safety_filter
                    .is_none_or(|filter| service.safety == filter)
                    && self
                        .category_filter
                        .is_none_or(|filter| service.category == filter)
                    && matches_service_status_filter(service, self.status_filter)
                    && (query.is_empty()
                        || service.name.to_lowercase().contains(&query)
                        || service.display_name.to_lowercase().contains(&query)
                        || service.description.to_lowercase().contains(&query))
            })
            .collect::<Vec<_>>();
        ui.horizontal_wrapped(|ui| {
            ui.label(
                service_text(language, "service_manager_matching_summary")
                    .replace("{matching}", &visible.len().to_string())
                    .replace("{selected}", &self.selected.len().to_string())
                    .replace("{total}", &report.services.len().to_string()),
            );
            if ui
                .add_enabled(
                    !self.busy() && !other_operations_busy && !report.truncated,
                    egui::Button::new(service_text(language, "service_manager_select_eligible")),
                )
                .clicked()
            {
                for service in &visible {
                    if validate_service_change(&report, &service.name, self.target).is_ok() {
                        self.selected.insert(service.name.clone());
                    }
                }
            }
            if ui
                .add_enabled(
                    !self.busy()
                        && !other_operations_busy
                        && !report.truncated
                        && report.safe_to_disable_count > 0,
                    egui::Button::new(
                        service_text(language, "service_manager_select_safe")
                            .replace("{count}", &report.safe_to_disable_count.to_string()),
                    ),
                )
                .on_hover_text(service_text(language, "service_manager_select_safe_hint"))
                .clicked()
            {
                select_recommended_services(&report, &mut self.selected);
            }
            if ui
                .add_enabled(
                    !self.busy() && !other_operations_busy,
                    egui::Button::new(service_text(language, "service_manager_clear_selection")),
                )
                .clicked()
            {
                self.selected.clear();
            }
            let names = self.selected.iter().cloned().collect::<Vec<_>>();
            if ui
                .add_enabled(
                    !self.busy()
                        && !other_operations_busy
                        && validate_service_batch(&report, &names, self.target).is_ok(),
                    egui::Button::new(service_text(language, "service_manager_apply_selected")),
                )
                .clicked()
            {
                self.pending_change = Some((names, self.target));
            }
        });

        egui::ScrollArea::vertical()
            .id_salt("unified_service_manager_rows")
            .max_height(520.0)
            .show(ui, |ui| {
                for service in visible.iter().take(self.shown) {
                    self.render_service_row(
                        ui,
                        theme,
                        &report,
                        service,
                        other_operations_busy,
                        language,
                    );
                }
            });
        if visible.len() > self.shown
            && ui
                .add_enabled(
                    !self.busy(),
                    egui::Button::new(service_text(language, "service_manager_load_more")),
                )
                .clicked()
        {
            self.shown = self.shown.saturating_add(100);
        }
    }

    fn render_safety_filter(&mut self, ui: &mut egui::Ui, language: crate::language::Language) {
        egui::ComboBox::from_id_salt("unified_service_safety_filter")
            .selected_text(
                self.safety_filter
                    .map(|value| service_safety_label(language, value))
                    .unwrap_or(service_text(language, "service_manager_all_safety")),
            )
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut self.safety_filter,
                    None,
                    service_text(language, "service_manager_all_safety"),
                );
                for value in [
                    ServiceSafety::Safe,
                    ServiceSafety::Caution,
                    ServiceSafety::Unsafe,
                ] {
                    ui.selectable_value(
                        &mut self.safety_filter,
                        Some(value),
                        service_safety_label(language, value),
                    );
                }
            });
    }

    fn render_category_filter(&mut self, ui: &mut egui::Ui, language: crate::language::Language) {
        egui::ComboBox::from_id_salt("unified_service_category_filter")
            .selected_text(
                self.category_filter
                    .map(|value| service_category_label(language, value))
                    .unwrap_or(service_text(language, "service_manager_all_categories")),
            )
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut self.category_filter,
                    None,
                    service_text(language, "service_manager_all_categories"),
                );
                for value in [
                    ServiceCategory::Telemetry,
                    ServiceCategory::Xbox,
                    ServiceCategory::Print,
                    ServiceCategory::Fax,
                    ServiceCategory::Media,
                    ServiceCategory::Network,
                    ServiceCategory::Bluetooth,
                    ServiceCategory::Remote,
                    ServiceCategory::HyperV,
                    ServiceCategory::Developer,
                    ServiceCategory::Misc,
                    ServiceCategory::Core,
                    ServiceCategory::Security,
                    ServiceCategory::Unknown,
                ] {
                    ui.selectable_value(
                        &mut self.category_filter,
                        Some(value),
                        service_category_label(language, value),
                    );
                }
            });
    }

    fn render_status_filter(&mut self, ui: &mut egui::Ui, language: crate::language::Language) {
        egui::ComboBox::from_id_salt("unified_service_status_filter")
            .selected_text(
                self.status_filter
                    .map(|value| service_status_filter_label(language, value))
                    .unwrap_or(service_text(language, "service_manager_all_statuses")),
            )
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut self.status_filter,
                    None,
                    service_text(language, "service_manager_all_statuses"),
                );
                for (value, label) in [
                    (
                        ServiceStatusFilter::Running,
                        service_status_filter_label(language, ServiceStatusFilter::Running),
                    ),
                    (
                        ServiceStatusFilter::Stopped,
                        service_status_filter_label(language, ServiceStatusFilter::Stopped),
                    ),
                    (
                        ServiceStatusFilter::Disabled,
                        service_status_filter_label(language, ServiceStatusFilter::Disabled),
                    ),
                ] {
                    ui.selectable_value(&mut self.status_filter, Some(value), label);
                }
            });
    }

    fn render_service_row(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        report: &ServiceScanReport,
        service: &WindowsService,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        crate::material_card(ui, theme, |ui| {
            ui.horizontal_wrapped(|ui| {
                let eligible = !self.busy()
                    && !other_operations_busy
                    && validate_service_change(report, &service.name, self.target).is_ok();
                let mut selected = self.selected.contains(&service.name);
                if ui
                    .add_enabled(
                        eligible || (selected && !self.busy() && !other_operations_busy),
                        egui::Checkbox::new(&mut selected, ""),
                    )
                    .changed()
                {
                    if selected {
                        self.selected.insert(service.name.clone());
                    } else {
                        self.selected.remove(&service.name);
                    }
                }
                ui.strong(&service.display_name);
                ui.monospace(&service.name);
                let safety_color = match service.safety {
                    ServiceSafety::Safe => app_material::success(),
                    ServiceSafety::Caution => app_material::warning(),
                    ServiceSafety::Unsafe => app_material::error(),
                };
                ui.colored_label(safety_color, service_safety_label(language, service.safety));
                ui.label(service_category_label(language, service.category));
                if ui
                    .add_enabled(
                        eligible,
                        egui::Button::new(service_text(language, "service_manager_change")),
                    )
                    .clicked()
                {
                    self.pending_change = Some((vec![service.name.clone()], self.target));
                }
            });
            ui.label(
                service_text(language, "service_manager_service_details")
                    .replace("{status}", service_status_label(language, service.status))
                    .replace(
                        "{startup}",
                        service_start_type_label(language, service.start_type),
                    )
                    .replace(
                        "{source}",
                        if service.is_microsoft {
                            service_text(language, "service_manager_source_microsoft")
                        } else {
                            service_text(language, "service_manager_source_third_party")
                        },
                    )
                    .replace(
                        "{readonly}",
                        if service.read_restricted {
                            service_text(language, "service_manager_read_only_suffix")
                        } else {
                            ""
                        },
                    ),
            );
            if !service.description.is_empty() {
                ui.label(&service.description);
            }
            if !service.safety_note.is_empty() {
                ui.small(
                    service_text(language, "service_manager_classification_note")
                        .replace("{note}", &service.safety_note),
                );
            }
            if !service.depends_on.is_empty() {
                ui.small(
                    service_text(language, "service_manager_depends_on")
                        .replace("{services}", &service.depends_on.join(", ")),
                );
            }
            if !service.dependents.is_empty() {
                ui.small(
                    service_text(language, "service_manager_dependents")
                        .replace("{services}", &service.dependents.join(", ")),
                );
            }
        });
    }

    fn render_confirmations(
        &mut self,
        context: &egui::Context,
        theme: app_material::ThemeMode,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        if let Some((names, target)) = self.pending_change.clone() {
            let mut open = true;
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new(service_text(
                language,
                "service_manager_confirm_changes_title",
            ))
            .open(&mut open)
            .collapsible(false)
            .show(context, |ui| {
                crate::material_card(ui, theme, |ui| {
                    ui.label(
                        service_text(language, "service_manager_confirm_changes_body")
                            .replace("{count}", &names.len().to_string())
                            .replace("{target}", service_start_type_label(language, target)),
                    );
                    egui::ScrollArea::vertical()
                        .max_height(160.0)
                        .show(ui, |ui| {
                            for name in &names {
                                ui.monospace(name);
                            }
                        });
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !self.busy() && !other_operations_busy,
                                egui::Button::new(service_text(
                                    language,
                                    "service_manager_confirm_changes",
                                )),
                            )
                            .clicked()
                        {
                            confirm = true;
                        }
                        if ui
                            .button(service_text(language, "service_manager_cancel"))
                            .clicked()
                        {
                            cancel = true;
                        }
                    });
                });
            });
            if cancel {
                open = false;
            }
            if confirm {
                self.start_batch(names, target, language);
                self.pending_change = None;
            } else if !open {
                self.pending_change = None;
            }
        }

        if let Some(id) = self.pending_restore.clone() {
            let entry = self.recovery.iter().find(|entry| entry.id == id).cloned();
            let mut open = true;
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new(service_text(
                language,
                "service_manager_confirm_recovery_title",
            ))
            .open(&mut open)
            .collapsible(false)
            .show(context, |ui| {
                crate::material_card(ui, theme, |ui| {
                    if let Some(entry) = &entry {
                        ui.monospace(format!("{} [{}]", entry.name, entry.id));
                    }
                    ui.label(service_text(
                        language,
                        "service_manager_confirm_recovery_body",
                    ));
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !self.busy() && !other_operations_busy,
                                egui::Button::new(service_text(
                                    language,
                                    "service_manager_confirm_restore",
                                )),
                            )
                            .clicked()
                        {
                            confirm = true;
                        }
                        if ui
                            .button(service_text(language, "service_manager_cancel"))
                            .clicked()
                        {
                            cancel = true;
                        }
                    });
                });
            });
            if cancel {
                open = false;
            }
            if confirm {
                self.start_restore(id, language);
                self.pending_restore = None;
            } else if !open {
                self.pending_restore = None;
            }
        }

        if let Some(id) = self.pending_delete.clone() {
            let entry = self.recovery.iter().find(|entry| entry.id == id).cloned();
            let mut open = true;
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new(service_text(
                language,
                "service_manager_confirm_delete_title",
            ))
            .open(&mut open)
            .collapsible(false)
            .show(context, |ui| {
                crate::material_card(ui, theme, |ui| {
                    if let Some(entry) = &entry {
                        ui.monospace(format!("{} [{}]", entry.name, entry.id));
                    }
                    ui.colored_label(
                        app_material::warning(),
                        service_text(language, "service_manager_confirm_delete_body"),
                    );
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !self.busy() && !other_operations_busy,
                                egui::Button::new(service_text(
                                    language,
                                    "service_manager_delete_recovery_record",
                                )),
                            )
                            .clicked()
                        {
                            confirm = true;
                        }
                        if ui
                            .button(service_text(language, "service_manager_cancel"))
                            .clicked()
                        {
                            cancel = true;
                        }
                    });
                });
            });
            if cancel {
                open = false;
            }
            if confirm {
                self.start_remove_recovery(id, language);
                self.pending_delete = None;
            } else if !open {
                self.pending_delete = None;
            }
        }
    }

    fn start_batch(
        &mut self,
        names: Vec<String>,
        target: ServiceStartType,
        language: crate::language::Language,
    ) {
        let Some(snapshot) = self.report.clone() else {
            return;
        };
        if validate_service_batch(&snapshot, &names, target).is_err() || self.busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        self.start_operation("change", language, move || {
            provider.apply_batch(&snapshot, &names, target)
        });
    }

    fn start_restore(&mut self, id: String, language: crate::language::Language) {
        if self.busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        self.start_operation("restore", language, move || {
            provider.restore(&id).map(|result| ServiceBatchResult {
                succeeded: vec![result],
                failed: Vec::new(),
            })
        });
    }

    fn start_remove_recovery(&mut self, id: String, language: crate::language::Language) {
        if self.busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        self.start_operation("recovery record deletion", language, move || {
            provider
                .remove_recovery(&id)
                .map(|result| ServiceBatchResult {
                    succeeded: vec![result],
                    failed: Vec::new(),
                })
        });
    }

    fn start_operation(
        &mut self,
        action: &str,
        language: crate::language::Language,
        operation: impl FnOnce() -> Result<ServiceBatchResult, String> + Send + 'static,
    ) {
        self.activity_language = language;
        let action_label = service_action_label(language, action);
        let mut activity = self.activity_tasks.begin(
            service_text(language, "service_manager_activity_operation_title")
                .replace("{action}", action_label),
            service_text(language, "service_manager_title"),
        );
        activity.progress(
            service_text(language, "service_manager_activity_operation_stage"),
            None,
            None,
            service_text(language, "service_manager_activity_operation_running")
                .replace("{action}", action_label),
        );
        self.operation_activity = Some(activity);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(operation());
        });
        self.operation_kind = Some(action.to_owned());
        self.operation_receiver = Some(receiver);
        self.message = None;
        self.error = None;
    }
}

fn service_text(language: crate::language::Language, key: &str) -> &'static str {
    crate::language::text(language, key)
}

fn service_action_label(language: crate::language::Language, action: &str) -> &'static str {
    match action {
        "change" => service_text(language, "service_manager_action_change"),
        "restore" => service_text(language, "service_manager_action_restore"),
        "recovery record deletion" => {
            service_text(language, "service_manager_action_delete_recovery")
        }
        _ => service_text(language, "service_manager_action_update"),
    }
}

fn service_start_type_label(
    language: crate::language::Language,
    value: ServiceStartType,
) -> &'static str {
    match value {
        ServiceStartType::Automatic => service_text(language, "service_manager_start_automatic"),
        ServiceStartType::AutomaticDelayed => {
            service_text(language, "service_manager_start_automatic_delayed")
        }
        ServiceStartType::Manual => service_text(language, "service_manager_start_manual"),
        ServiceStartType::Disabled => service_text(language, "service_manager_start_disabled"),
        ServiceStartType::Boot => service_text(language, "service_manager_start_boot"),
        ServiceStartType::System => service_text(language, "service_manager_start_system"),
        ServiceStartType::Unknown => service_text(language, "service_manager_unknown"),
    }
}

fn service_delay_label(language: crate::language::Language, delayed: bool) -> &'static str {
    if delayed {
        service_text(language, "service_manager_delayed")
    } else {
        service_text(language, "service_manager_not_delayed")
    }
}

fn service_running_label(language: crate::language::Language, running: bool) -> &'static str {
    if running {
        service_text(language, "service_manager_status_running")
    } else {
        service_text(language, "service_manager_status_stopped")
    }
}

fn service_safety_label(language: crate::language::Language, value: ServiceSafety) -> &'static str {
    match value {
        ServiceSafety::Safe => service_text(language, "service_manager_safety_safe"),
        ServiceSafety::Caution => service_text(language, "service_manager_safety_caution"),
        ServiceSafety::Unsafe => service_text(language, "service_manager_safety_unsafe"),
    }
}

fn service_category_label(
    language: crate::language::Language,
    value: ServiceCategory,
) -> &'static str {
    match value {
        ServiceCategory::Telemetry => service_text(language, "service_manager_category_telemetry"),
        ServiceCategory::Xbox => service_text(language, "service_manager_category_xbox"),
        ServiceCategory::Print => service_text(language, "service_manager_category_print"),
        ServiceCategory::Fax => service_text(language, "service_manager_category_fax"),
        ServiceCategory::Media => service_text(language, "service_manager_category_media"),
        ServiceCategory::Network => service_text(language, "service_manager_category_network"),
        ServiceCategory::Bluetooth => service_text(language, "service_manager_category_bluetooth"),
        ServiceCategory::Remote => service_text(language, "service_manager_category_remote"),
        ServiceCategory::HyperV => service_text(language, "service_manager_category_hyperv"),
        ServiceCategory::Developer => service_text(language, "service_manager_category_developer"),
        ServiceCategory::Misc => service_text(language, "service_manager_category_misc"),
        ServiceCategory::Core => service_text(language, "service_manager_category_core"),
        ServiceCategory::Security => service_text(language, "service_manager_category_security"),
        ServiceCategory::Unknown => service_text(language, "service_manager_unknown"),
    }
}

fn service_status_filter_label(
    language: crate::language::Language,
    value: ServiceStatusFilter,
) -> &'static str {
    match value {
        ServiceStatusFilter::Running => service_text(language, "service_manager_status_running"),
        ServiceStatusFilter::Stopped => service_text(language, "service_manager_status_stopped"),
        ServiceStatusFilter::Disabled => service_text(language, "service_manager_status_disabled"),
    }
}

fn service_status_label(language: crate::language::Language, value: ServiceStatus) -> &'static str {
    match value {
        ServiceStatus::Running => service_text(language, "service_manager_status_running"),
        ServiceStatus::Stopped => service_text(language, "service_manager_status_stopped"),
        ServiceStatus::StartPending => service_text(language, "service_manager_status_starting"),
        ServiceStatus::StopPending => service_text(language, "service_manager_status_stopping"),
        ServiceStatus::Paused => service_text(language, "service_manager_status_paused"),
        ServiceStatus::Unknown => service_text(language, "service_manager_unknown"),
    }
}

fn recovery_status_label(
    language: crate::language::Language,
    value: ServiceRecoveryStatus,
) -> &'static str {
    match value {
        ServiceRecoveryStatus::Pending => {
            service_text(language, "service_manager_recovery_pending")
        }
        ServiceRecoveryStatus::Ready => service_text(language, "service_manager_recovery_ready"),
        ServiceRecoveryStatus::Failed => service_text(language, "service_manager_recovery_failed"),
        ServiceRecoveryStatus::Restored => {
            service_text(language, "service_manager_recovery_restored")
        }
    }
}
