use app_core::kudu_service_manager::{
    matches_service_status_filter, select_recommended_services, validate_service_batch,
    validate_service_change, KuduServiceManagerProvider, ServiceBatchResult, ServiceCategory,
    ServiceRecoveryEntry, ServiceRecoveryStatus, ServiceSafety, ServiceScanReport,
    ServiceStartType, ServiceStatus, ServiceStatusFilter, WindowsService,
};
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
    report: Option<Arc<ServiceScanReport>>,
    scan_receiver: Option<ScanReceiver>,
    scan_requested: bool,
    scan_started: bool,
    recovery_receiver: Option<RecoveryReceiver>,
    recovery_requested: bool,
    recovery_loaded: bool,
    recovery: Vec<ServiceRecoveryEntry>,
    recovery_unreadable: usize,
    operation_receiver: Option<OperationReceiver>,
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
    pub(super) fn new(provider: Arc<dyn KuduServiceManagerProvider>) -> Self {
        Self {
            provider,
            report: None,
            scan_receiver: None,
            scan_requested: false,
            scan_started: false,
            recovery_receiver: None,
            recovery_requested: false,
            recovery_loaded: false,
            recovery: Vec::new(),
            recovery_unreadable: 0,
            operation_receiver: None,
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

    pub(super) fn poll(&mut self, context: &egui::Context, other_operations_busy: bool) {
        self.poll_scan();
        self.poll_recovery();
        self.poll_operation();

        if !other_operations_busy && !self.busy() {
            if self.scan_requested {
                self.scan_requested = false;
                self.start_scan();
            } else if self.recovery_requested {
                self.recovery_requested = false;
                self.start_recovery_load();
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
    ) {
        if !self.scan_started {
            self.scan_requested = true;
            self.recovery_requested = true;
        }

        egui::ScrollArea::vertical()
            .id_salt("unified_windows_service_manager")
            .show(ui, |ui| {
                crate::material_card(ui, theme, |ui| {
                    ui.heading("Windows service manager");
                    ui.label("Review Windows services, startup types, dependencies, and safety classifications. Changes are revalidated against the scan and saved as recovery records before they are applied. Administrator rights may be required.");
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                !self.busy() && !other_operations_busy,
                                egui::Button::new(if self.report.is_some() { "Rescan services" } else { "Scan services" }),
                            )
                            .clicked()
                        {
                            self.scan_requested = true;
                        }
                        if ui
                            .add_enabled(
                                self.recovery_receiver.is_none() && !other_operations_busy,
                                egui::Button::new("Refresh recovery records"),
                            )
                            .clicked()
                        {
                            self.recovery_requested = true;
                        }
                    });
                    if self.scan_receiver.is_some() {
                        crate::loading(ui, "Scanning Windows services...");
                    }
                    if self.recovery_receiver.is_some() {
                        crate::loading(ui, "Reading service recovery records...");
                    }
                    if let Some(message) = &self.message {
                        ui.colored_label(app_material::success(), message);
                    }
                    if let Some(error) = &self.error {
                        ui.colored_label(app_material::error(), error);
                    }
                    self.render_recovery(ui, theme, other_operations_busy);
                    self.render_services(ui, theme, other_operations_busy);
                });
            });

        self.render_confirmations(ui.ctx(), theme, other_operations_busy);
    }

    fn start_scan(&mut self) {
        if self.busy() {
            return;
        }
        self.scan_started = true;
        self.report = None;
        self.selected.clear();
        self.shown = 100;
        self.pending_change = None;
        self.pending_restore = None;
        self.pending_delete = None;
        self.message = None;
        self.error = None;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(provider.scan());
        });
        self.scan_receiver = Some(receiver);
    }

    fn start_recovery_load(&mut self) {
        if self.busy() {
            return;
        }
        self.error = None;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(provider.list_recovery());
        });
        self.recovery_receiver = Some(receiver);
    }

    fn poll_scan(&mut self) {
        let Some(receiver) = self.scan_receiver.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(report)) => {
                self.report = Some(Arc::new(report));
                self.scan_receiver = None;
                self.error = None;
            }
            Ok(Err(error)) => {
                self.error = Some(error);
                self.scan_receiver = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error = Some("Service scan worker stopped unexpectedly.".to_owned());
                self.scan_receiver = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn poll_recovery(&mut self) {
        let Some(receiver) = self.recovery_receiver.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(listing)) => {
                self.recovery = listing.entries;
                self.recovery_unreadable = listing.unreadable_count;
                self.recovery_loaded = true;
                self.recovery_receiver = None;
            }
            Ok(Err(error)) => {
                self.error = Some(error);
                self.recovery_loaded = false;
                self.recovery_receiver = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error = Some("Service recovery reader stopped unexpectedly.".to_owned());
                self.recovery_loaded = false;
                self.recovery_receiver = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn poll_operation(&mut self) {
        let Some(receiver) = self.operation_receiver.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(result)) => {
                let action = self
                    .operation_kind
                    .take()
                    .unwrap_or_else(|| "update".to_owned());
                self.history_events.push((
                    format!("Windows service {action}"),
                    "Windows Service Manager".to_owned(),
                    format!(
                        "{} succeeded; {} failed. Service names and provider details were omitted.",
                        result.succeeded.len(),
                        result.failed.len()
                    ),
                ));
                self.message = Some(if result.succeeded.len() == 1 && result.failed.is_empty() {
                    format!(
                        "{}: {}",
                        result.succeeded[0].name, result.succeeded[0].message
                    )
                } else {
                    format!(
                        "Service operation completed: {} succeeded, {} failed.",
                        result.succeeded.len(),
                        result.failed.len()
                    )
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
                self.operation_kind = None;
                self.error = Some(error);
                self.history_events.push((
                    "Windows service operation failed".to_owned(),
                    "Windows Service Manager".to_owned(),
                    "The operation failed; service names and provider details were omitted."
                        .to_owned(),
                ));
                self.operation_receiver = None;
                self.scan_requested = true;
                self.recovery_requested = true;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.operation_kind = None;
                self.error = Some("Service operation worker stopped unexpectedly.".to_owned());
                self.history_events.push((
                    "Windows service operation failed".to_owned(),
                    "Windows Service Manager".to_owned(),
                    "The operation worker stopped unexpectedly.".to_owned(),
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
    ) {
        let entries = self.recovery.clone();
        if self.recovery_unreadable > 0 {
            ui.colored_label(
                app_material::error(),
                format!(
                    "{} recovery records could not be read. Check the current account and record files.",
                    self.recovery_unreadable
                ),
            );
        }
        if entries.is_empty() {
            if self.recovery_loaded && self.recovery_receiver.is_none() {
                ui.label("No service recovery records are available.");
            }
            return;
        }
        egui::CollapsingHeader::new(format!("Recovery records ({})", entries.len()))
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
                                service_start_type_label(entry.before.start_type),
                                service_start_type_label(entry.after.start_type),
                                recovery_status_label(entry.status)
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
                                    egui::Button::new("Restore…"),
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
                                    egui::Button::new("Delete record…"),
                                )
                                .clicked()
                            {
                                self.pending_delete = Some(entry.id.clone());
                            }
                        });
                        ui.small(format!(
                            "Before: {} · {} · {}; after: {} · {} · {}",
                            service_start_type_label(entry.before.start_type),
                            if entry.before.delayed_auto_start {
                                "delayed"
                            } else {
                                "not delayed"
                            },
                            if entry.before.running {
                                "running"
                            } else {
                                "stopped"
                            },
                            service_start_type_label(entry.after.start_type),
                            if entry.after.delayed_auto_start {
                                "delayed"
                            } else {
                                "not delayed"
                            },
                            if entry.after.running {
                                "running"
                            } else {
                                "stopped"
                            }
                        ));
                    });
                }
            });
    }

    fn render_services(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        other_operations_busy: bool,
    ) {
        let Some(report) = self.report.clone() else {
            if !self.scan_started {
                ui.label("Scan this computer to review its Windows services.");
            }
            return;
        };
        ui.separator();
        ui.label(format!(
            "{} services · {} running · {} disabled · {} classified as safe to disable",
            report.total_count,
            report.running_count,
            report.disabled_count,
            report.safe_to_disable_count
        ));
        if report.truncated {
            ui.colored_label(
                app_material::error(),
                "Some service configuration could not be read. Review the results in Windows Service Manager; changes are blocked for incomplete scans.",
            );
        }
        for warning in &report.warnings {
            ui.colored_label(app_material::warning(), warning);
        }

        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("unified_service_target")
                .selected_text(service_start_type_label(self.target))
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
                                service_start_type_label(target),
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
                    .hint_text("Search service name or description"),
            );
            self.render_safety_filter(ui);
            self.render_category_filter(ui);
            self.render_status_filter(ui);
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
            ui.label(format!(
                "{} matching · {} selected of {}",
                visible.len(),
                self.selected.len(),
                report.services.len()
            ));
            if ui
                .add_enabled(
                    !self.busy() && !other_operations_busy && !report.truncated,
                    egui::Button::new("Select eligible visible"),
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
                    egui::Button::new(format!(
                        "Select safe recommendations ({})",
                        report.safe_to_disable_count
                    )),
                )
                .on_hover_text("Select all services classified safe to disable, regardless of current filters. Disabled and unsafe services are excluded.")
                .clicked()
            {
                select_recommended_services(&report, &mut self.selected);
            }
            if ui
                .add_enabled(!self.busy() && !other_operations_busy, egui::Button::new("Clear selection"))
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
                    egui::Button::new("Apply selected…"),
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
                    self.render_service_row(ui, theme, &report, service, other_operations_busy);
                }
            });
        if visible.len() > self.shown
            && ui
                .add_enabled(!self.busy(), egui::Button::new("Load 100 more"))
                .clicked()
        {
            self.shown = self.shown.saturating_add(100);
        }
    }

    fn render_safety_filter(&mut self, ui: &mut egui::Ui) {
        egui::ComboBox::from_id_salt("unified_service_safety_filter")
            .selected_text(
                self.safety_filter
                    .map(service_safety_label)
                    .unwrap_or("All safety levels"),
            )
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.safety_filter, None, "All safety levels");
                for value in [
                    ServiceSafety::Safe,
                    ServiceSafety::Caution,
                    ServiceSafety::Unsafe,
                ] {
                    ui.selectable_value(
                        &mut self.safety_filter,
                        Some(value),
                        service_safety_label(value),
                    );
                }
            });
    }

    fn render_category_filter(&mut self, ui: &mut egui::Ui) {
        egui::ComboBox::from_id_salt("unified_service_category_filter")
            .selected_text(
                self.category_filter
                    .map(service_category_label)
                    .unwrap_or("All categories"),
            )
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.category_filter, None, "All categories");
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
                        service_category_label(value),
                    );
                }
            });
    }

    fn render_status_filter(&mut self, ui: &mut egui::Ui) {
        egui::ComboBox::from_id_salt("unified_service_status_filter")
            .selected_text(
                self.status_filter
                    .map(service_status_filter_label)
                    .unwrap_or("All statuses"),
            )
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.status_filter, None, "All statuses");
                for (value, label) in [
                    (ServiceStatusFilter::Running, "Running"),
                    (ServiceStatusFilter::Stopped, "Stopped"),
                    (ServiceStatusFilter::Disabled, "Disabled"),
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
                ui.colored_label(safety_color, service_safety_label(service.safety));
                ui.label(service_category_label(service.category));
                if ui
                    .add_enabled(eligible, egui::Button::new("Change…"))
                    .clicked()
                {
                    self.pending_change = Some((vec![service.name.clone()], self.target));
                }
            });
            ui.label(format!(
                "Status: {} · startup: {} · source: {}{}",
                service_status_label(service.status),
                service_start_type_label(service.start_type),
                if service.is_microsoft {
                    "Windows/Microsoft"
                } else {
                    "Third party or unknown"
                },
                if service.read_restricted {
                    " · configuration is read-only"
                } else {
                    ""
                }
            ));
            if !service.description.is_empty() {
                ui.label(&service.description);
            }
            if !service.safety_note.is_empty() {
                ui.small(format!("Classification note: {}", service.safety_note));
            }
            if !service.depends_on.is_empty() {
                ui.small(format!("Depends on: {}", service.depends_on.join(", ")));
            }
            if !service.dependents.is_empty() {
                ui.small(format!(
                    "Services that depend on it: {}",
                    service.dependents.join(", ")
                ));
            }
        });
    }

    fn render_confirmations(
        &mut self,
        context: &egui::Context,
        theme: app_material::ThemeMode,
        other_operations_busy: bool,
    ) {
        if let Some((names, target)) = self.pending_change.clone() {
            let mut open = true;
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new("Confirm service changes")
                .open(&mut open)
                .collapsible(false)
                .show(context, |ui| {
                    crate::material_card(ui, theme, |ui| {
                        ui.label(format!(
                            "Set {} services to {}? A recovery record is saved for each service; failures are reported separately.",
                            names.len(), service_start_type_label(target)
                        ));
                        egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                            for name in &names { ui.monospace(name); }
                        });
                        ui.horizontal(|ui| {
                            if ui.add_enabled(!self.busy() && !other_operations_busy, egui::Button::new("Confirm changes")).clicked() { confirm = true; }
                            if ui.button("Cancel").clicked() { cancel = true; }
                        });
                    });
                });
            if cancel {
                open = false;
            }
            if confirm {
                self.start_batch(names, target);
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
            egui::Window::new("Confirm service recovery")
                .open(&mut open)
                .collapsible(false)
                .show(context, |ui| {
                    crate::material_card(ui, theme, |ui| {
                        if let Some(entry) = &entry { ui.monospace(format!("{} [{}]", entry.name, entry.id)); }
                        ui.label("Restore only proceeds if the current service state still matches the recovery record. Continue?");
                        ui.horizontal(|ui| {
                            if ui.add_enabled(!self.busy() && !other_operations_busy, egui::Button::new("Confirm restore")).clicked() { confirm = true; }
                            if ui.button("Cancel").clicked() { cancel = true; }
                        });
                    });
                });
            if cancel {
                open = false;
            }
            if confirm {
                self.start_restore(id);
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
            egui::Window::new("Confirm recovery record deletion")
                .open(&mut open)
                .collapsible(false)
                .show(context, |ui| {
                    crate::material_card(ui, theme, |ui| {
                        if let Some(entry) = &entry { ui.monospace(format!("{} [{}]", entry.name, entry.id)); }
                        ui.colored_label(app_material::warning(), "Deleting this record removes the ability to restore the service from this snapshot.");
                        ui.horizontal(|ui| {
                            if ui.add_enabled(!self.busy() && !other_operations_busy, egui::Button::new("Delete recovery record")).clicked() { confirm = true; }
                            if ui.button("Cancel").clicked() { cancel = true; }
                        });
                    });
                });
            if cancel {
                open = false;
            }
            if confirm {
                self.start_remove_recovery(id);
                self.pending_delete = None;
            } else if !open {
                self.pending_delete = None;
            }
        }
    }

    fn start_batch(&mut self, names: Vec<String>, target: ServiceStartType) {
        let Some(snapshot) = self.report.clone() else {
            return;
        };
        if validate_service_batch(&snapshot, &names, target).is_err() || self.busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        self.start_operation("change", move || {
            provider.apply_batch(&snapshot, &names, target)
        });
    }

    fn start_restore(&mut self, id: String) {
        if self.busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        self.start_operation("restore", move || {
            provider.restore(&id).map(|result| ServiceBatchResult {
                succeeded: vec![result],
                failed: Vec::new(),
            })
        });
    }

    fn start_remove_recovery(&mut self, id: String) {
        if self.busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        self.start_operation("recovery record deletion", move || {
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
        operation: impl FnOnce() -> Result<ServiceBatchResult, String> + Send + 'static,
    ) {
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

fn service_start_type_label(value: ServiceStartType) -> &'static str {
    match value {
        ServiceStartType::Automatic => "Automatic",
        ServiceStartType::AutomaticDelayed => "Automatic (delayed)",
        ServiceStartType::Manual => "Manual",
        ServiceStartType::Disabled => "Disabled",
        ServiceStartType::Boot => "Boot",
        ServiceStartType::System => "System",
        ServiceStartType::Unknown => "Unknown",
    }
}

fn service_safety_label(value: ServiceSafety) -> &'static str {
    match value {
        ServiceSafety::Safe => "Safe",
        ServiceSafety::Caution => "Caution",
        ServiceSafety::Unsafe => "Unsafe",
    }
}

fn service_category_label(value: ServiceCategory) -> &'static str {
    match value {
        ServiceCategory::Telemetry => "Telemetry",
        ServiceCategory::Xbox => "Xbox",
        ServiceCategory::Print => "Printing",
        ServiceCategory::Fax => "Fax",
        ServiceCategory::Media => "Media",
        ServiceCategory::Network => "Network",
        ServiceCategory::Bluetooth => "Bluetooth",
        ServiceCategory::Remote => "Remote access",
        ServiceCategory::HyperV => "Hyper-V",
        ServiceCategory::Developer => "Developer tools",
        ServiceCategory::Misc => "Miscellaneous",
        ServiceCategory::Core => "Core system",
        ServiceCategory::Security => "Security",
        ServiceCategory::Unknown => "Unknown",
    }
}

fn service_status_filter_label(value: ServiceStatusFilter) -> &'static str {
    match value {
        ServiceStatusFilter::Running => "Running",
        ServiceStatusFilter::Stopped => "Stopped",
        ServiceStatusFilter::Disabled => "Disabled",
    }
}

fn service_status_label(value: ServiceStatus) -> &'static str {
    match value {
        ServiceStatus::Running => "Running",
        ServiceStatus::Stopped => "Stopped",
        ServiceStatus::StartPending => "Starting",
        ServiceStatus::StopPending => "Stopping",
        ServiceStatus::Paused => "Paused",
        ServiceStatus::Unknown => "Unknown",
    }
}

fn recovery_status_label(value: ServiceRecoveryStatus) -> &'static str {
    match value {
        ServiceRecoveryStatus::Pending => "Pending verification; restore may be attempted",
        ServiceRecoveryStatus::Ready => "Ready to restore",
        ServiceRecoveryStatus::Failed => "Previous operation failed; review before restoring",
        ServiceRecoveryStatus::Restored => "Restored",
    }
}
