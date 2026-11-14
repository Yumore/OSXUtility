use app_core::kudu_driver_manager::{
    KuduDriverActionResult, KuduDriverApplyRequest, KuduDriverBindingState,
    KuduDriverEnumerationMode, KuduDriverExportItemStatus, KuduDriverExportRequest,
    KuduDriverExportResult, KuduDriverExportSelection, KuduDriverIgnoreResult,
    KuduDriverManagerProvider, KuduDriverPackage, KuduDriverProgress, KuduDriverProgressPhase,
    KuduDriverRestoreRequest, KuduDriverScanResult, KuduDriverUpdate, KuduDriverUpdateScanResult,
    MAX_KUDU_DRIVER_EXPORT_COUNT,
};
use eframe::egui;
use std::collections::{BTreeSet, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

enum WorkerMessage {
    Progress(KuduDriverProgress),
    LocalScanFinished(
        Result<KuduDriverScanResult, String>,
        Result<Vec<String>, String>,
    ),
    ScanFinished(
        Result<KuduDriverScanResult, String>,
        Result<KuduDriverUpdateScanResult, String>,
        Result<Vec<String>, String>,
    ),
    ApplyFinished(Result<KuduDriverActionResult, String>),
    RestoreFinished(String, Result<KuduDriverActionResult, String>),
    IgnoreFinished(String, bool, Result<KuduDriverIgnoreResult, String>),
    ExportFinished(Result<KuduDriverExportResult, String>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Operation {
    Scanning,
    Applying,
    Restoring,
    Ignoring,
    Exporting,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum DriverSection {
    #[default]
    Inventory,
    Updates,
    Recovery,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum InventorySort {
    #[default]
    PublishedName,
    Provider,
    ClassName,
    Version,
    Size,
}

#[derive(Clone)]
enum PendingAction {
    Apply(KuduDriverApplyRequest),
    Ignore(String, bool, String),
}

pub(super) struct KuduDriverManagerPanel {
    provider: Arc<dyn KuduDriverManagerProvider>,
    backup_root_error: Option<String>,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    operation: Option<Operation>,
    section: DriverSection,
    packages: Vec<KuduDriverPackage>,
    updates: Vec<KuduDriverUpdate>,
    ignored_updates: Vec<KuduDriverUpdate>,
    scan_result: Option<KuduDriverScanResult>,
    update_scan_result: Option<KuduDriverUpdateScanResult>,
    error: Option<String>,
    update_error: Option<String>,
    action_error: Option<String>,
    rollback_error: Option<String>,
    export_error: Option<String>,
    notice: Option<(bool, String)>,
    progress: Option<KuduDriverProgress>,
    action_result: Option<KuduDriverActionResult>,
    export_result: Option<KuduDriverExportResult>,
    confirmation: Option<PendingAction>,
    restore_confirmation: Option<String>,
    export_confirmation: Option<KuduDriverExportRequest>,
    export_cancellation: Option<Arc<AtomicBool>>,
    rollback_backups: Vec<String>,
    updates_disabled: bool,
    pending_local_scan: bool,
    pending_rescan: bool,
    inventory_query: String,
    inventory_class_filter: String,
    inventory_binding_filter: String,
    inventory_age_filter: String,
    inventory_sort: InventorySort,
    inventory_sort_descending: bool,
    inventory_selected: HashSet<String>,
    history_events: Vec<(String, String, String)>,
}

impl KuduDriverManagerPanel {
    pub(super) fn new(
        provider: Arc<dyn KuduDriverManagerProvider>,
        backup_root_error: Option<String>,
    ) -> Self {
        Self {
            provider,
            backup_root_error,
            receiver: None,
            operation: None,
            section: DriverSection::Inventory,
            packages: Vec::new(),
            updates: Vec::new(),
            ignored_updates: Vec::new(),
            scan_result: None,
            update_scan_result: None,
            error: None,
            update_error: None,
            action_error: None,
            rollback_error: None,
            export_error: None,
            notice: None,
            progress: None,
            action_result: None,
            export_result: None,
            confirmation: None,
            restore_confirmation: None,
            export_confirmation: None,
            export_cancellation: None,
            rollback_backups: Vec::new(),
            updates_disabled: false,
            pending_local_scan: false,
            pending_rescan: false,
            inventory_query: String::new(),
            inventory_class_filter: String::new(),
            inventory_binding_filter: String::new(),
            inventory_age_filter: String::new(),
            inventory_sort: InventorySort::PublishedName,
            inventory_sort_descending: false,
            inventory_selected: HashSet::new(),
            history_events: Vec::new(),
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.operation.is_some()
    }

    fn confirmation_open(&self) -> bool {
        self.confirmation.is_some()
            || self.restore_confirmation.is_some()
            || self.export_confirmation.is_some()
    }

    pub(super) fn refresh_on_entry(&mut self) {
        if self.busy() || self.confirmation_open() {
            return;
        }
        self.pending_local_scan = !self.pending_rescan;
        self.error = None;
        self.rollback_error = self.backup_root_error.clone();
    }

    pub(super) fn can_cancel_export(&self) -> bool {
        self.operation == Some(Operation::Exporting) && self.export_cancellation.is_some()
    }

    pub(super) fn cancel_export(&self) -> bool {
        let Some(cancellation) = &self.export_cancellation else {
            return false;
        };
        cancellation.store(true, Ordering::Release);
        true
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
        let mut messages = Vec::new();
        let mut disconnected = false;
        if let Some(receiver) = &self.receiver {
            loop {
                match receiver.try_recv() {
                    Ok(message) => messages.push(message),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }

        let mut finished = false;
        for message in messages {
            match message {
                WorkerMessage::Progress(progress) => self.progress = Some(progress),
                WorkerMessage::LocalScanFinished(packages, backups) => {
                    finished = true;
                    self.finish_package_scan(packages);
                    self.finish_backup_scan(backups);
                    self.operation = None;
                    self.progress = None;
                    self.history_events.push((
                        driver_text(language, "driver_history_inventory_refreshed").to_owned(),
                        driver_text(language, "driver_manager_title").to_owned(),
                        driver_text(language, "driver_history_local_inventory_detail").to_owned(),
                    ));
                }
                WorkerMessage::ScanFinished(packages, updates, backups) => {
                    finished = true;
                    self.finish_package_scan(packages);
                    match updates {
                        Ok(result) => {
                            self.updates = result.updates.clone();
                            self.ignored_updates = result.ignored_updates.clone();
                            self.updates_disabled = result.updates_disabled;
                            self.update_scan_result = Some(result);
                            self.update_error = None;
                        }
                        Err(error) => {
                            self.update_scan_result = None;
                            self.update_error = Some(error);
                        }
                    }
                    self.finish_backup_scan(backups);
                    self.operation = None;
                    self.progress = None;
                    self.history_events.push((
                        driver_text(language, "driver_history_inventory_checked").to_owned(),
                        driver_text(language, "driver_manager_title").to_owned(),
                        driver_text(language, "driver_history_full_inventory_detail").to_owned(),
                    ));
                }
                WorkerMessage::ApplyFinished(result) => {
                    finished = true;
                    self.operation = None;
                    self.progress = None;
                    match result {
                        Ok(result) => {
                            let update_result_pending = has_pending_update_result(&result);
                            self.rollback_backups
                                .extend(result.rollback_backups.iter().cloned());
                            let reboot_note = if result.reboot_required {
                                driver_text(language, "driver_restart_suffix")
                            } else {
                                ""
                            };
                            self.notice = Some((
                                update_result_pending
                                    || result.failed > 0
                                    || result.reboot_required,
                                if update_result_pending {
                                    driver_text(language, "driver_notice_update_result_pending")
                                        .replace("{reboot_note}", reboot_note)
                                } else {
                                    driver_text(language, "driver_notice_changes_finished")
                                        .replace("{installed}", &result.installed.to_string())
                                        .replace("{removed}", &result.removed.to_string())
                                        .replace("{failed}", &result.failed.to_string())
                                        .replace("{reboot_note}", reboot_note)
                                },
                            ));
                            self.history_events.push((
                                driver_text(language, "driver_history_changes_applied").to_owned(),
                                driver_text(language, "driver_manager_title").to_owned(),
                                driver_text(language, "driver_history_changes_summary")
                                    .replace("{installed}", &result.installed.to_string())
                                    .replace("{removed}", &result.removed.to_string())
                                    .replace("{failed}", &result.failed.to_string())
                                    .replace(
                                        "{reboot}",
                                        driver_text(
                                            language,
                                            if result.reboot_required {
                                                "driver_yes"
                                            } else {
                                                "driver_no"
                                            },
                                        ),
                                    ),
                            ));
                            self.action_result = Some(result);
                            self.pending_local_scan = !update_result_pending;
                        }
                        Err(error) => {
                            self.notice = Some((
                                true,
                                driver_text(language, "driver_notice_changes_failed").to_owned(),
                            ));
                            self.action_error = Some(error);
                            self.history_events.push((
                                driver_text(language, "driver_history_changes_failed").to_owned(),
                                driver_text(language, "driver_manager_title").to_owned(),
                                driver_text(language, "driver_history_changes_failed_detail")
                                    .to_owned(),
                            ));
                        }
                    }
                }
                WorkerMessage::RestoreFinished(path, result) => {
                    finished = true;
                    self.operation = None;
                    self.progress = None;
                    match result {
                        Ok(result) => {
                            let restore_succeeded = result.failed == 0;
                            if restore_succeeded {
                                self.rollback_backups.retain(|candidate| candidate != &path);
                            }
                            let reboot_note = if result.reboot_required {
                                driver_text(language, "driver_restart_suffix")
                            } else {
                                ""
                            };
                            self.notice = Some((
                                !restore_succeeded || result.reboot_required,
                                format!(
                                    "{}{reboot_note}",
                                    driver_text(
                                        language,
                                        if restore_succeeded {
                                            "driver_notice_restore_submitted"
                                        } else {
                                            "driver_notice_restore_failed"
                                        },
                                    )
                                ),
                            ));
                            self.action_result = Some(result);
                            self.pending_local_scan = true;
                            self.history_events.push((
                                if restore_succeeded {
                                    driver_text(language, "driver_history_restore_succeeded")
                                } else {
                                    driver_text(language, "driver_history_restore_failed")
                                }
                                .to_owned(),
                                driver_text(language, "driver_manager_title").to_owned(),
                                if restore_succeeded {
                                    driver_text(language, "driver_history_restore_succeeded_detail")
                                } else {
                                    driver_text(language, "driver_history_restore_failed_detail")
                                }
                                .to_owned(),
                            ));
                        }
                        Err(error) => {
                            self.action_error = Some(error);
                            self.history_events.push((
                                driver_text(language, "driver_history_restore_failed").to_owned(),
                                driver_text(language, "driver_manager_title").to_owned(),
                                driver_text(language, "driver_history_restore_error_detail")
                                    .to_owned(),
                            ));
                        }
                    }
                }
                WorkerMessage::IgnoreFinished(id, ignored, result) => {
                    finished = true;
                    self.operation = None;
                    self.progress = None;
                    match result {
                        Ok(result) => {
                            self.move_ignored_update(&id, ignored);
                            let detail = if let Some(error) = result.error {
                                self.update_error = Some(error);
                                driver_text(language, "driver_notice_ignore_unconfirmed").to_owned()
                            } else if result.windows_update_hidden {
                                driver_text(language, "driver_notice_ignore_synced").to_owned()
                            } else {
                                driver_text(language, "driver_notice_ignore_no_match").to_owned()
                            };
                            self.notice = Some((self.update_error.is_some(), detail.clone()));
                            self.history_events.push((
                                if ignored {
                                    driver_text(language, "driver_history_update_ignored")
                                } else {
                                    driver_text(language, "driver_history_update_unignored")
                                }
                                .to_owned(),
                                driver_text(language, "driver_manager_title").to_owned(),
                                detail,
                            ));
                        }
                        Err(error) => {
                            self.update_error = Some(error);
                            self.notice = Some((
                                true,
                                driver_text(language, "driver_notice_ignore_failed").to_owned(),
                            ));
                            self.history_events.push((
                                driver_text(language, "driver_history_ignore_failed").to_owned(),
                                driver_text(language, "driver_manager_title").to_owned(),
                                driver_text(language, "driver_history_ignore_failed_detail")
                                    .to_owned(),
                            ));
                        }
                    }
                }
                WorkerMessage::ExportFinished(result) => {
                    finished = true;
                    self.operation = None;
                    self.export_cancellation = None;
                    self.progress = None;
                    match result {
                        Ok(result) => {
                            let summary = export_summary(language, &result);
                            let success_count = result
                                .items
                                .iter()
                                .filter(|item| item.status == KuduDriverExportItemStatus::Exported)
                                .count();
                            let failed_count = result
                                .items
                                .iter()
                                .filter(|item| item.status == KuduDriverExportItemStatus::Failed)
                                .count();
                            let skipped_count = result
                                .items
                                .iter()
                                .filter(|item| {
                                    item.status == KuduDriverExportItemStatus::SkippedChanged
                                })
                                .count();
                            let cancelled = result.cancelled;
                            let detail = driver_text(language, "driver_history_export_summary")
                                .replace("{exported}", &success_count.to_string())
                                .replace("{failed}", &failed_count.to_string())
                                .replace("{skipped}", &skipped_count.to_string())
                                .replace(
                                    "{cancelled}",
                                    if cancelled {
                                        driver_text(language, "driver_cancelled_suffix")
                                    } else {
                                        ""
                                    },
                                );
                            self.notice = Some((
                                failed_count > 0 || skipped_count > 0 || cancelled,
                                summary.clone(),
                            ));
                            self.history_events.push((
                                driver_text(language, "driver_history_exported").to_owned(),
                                driver_text(language, "driver_manager_title").to_owned(),
                                detail,
                            ));
                            self.export_result = Some(result);
                            self.export_error = None;
                        }
                        Err(error) => {
                            self.export_error = Some(error);
                            self.notice = Some((
                                true,
                                driver_text(language, "driver_notice_export_failed").to_owned(),
                            ));
                            self.history_events.push((
                                driver_text(language, "driver_history_export_failed").to_owned(),
                                driver_text(language, "driver_manager_title").to_owned(),
                                driver_text(language, "driver_history_export_failed_detail")
                                    .to_owned(),
                            ));
                        }
                    }
                }
            }
        }

        if finished {
            self.receiver = None;
        }
        if disconnected {
            self.receiver = None;
            if self.operation.take().is_some() {
                self.progress = None;
                self.export_cancellation = None;
                self.notice = Some((
                    true,
                    driver_text(language, "driver_error_worker_stopped").to_owned(),
                ));
                self.history_events.push((
                    driver_text(language, "driver_history_worker_stopped").to_owned(),
                    driver_text(language, "driver_manager_title").to_owned(),
                    driver_text(language, "driver_history_worker_stopped_detail").to_owned(),
                ));
            }
        }

        if !other_operations_busy && !self.busy() {
            if self.pending_rescan {
                self.pending_rescan = false;
                self.start_full_scan();
            } else if self.pending_local_scan {
                self.pending_local_scan = false;
                self.start_local_scan();
            }
        }
        if self.busy() || self.pending_local_scan || self.pending_rescan {
            context.request_repaint_after(Duration::from_millis(150));
        }
    }

    fn finish_package_scan(&mut self, result: Result<KuduDriverScanResult, String>) {
        match result {
            Ok(result) => {
                let current_ids = result
                    .packages
                    .iter()
                    .map(|package| package.id.as_str())
                    .collect::<HashSet<_>>();
                self.inventory_selected
                    .retain(|id| current_ids.contains(id.as_str()));
                self.packages = result.packages.clone();
                self.scan_result = Some(result);
                self.error = None;
            }
            Err(error) => {
                self.error = Some(error);
                self.scan_result = None;
                self.packages.clear();
                self.inventory_selected.clear();
            }
        }
    }

    fn finish_backup_scan(&mut self, result: Result<Vec<String>, String>) {
        match result {
            Ok(backups) => {
                self.rollback_backups = backups;
                self.rollback_error = self.backup_root_error.clone();
            }
            Err(error) => self.rollback_error = Some(error),
        }
    }

    fn move_ignored_update(&mut self, id: &str, ignored: bool) {
        if ignored {
            if let Some(index) = self
                .updates
                .iter()
                .position(|update| update.update_id == id)
            {
                let mut update = self.updates.remove(index);
                update.selected = false;
                self.ignored_updates.push(update);
            }
        } else if let Some(index) = self
            .ignored_updates
            .iter()
            .position(|update| update.update_id == id)
        {
            let mut update = self.ignored_updates.remove(index);
            update.is_hidden = false;
            update.selected = true;
            self.updates.push(update);
        }
        if let Some(result) = &mut self.update_scan_result {
            result.total_available = self.updates.len();
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        let host_busy = other_operations_busy || self.busy();
        egui::ScrollArea::vertical()
            .id_salt("unified_kudu_driver_manager_page")
            .show(ui, |ui| {
                crate::material_card(ui, theme, |ui| {
                    ui.heading(driver_text(language, "driver_manager_title"));
                    ui.label(driver_text(language, "driver_manager_description"));
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                !host_busy && !self.confirmation_open(),
                                egui::Button::new(driver_text(
                                    language,
                                    "driver_refresh_inventory",
                                )),
                            )
                            .clicked()
                        {
                            self.pending_local_scan = true;
                        }
                        if ui
                            .add_enabled(
                                !host_busy && !self.confirmation_open(),
                                egui::Button::new(driver_text(language, "driver_check_updates")),
                            )
                            .clicked()
                        {
                            self.pending_rescan = true;
                        }
                        if self.can_cancel_export()
                            && ui
                                .button(driver_text(language, "driver_cancel_export"))
                                .clicked()
                        {
                            self.cancel_export();
                        }
                    });
                    if host_busy && !self.busy() {
                        ui.colored_label(
                            app_material::warning(),
                            driver_text(language, "driver_other_operation_busy"),
                        );
                    }
                    if let Some(error) = &self.backup_root_error {
                        ui.colored_label(
                            app_material::warning(),
                            driver_text(language, "driver_rollback_folder_unavailable")
                                .replace("{error}", error),
                        );
                    }
                    self.render_progress(ui, language);
                    if let Some(error) = &self.error {
                        ui.colored_label(
                            app_material::error(),
                            driver_text(language, "driver_inventory_error")
                                .replace("{error}", error),
                        );
                    }
                    if let Some(error) = &self.update_error {
                        ui.colored_label(
                            app_material::error(),
                            driver_text(language, "driver_update_error").replace("{error}", error),
                        );
                    }
                    if let Some(error) = &self.action_error {
                        ui.colored_label(
                            app_material::error(),
                            driver_text(language, "driver_operation_error")
                                .replace("{error}", error),
                        );
                    }
                    if let Some(error) = &self.rollback_error {
                        ui.colored_label(
                            app_material::error(),
                            driver_text(language, "driver_rollback_error")
                                .replace("{error}", error),
                        );
                    }
                    if let Some(error) = &self.export_error {
                        ui.colored_label(
                            app_material::error(),
                            driver_text(language, "driver_export_error").replace("{error}", error),
                        );
                    }
                    if let Some((warning, notice)) = &self.notice {
                        ui.colored_label(
                            if *warning {
                                app_material::warning()
                            } else {
                                app_material::success()
                            },
                            notice,
                        );
                    }
                    if self.updates_disabled {
                        ui.colored_label(
                            app_material::warning(),
                            driver_text(language, "driver_updates_disabled_policy"),
                        );
                    }
                    self.render_summary(ui, language);
                    ui.horizontal_wrapped(|ui| {
                        for (section, label) in [
                            (DriverSection::Inventory, "driver_tab_inventory"),
                            (DriverSection::Updates, "driver_tab_updates"),
                            (DriverSection::Recovery, "driver_tab_rollback"),
                        ] {
                            ui.selectable_value(
                                &mut self.section,
                                section,
                                driver_text(language, label),
                            );
                        }
                    });
                });

                match self.section {
                    DriverSection::Inventory => {
                        self.render_inventory(ui, theme, host_busy, language);
                        self.render_stale_packages(ui, theme, host_busy, language);
                    }
                    DriverSection::Updates => self.render_updates(ui, theme, host_busy, language),
                    DriverSection::Recovery => {
                        self.render_rollback_backups(ui, theme, host_busy, language);
                    }
                }
                self.render_action_result(ui, theme, language);
                self.render_export_result(ui, theme, language);
            });
        self.render_confirmation(ui.ctx(), theme, host_busy, language);
    }

    fn render_progress(&self, ui: &mut egui::Ui, language: crate::language::Language) {
        if self.pending_local_scan && self.operation.is_none() {
            crate::loading(ui, driver_text(language, "driver_waiting_inventory_scan"));
        } else if self.operation == Some(Operation::Scanning) && self.progress.is_none() {
            crate::loading(ui, driver_text(language, "driver_reading_local_data"));
        }
        let Some(progress) = &self.progress else {
            return;
        };
        let phase = match progress.phase {
            KuduDriverProgressPhase::Enumerating => "driver_phase_enumerating",
            KuduDriverProgressPhase::Analyzing => "driver_phase_analyzing",
            KuduDriverProgressPhase::Measuring => "driver_phase_measuring",
            KuduDriverProgressPhase::CheckingUpdates => "driver_phase_checking_updates",
            KuduDriverProgressPhase::Downloading => "driver_phase_downloading",
            KuduDriverProgressPhase::Installing => "driver_phase_installing",
            KuduDriverProgressPhase::Exporting => "driver_phase_exporting",
        };
        let fraction = (progress.percent.min(100) as f32 / 100.0).clamp(0.0, 1.0);
        ui.label(driver_text(language, phase));
        ui.add(
            egui::ProgressBar::new(fraction)
                .show_percentage()
                .text(format!(
                    "{} / {} · {}",
                    progress.current, progress.total, progress.current_label
                )),
        );
    }

    fn render_summary(&self, ui: &mut egui::Ui, language: crate::language::Language) {
        if let Some(result) = &self.scan_result {
            let unknown_sizes = result
                .packages
                .iter()
                .filter(|package| !package.is_current && !package.size_known)
                .count();
            let unknown_bindings = result
                .packages
                .iter()
                .filter(|package| package.binding_state == KuduDriverBindingState::Unknown)
                .count();
            ui.horizontal_wrapped(|ui| {
                ui.strong(
                    driver_text(language, "driver_summary_packages")
                        .replace("{count}", &result.packages.len().to_string()),
                );
                ui.label(
                    driver_text(language, "driver_summary_superseded")
                        .replace("{count}", &result.total_stale_count.to_string()),
                );
                ui.label(
                    driver_text(language, "driver_summary_known_bytes")
                        .replace("{bytes}", &format_bytes(result.total_stale_size)),
                );
                if unknown_sizes > 0 {
                    ui.label(
                        driver_text(language, "driver_summary_unknown_sizes")
                            .replace("{count}", &unknown_sizes.to_string()),
                    );
                }
                if unknown_bindings > 0 {
                    ui.colored_label(
                        app_material::warning(),
                        driver_text(language, "driver_summary_unknown_bindings")
                            .replace("{count}", &unknown_bindings.to_string()),
                    );
                }
            });
            match result.enumeration_mode {
                KuduDriverEnumerationMode::StructuredXml => {
                    ui.small(driver_text(language, "driver_source_structured"));
                }
                KuduDriverEnumerationMode::LegacyTextFallback => {
                    ui.colored_label(
                        app_material::warning(),
                        driver_text(language, "driver_source_legacy"),
                    );
                }
                KuduDriverEnumerationMode::Unknown => {
                    ui.colored_label(
                        app_material::warning(),
                        driver_text(language, "driver_source_unknown"),
                    );
                }
            }
        }
        if let Some(result) = &self.update_scan_result {
            ui.small(
                driver_text(language, "driver_summary_update_scan")
                    .replace("{count}", &result.total_available.to_string())
                    .replace("{milliseconds}", &result.scan_duration_ms.to_string()),
            );
        }
    }

    fn render_inventory(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        host_busy: bool,
        language: crate::language::Language,
    ) {
        crate::material_card(ui, theme, |ui| {
            ui.heading(driver_text(language, "driver_inventory_title"));
            ui.label(driver_text(language, "driver_inventory_description"));
            let classes = self
                .packages
                .iter()
                .map(|package| package.class_name.clone())
                .filter(|class_name| !class_name.is_empty())
                .collect::<BTreeSet<_>>();
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.inventory_query)
                        .hint_text(driver_text(language, "driver_inventory_search"))
                        .desired_width(260.0),
                );
                egui::ComboBox::from_id_salt("unified_kudu_driver_class")
                    .selected_text(if self.inventory_class_filter.is_empty() {
                        driver_text(language, "driver_all_classes")
                    } else {
                        self.inventory_class_filter.as_str()
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.inventory_class_filter,
                            String::new(),
                            driver_text(language, "driver_all_classes"),
                        );
                        for class in &classes {
                            ui.selectable_value(
                                &mut self.inventory_class_filter,
                                class.clone(),
                                class,
                            );
                        }
                    });
                egui::ComboBox::from_id_salt("unified_kudu_driver_binding")
                    .selected_text(binding_filter_label(
                        language,
                        &self.inventory_binding_filter,
                    ))
                    .show_ui(ui, |ui| {
                        for (value, label) in [
                            ("", "driver_all_binding_states"),
                            ("bound", "driver_bound_to_device"),
                            ("unbound", "driver_no_device_record"),
                            ("unknown", "driver_unknown"),
                        ] {
                            ui.selectable_value(
                                &mut self.inventory_binding_filter,
                                value.to_owned(),
                                driver_text(language, label),
                            );
                        }
                    });
                egui::ComboBox::from_id_salt("unified_kudu_driver_age")
                    .selected_text(age_filter_label(language, &self.inventory_age_filter))
                    .show_ui(ui, |ui| {
                        for (value, label) in [
                            ("", "driver_all_version_states"),
                            ("candidate", "driver_superseded_candidates"),
                            ("other", "driver_other_packages"),
                        ] {
                            ui.selectable_value(
                                &mut self.inventory_age_filter,
                                value.to_owned(),
                                driver_text(language, label),
                            );
                        }
                    });
                egui::ComboBox::from_id_salt("unified_kudu_driver_sort")
                    .selected_text(sort_label(language, self.inventory_sort))
                    .show_ui(ui, |ui| {
                        for (sort, label) in [
                            (InventorySort::PublishedName, "driver_column_published_inf"),
                            (InventorySort::Provider, "driver_column_provider"),
                            (InventorySort::ClassName, "driver_column_device_class"),
                            (InventorySort::Version, "driver_column_version"),
                            (InventorySort::Size, "driver_column_package_size"),
                        ] {
                            ui.selectable_value(
                                &mut self.inventory_sort,
                                sort,
                                driver_text(language, label),
                            );
                        }
                    });
                if ui
                    .button(if self.inventory_sort_descending {
                        driver_text(language, "driver_sort_descending")
                    } else {
                        driver_text(language, "driver_sort_ascending")
                    })
                    .clicked()
                {
                    self.inventory_sort_descending = !self.inventory_sort_descending;
                }
            });

            if self.scan_result.is_none() {
                if self.operation == Some(Operation::Scanning) || self.pending_local_scan {
                    crate::loading(ui, driver_text(language, "driver_loading_packages"));
                } else {
                    ui.label(driver_text(language, "driver_refresh_inventory_prompt"));
                }
                return;
            }

            let query = self.inventory_query.trim().to_ascii_lowercase();
            let class_filter = self.inventory_class_filter.as_str();
            let binding_filter = self.inventory_binding_filter.as_str();
            let age_filter = self.inventory_age_filter.as_str();
            let mut rows = self
                .packages
                .iter()
                .filter(|package| {
                    if !class_filter.is_empty() && package.class_name != class_filter {
                        return false;
                    }
                    let binding_matches = match binding_filter {
                        "bound" => {
                            package.binding_state == KuduDriverBindingState::BoundToDeviceRecord
                        }
                        "unbound" => {
                            package.binding_state == KuduDriverBindingState::NoDeviceRecord
                        }
                        "unknown" => package.binding_state == KuduDriverBindingState::Unknown,
                        _ => true,
                    };
                    let age_matches = match age_filter {
                        "candidate" => !package.is_current,
                        "other" => package.is_current,
                        _ => true,
                    };
                    let query_matches = query.is_empty()
                        || [
                            package.published_name.as_str(),
                            package.original_name.as_str(),
                            package.provider.as_str(),
                            package.class_name.as_str(),
                            package.version.as_str(),
                            package.date.as_str(),
                            package.signer.as_str(),
                        ]
                        .iter()
                        .any(|value| value.to_ascii_lowercase().contains(&query));
                    binding_matches && age_matches && query_matches
                })
                .collect::<Vec<_>>();
            let sort = self.inventory_sort;
            let descending = self.inventory_sort_descending;
            rows.sort_by(|left, right| {
                let order = match sort {
                    InventorySort::PublishedName => left.published_name.cmp(&right.published_name),
                    InventorySort::Provider => left.provider.cmp(&right.provider),
                    InventorySort::ClassName => left.class_name.cmp(&right.class_name),
                    InventorySort::Version => {
                        compare_inventory_versions(&left.version, &right.version)
                    }
                    InventorySort::Size => left
                        .size_known
                        .cmp(&right.size_known)
                        .then_with(|| left.size_bytes.cmp(&right.size_bytes)),
                };
                if descending { order.reverse() } else { order }
            });

            let visible_ids = rows
                .iter()
                .map(|package| package.id.clone())
                .collect::<Vec<_>>();
            let export_allowed = !host_busy
                && !self.busy()
                && !self.confirmation_open()
                && self.scan_result.as_ref().is_some_and(|result| {
                    result.enumeration_mode != KuduDriverEnumerationMode::Unknown
                });
            let mut export_selected = false;
            let mut export_all = false;
            ui.horizontal_wrapped(|ui| {
                let selected_count = self.inventory_selected.len();
                if ui
                    .add_enabled(
                        export_allowed
                            && selected_count > 0
                            && selected_count <= MAX_KUDU_DRIVER_EXPORT_COUNT,
                        egui::Button::new(
                            driver_text(language, "driver_export_selected")
                                .replace("{count}", &selected_count.to_string()),
                        ),
                    )
                    .clicked()
                {
                    export_selected = true;
                }
                if ui
                    .add_enabled(
                        export_allowed
                            && !self.packages.is_empty()
                            && self.packages.len() <= MAX_KUDU_DRIVER_EXPORT_COUNT,
                        egui::Button::new(
                            driver_text(language, "driver_export_all")
                                .replace("{count}", &self.packages.len().to_string()),
                        ),
                    )
                    .clicked()
                {
                    export_all = true;
                }
                if ui
                    .add_enabled(
                        !visible_ids.is_empty()
                            && self.inventory_selected.len() < MAX_KUDU_DRIVER_EXPORT_COUNT,
                        egui::Button::new(driver_text(language, "driver_select_filtered_rows")),
                    )
                    .clicked()
                {
                    for id in &visible_ids {
                        if self.inventory_selected.len() >= MAX_KUDU_DRIVER_EXPORT_COUNT {
                            break;
                        }
                        self.inventory_selected.insert(id.clone());
                    }
                }
                if ui
                    .add_enabled(
                        !self.inventory_selected.is_empty(),
                        egui::Button::new(driver_text(language, "driver_clear_selection")),
                    )
                    .clicked()
                {
                    self.inventory_selected.clear();
                }
            });
            ui.small(
                driver_text(language, "driver_inventory_showing")
                    .replace("{visible}", &rows.len().to_string())
                    .replace("{total}", &self.packages.len().to_string())
                    .replace("{selected}", &self.inventory_selected.len().to_string()),
            );
            if self.inventory_selected.len() > MAX_KUDU_DRIVER_EXPORT_COUNT
                || self.packages.len() > MAX_KUDU_DRIVER_EXPORT_COUNT
            {
                ui.small(driver_text(language, "driver_export_limit_hint"));
            }
            if rows.is_empty() {
                ui.label(driver_text(language, "driver_no_inventory_matches"));
            } else {
                let selection = &mut self.inventory_selected;
                egui::ScrollArea::horizontal()
                    .id_salt("unified_kudu_driver_inventory_horizontal")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for (width, heading) in [
                                (42.0, "driver_column_select"),
                                (92.0, "driver_column_published_inf"),
                                (150.0, "driver_column_provider"),
                                (140.0, "driver_column_original_inf"),
                                (112.0, "driver_column_device_class"),
                                (110.0, "driver_column_version"),
                                (98.0, "driver_column_date"),
                                (165.0, "driver_column_signer"),
                                (125.0, "driver_column_device_binding"),
                                (104.0, "driver_column_file_size"),
                                (142.0, "driver_column_version_state"),
                            ] {
                                ui.add_sized(
                                    [width, 24.0],
                                    egui::Label::new(
                                        egui::RichText::new(driver_text(language, heading))
                                            .strong(),
                                    )
                                    .truncate(),
                                );
                            }
                        });
                        egui::ScrollArea::vertical()
                            .id_salt("unified_kudu_driver_inventory_rows")
                            .max_height(360.0)
                            .show_rows(ui, 28.0, rows.len(), |ui, visible_rows| {
                                for index in visible_rows {
                                    let package = rows[index];
                                    ui.horizontal(|ui| {
                                        let mut selected = selection.contains(&package.id);
                                        if ui
                                            .add_enabled_ui(
                                                selected
                                                    || selection.len()
                                                        < MAX_KUDU_DRIVER_EXPORT_COUNT,
                                                |ui| {
                                                    ui.add_sized(
                                                        [42.0, 24.0],
                                                        egui::Checkbox::new(&mut selected, ""),
                                                    )
                                                },
                                            )
                                            .inner
                                            .changed()
                                        {
                                            if selected {
                                                selection.insert(package.id.clone());
                                            } else {
                                                selection.remove(&package.id);
                                            }
                                        }
                                        for (width, value) in [
                                            (92.0, package.published_name.as_str()),
                                            (150.0, package.provider.as_str()),
                                            (140.0, package.original_name.as_str()),
                                            (112.0, package.class_name.as_str()),
                                            (110.0, package.version.as_str()),
                                            (98.0, package.date.as_str()),
                                            (165.0, package.signer.as_str()),
                                        ] {
                                            ui.add_sized(
                                                [width, 24.0],
                                                egui::Label::new(value).truncate(),
                                            );
                                        }
                                        ui.add_sized(
                                            [125.0, 24.0],
                                            egui::Label::new(binding_label(
                                                language,
                                                package.binding_state,
                                            ))
                                            .truncate(),
                                        );
                                        ui.add_sized(
                                            [104.0, 24.0],
                                            egui::Label::new(if package.size_known {
                                                format_bytes(package.size_bytes)
                                            } else {
                                                driver_text(language, "driver_unknown").to_owned()
                                            })
                                            .truncate(),
                                        );
                                        ui.add_sized(
                                            [142.0, 24.0],
                                            egui::Label::new(if package.is_current {
                                                driver_text(language, "driver_not_superseded")
                                            } else {
                                                driver_text(language, "driver_superseded_candidate")
                                            })
                                            .truncate(),
                                        );
                                    });
                                }
                            });
                    });
            }
            if export_selected {
                let selection = self
                    .packages
                    .iter()
                    .filter(|package| self.inventory_selected.contains(&package.id))
                    .map(export_selection)
                    .collect();
                self.choose_export_destination(selection, language);
            } else if export_all {
                let selection = self.packages.iter().map(export_selection).collect();
                self.choose_export_destination(selection, language);
            }
        });
    }

    fn render_stale_packages(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        host_busy: bool,
        language: crate::language::Language,
    ) {
        crate::material_card(ui, theme, |ui| {
            ui.heading(driver_text(language, "driver_stale_title"));
            ui.label(driver_text(language, "driver_stale_description"));
            let candidates = self
                .packages
                .iter()
                .enumerate()
                .filter(|(_, package)| !package.is_current)
                .map(|(index, _)| index)
                .collect::<Vec<_>>();
            if self.scan_result.is_none() {
                if self.operation == Some(Operation::Scanning) || self.pending_local_scan {
                    crate::loading(ui, driver_text(language, "driver_stale_loading"));
                } else {
                    ui.label(driver_text(language, "driver_no_scan"));
                }
                return;
            }
            if candidates.is_empty() {
                ui.label(driver_text(language, "driver_no_stale_packages"));
                return;
            }
            let inventory_known = self.scan_result.as_ref().is_some_and(|result| {
                result.enumeration_mode != KuduDriverEnumerationMode::Unknown
            });
            let can_select =
                !host_busy && !self.busy() && !self.confirmation_open() && inventory_known;
            let mut selected_count = self
                .packages
                .iter()
                .filter(|package| !package.is_current && package.selected)
                .count();
            for index in &candidates {
                let package = &mut self.packages[*index];
                ui.horizontal_wrapped(|ui| {
                    let mut selected = package.selected;
                    let can_change =
                        can_select && (selected || selected_count < MAX_KUDU_DRIVER_EXPORT_COUNT);
                    if ui
                        .add_enabled_ui(can_change, |ui| ui.checkbox(&mut selected, ""))
                        .inner
                        .changed()
                    {
                        package.selected = selected;
                        if selected {
                            selected_count += 1;
                        } else {
                            selected_count = selected_count.saturating_sub(1);
                        }
                    }
                    ui.vertical(|ui| {
                        ui.strong(format!("{} · {}", package.provider, package.original_name));
                        let size = if package.size_known {
                            driver_text(language, "driver_package_files")
                                .replace("{size}", &format_bytes(package.size_bytes))
                        } else {
                            driver_text(language, "driver_package_size_unknown").to_owned()
                        };
                        ui.small(
                            driver_text(language, "driver_stale_package_summary")
                                .replace("{published}", &package.published_name)
                                .replace("{version}", &package.version)
                                .replace("{class}", &package.class_name)
                                .replace("{size}", &size)
                                .replace(
                                    "{binding}",
                                    binding_label(language, package.binding_state),
                                ),
                        );
                    });
                });
            }
            let selected = selected_count;
            if selected > MAX_KUDU_DRIVER_EXPORT_COUNT {
                ui.colored_label(
                    app_material::warning(),
                    driver_text(language, "driver_change_limit_hint"),
                );
            }
            if selected > 0 {
                if ui
                    .add_enabled(
                        !host_busy
                            && !self.busy()
                            && !self.confirmation_open()
                            && inventory_known
                            && selected <= MAX_KUDU_DRIVER_EXPORT_COUNT,
                        egui::Button::new(
                            driver_text(language, "driver_review_removal")
                                .replace("{count}", &selected.to_string()),
                        ),
                    )
                    .clicked()
                {
                    self.confirmation = Some(PendingAction::Apply(KuduDriverApplyRequest {
                        confirmed: false,
                        update_ids: Vec::new(),
                        stale_published_names: self
                            .packages
                            .iter()
                            .filter(|package| !package.is_current && package.selected)
                            .map(|package| package.published_name.clone())
                            .collect(),
                    }));
                }
            }
        });
    }

    fn render_updates(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        host_busy: bool,
        language: crate::language::Language,
    ) {
        crate::material_card(ui, theme, |ui| {
            ui.heading(driver_text(language, "driver_updates_title"));
            ui.label(driver_text(language, "driver_updates_description"));
            if let Some(result) = &self.update_scan_result {
                ui.label(
                    driver_text(language, "driver_updates_counts")
                        .replace("{available}", &result.total_available.to_string())
                        .replace("{hidden}", &self.ignored_updates.len().to_string()),
                );
            }
            if self.update_scan_result.is_none() && self.update_error.is_none() {
                if self.operation == Some(Operation::Scanning) || self.pending_rescan {
                    crate::loading(ui, driver_text(language, "driver_updates_loading"));
                } else {
                    ui.label(driver_text(language, "driver_no_update_scan"));
                }
            }
            let controls_disabled = host_busy || self.busy() || self.confirmation_open();
            let mut selected_update_count =
                self.updates.iter().filter(|update| update.selected).count();
            if self.updates.is_empty() {
                if self.update_scan_result.is_some() {
                    ui.label(driver_text(language, "driver_no_updates"));
                }
            } else {
                for update in &mut self.updates {
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        let mut selected = update.selected;
                        let can_change = !controls_disabled
                            && (selected || selected_update_count < MAX_KUDU_DRIVER_EXPORT_COUNT);
                        if ui
                            .add_enabled_ui(can_change, |ui| ui.checkbox(&mut selected, ""))
                            .inner
                            .changed()
                        {
                            update.selected = selected;
                            if selected {
                                selected_update_count += 1;
                            } else {
                                selected_update_count = selected_update_count.saturating_sub(1);
                            }
                        }
                        ui.vertical(|ui| {
                            ui.strong(&update.device_name);
                            ui.label(format!(
                                "{} · {} → {} · {} · {}",
                                update.provider,
                                if update.current_version.is_empty() {
                                    driver_text(language, "driver_unknown_version")
                                } else {
                                    &update.current_version
                                },
                                update.available_version,
                                update.class_name,
                                update.download_size
                            ));
                            if update.is_hidden {
                                ui.small(driver_text(language, "driver_update_hidden"));
                            }
                        });
                        if ui
                            .add_enabled(
                                !controls_disabled,
                                egui::Button::new(driver_text(language, "driver_ignore_update")),
                            )
                            .clicked()
                        {
                            self.confirmation = Some(PendingAction::Ignore(
                                update.update_id.clone(),
                                true,
                                format!("{} · {}", update.device_name, update.update_title),
                            ));
                        }
                    });
                }
            }

            if selected_update_count > MAX_KUDU_DRIVER_EXPORT_COUNT {
                ui.colored_label(
                    app_material::warning(),
                    driver_text(language, "driver_update_limit_hint"),
                );
            }

            if !self.ignored_updates.is_empty() {
                ui.collapsing(
                    driver_text(language, "driver_ignored_updates_title")
                        .replace("{count}", &self.ignored_updates.len().to_string()),
                    |ui| {
                        for update in &self.ignored_updates {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(format!(
                                    "{} · {} · {}",
                                    update.device_name, update.provider, update.available_version
                                ));
                                if ui
                                    .add_enabled(
                                        !controls_disabled,
                                        egui::Button::new(driver_text(
                                            language,
                                            "driver_show_update_again",
                                        )),
                                    )
                                    .clicked()
                                {
                                    self.confirmation = Some(PendingAction::Ignore(
                                        update.update_id.clone(),
                                        false,
                                        format!("{} · {}", update.device_name, update.update_title),
                                    ));
                                }
                            });
                        }
                    },
                );
            }

            let selected_updates = selected_update_count;
            let selected_stale = self
                .packages
                .iter()
                .filter(|package| !package.is_current && package.selected)
                .count();
            let can_apply_stale = self.scan_result.as_ref().is_some_and(|result| {
                result.enumeration_mode != KuduDriverEnumerationMode::Unknown
            });
            if selected_updates + selected_stale > 0 {
                if ui
                    .add_enabled(
                        !controls_disabled
                            && selected_updates <= MAX_KUDU_DRIVER_EXPORT_COUNT
                            && (selected_stale == 0 || can_apply_stale),
                        egui::Button::new(
                            driver_text(language, "driver_review_selected_changes").replace(
                                "{count}",
                                &(selected_updates + selected_stale).to_string(),
                            ),
                        ),
                    )
                    .clicked()
                {
                    self.confirmation = Some(PendingAction::Apply(KuduDriverApplyRequest {
                        confirmed: false,
                        update_ids: self
                            .updates
                            .iter()
                            .filter(|update| update.selected)
                            .map(|update| update.update_id.clone())
                            .collect(),
                        stale_published_names: self
                            .packages
                            .iter()
                            .filter(|package| !package.is_current && package.selected)
                            .map(|package| package.published_name.clone())
                            .collect(),
                    }));
                }
            }
        });
    }

    fn render_action_result(
        &self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        language: crate::language::Language,
    ) {
        let Some(result) = &self.action_result else {
            return;
        };
        crate::material_card(ui, theme, |ui| {
            ui.heading(driver_text(language, "driver_last_change"));
            let space = if result.space_recovered_complete {
                driver_text(language, "driver_estimated_package_bytes")
                    .replace("{bytes}", &format_bytes(result.space_recovered))
            } else {
                driver_text(language, "driver_estimated_bytes_remaining_unknown")
                    .replace("{bytes}", &format_bytes(result.space_recovered))
            };
            ui.label(
                driver_text(language, "driver_action_result_summary")
                    .replace("{installed}", &result.installed.to_string())
                    .replace("{removed}", &result.removed.to_string())
                    .replace("{failed}", &result.failed.to_string())
                    .replace("{space}", &space),
            );
            ui.small(driver_text(language, "driver_package_size_disclaimer"));
            if result.reboot_required {
                ui.colored_label(
                    app_material::warning(),
                    driver_text(language, "driver_restart_required"),
                );
            }
            if has_pending_update_result(result) {
                ui.colored_label(
                    app_material::warning(),
                    driver_text(language, "driver_update_result_pending_detail"),
                );
            }
            for error in &result.errors {
                ui.colored_label(
                    app_material::error(),
                    driver_text(language, "driver_item_error")
                        .replace("{item}", &error.item)
                        .replace("{error}", &error.reason),
                );
            }
        });
    }

    fn render_export_result(
        &self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        language: crate::language::Language,
    ) {
        let Some(result) = &self.export_result else {
            return;
        };
        crate::material_card(ui, theme, |ui| {
            ui.heading(driver_text(language, "driver_latest_export"));
            if result.output_directory.is_empty() {
                ui.label(driver_text(language, "driver_export_no_output"));
            } else {
                ui.label(
                    driver_text(language, "driver_export_output_folder")
                        .replace("{path}", &result.output_directory),
                );
            }
            if result.cancelled {
                ui.colored_label(
                    app_material::warning(),
                    driver_text(language, "driver_export_cancelled_notice"),
                );
            }
            for item in &result.items {
                let status = match item.status {
                    KuduDriverExportItemStatus::Exported => "driver_export_status_exported",
                    KuduDriverExportItemStatus::Failed => "driver_export_status_failed",
                    KuduDriverExportItemStatus::SkippedChanged => {
                        "driver_export_status_skipped_changed"
                    }
                    KuduDriverExportItemStatus::Cancelled => "driver_export_status_cancelled",
                    KuduDriverExportItemStatus::NotAttempted => {
                        "driver_export_status_not_attempted"
                    }
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        driver_text(language, "driver_export_item_status")
                            .replace("{name}", &item.published_name)
                            .replace("{status}", driver_text(language, status)),
                    );
                    if let Some(path) = &item.exported_inf_path {
                        ui.small(path);
                    } else if let Some(error) = &item.error {
                        ui.colored_label(app_material::error(), error);
                    }
                });
            }
        });
    }

    fn render_rollback_backups(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        host_busy: bool,
        language: crate::language::Language,
    ) {
        crate::material_card(ui, theme, |ui| {
            ui.heading(driver_text(language, "driver_rollback_packages_title"));
            ui.label(driver_text(
                language,
                "driver_rollback_packages_description",
            ));
            if self.operation == Some(Operation::Scanning) && self.rollback_backups.is_empty() {
                crate::loading(
                    ui,
                    driver_text(language, "driver_loading_rollback_packages"),
                );
            }
            if self.rollback_backups.is_empty() {
                ui.label(driver_text(language, "driver_no_rollback_packages"));
                return;
            }
            for path in self.rollback_backups.clone() {
                ui.horizontal_wrapped(|ui| {
                    ui.monospace(&path);
                    if ui
                        .add_enabled(
                            !host_busy && !self.busy() && !self.confirmation_open(),
                            egui::Button::new(driver_text(language, "driver_restore_ellipsis")),
                        )
                        .clicked()
                    {
                        self.restore_confirmation = Some(path.clone());
                    }
                });
            }
        });
    }

    fn render_confirmation(
        &mut self,
        context: &egui::Context,
        theme: app_material::ThemeMode,
        host_busy: bool,
        language: crate::language::Language,
    ) {
        if let Some(path) = self.restore_confirmation.clone() {
            let mut open = true;
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new(driver_text(language, "driver_confirm_restore_title"))
                .id(egui::Id::new("unified_kudu_driver_restore_confirmation"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .show(context, |ui| {
                    crate::material_card(ui, theme, |ui| {
                        ui.label(driver_text(language, "driver_confirm_restore_description"));
                        ui.monospace(&path);
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    !host_busy && !self.busy(),
                                    egui::Button::new(driver_text(
                                        language,
                                        "driver_confirm_restore",
                                    )),
                                )
                                .clicked()
                            {
                                confirm = true;
                            }
                            if ui.button(driver_text(language, "driver_cancel")).clicked() {
                                cancel = true;
                            }
                        });
                    });
                });
            if !open || cancel {
                self.restore_confirmation = None;
            } else if confirm {
                self.restore_confirmation = None;
                self.start_restore(path);
            }
        }

        if let Some(action) = self.confirmation.clone() {
            let mut open = true;
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new(driver_text(
                language,
                match &action {
                    PendingAction::Apply(_) => "driver_review_changes_title",
                    PendingAction::Ignore(_, _, _) => "driver_confirm_ignore_title",
                },
            ))
            .id(egui::Id::new("unified_kudu_driver_action_confirmation"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .show(context, |ui| {
                crate::material_card(ui, theme, |ui| {
                    match &action {
                        PendingAction::Apply(request) => {
                            ui.label(
                                driver_text(language, "driver_confirm_apply_summary")
                                    .replace("{updates}", &request.update_ids.len().to_string())
                                    .replace(
                                        "{packages}",
                                        &request.stale_published_names.len().to_string(),
                                    ),
                            );
                            ui.label(driver_text(language, "driver_confirm_apply_description"));
                            egui::ScrollArea::vertical()
                                .max_height(240.0)
                                .show(ui, |ui| {
                                    for id in &request.update_ids {
                                        let detail = self
                                            .updates
                                            .iter()
                                            .find(|update| &update.update_id == id)
                                            .map(|update| {
                                                driver_text(
                                                    language,
                                                    "driver_install_update_detail",
                                                )
                                                .replace("{title}", &update.update_title)
                                                .replace(
                                                    "{current}",
                                                    if update.current_version.is_empty() {
                                                        driver_text(
                                                            language,
                                                            "driver_unknown_version",
                                                        )
                                                    } else {
                                                        &update.current_version
                                                    },
                                                )
                                                .replace("{available}", &update.available_version)
                                            })
                                            .unwrap_or_else(|| {
                                                driver_text(language, "driver_selected_update")
                                                    .to_owned()
                                            });
                                        ui.label(detail);
                                    }
                                    for name in &request.stale_published_names {
                                        let detail = self
                                            .packages
                                            .iter()
                                            .find(|package| {
                                                package.published_name.eq_ignore_ascii_case(name)
                                            })
                                            .map(|package| {
                                                driver_text(
                                                    language,
                                                    "driver_remove_package_detail",
                                                )
                                                .replace("{provider}", &package.provider)
                                                .replace("{original}", &package.original_name)
                                                .replace("{published}", &package.published_name)
                                                .replace("{version}", &package.version)
                                            })
                                            .unwrap_or_else(|| {
                                                driver_text(
                                                    language,
                                                    "driver_selected_superseded_package",
                                                )
                                                .to_owned()
                                            });
                                        ui.label(detail);
                                    }
                                });
                        }
                        PendingAction::Ignore(_, ignored, title) => {
                            ui.label(title);
                            ui.label(if *ignored {
                                driver_text(language, "driver_confirm_ignore_description")
                            } else {
                                driver_text(language, "driver_confirm_unignore_description")
                            });
                        }
                    }
                    ui.horizontal(|ui| {
                        let label = if matches!(&action, PendingAction::Apply(_)) {
                            "driver_confirm_apply"
                        } else {
                            "driver_confirm"
                        };
                        if ui
                            .add_enabled(
                                !host_busy && !self.busy(),
                                egui::Button::new(driver_text(language, label)),
                            )
                            .clicked()
                        {
                            confirm = true;
                        }
                        if ui.button(driver_text(language, "driver_cancel")).clicked() {
                            cancel = true;
                        }
                    });
                });
            });
            if !open || cancel {
                self.confirmation = None;
            } else if confirm {
                self.confirmation = None;
                match action {
                    PendingAction::Apply(mut request) => {
                        request.confirmed = true;
                        self.start_apply(request);
                    }
                    PendingAction::Ignore(id, ignored, _) => self.start_ignore(id, ignored),
                }
            }
        }

        if let Some(request) = self.export_confirmation.clone() {
            let mut open = true;
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new(driver_text(language, "driver_confirm_export_title"))
                .id(egui::Id::new("unified_kudu_driver_export_confirmation"))
                .open(&mut open)
                .collapsible(false)
                .resizable(true)
                .show(context, |ui| {
                    crate::material_card(ui, theme, |ui| {
                        ui.label(
                            driver_text(language, "driver_confirm_export_summary")
                                .replace("{count}", &request.packages.len().to_string()),
                        );
                        ui.monospace(&request.target_directory);
                        ui.label(driver_text(language, "driver_confirm_export_description"));
                        egui::ScrollArea::vertical()
                            .max_height(220.0)
                            .show(ui, |ui| {
                                for package in &request.packages {
                                    ui.label(format!(
                                        "{} · {} · {} · {}",
                                        package.published_name,
                                        package.provider,
                                        package.original_name,
                                        package.version
                                    ));
                                }
                            });
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    !host_busy && !self.busy(),
                                    egui::Button::new(driver_text(
                                        language,
                                        "driver_confirm_and_export",
                                    )),
                                )
                                .clicked()
                            {
                                confirm = true;
                            }
                            if ui.button(driver_text(language, "driver_cancel")).clicked() {
                                cancel = true;
                            }
                        });
                    });
                });
            if !open || cancel {
                self.export_confirmation = None;
            } else if confirm {
                self.export_confirmation = None;
                let mut confirmed = request;
                confirmed.confirmed = true;
                self.start_export(confirmed);
            }
        }
    }

    fn choose_export_destination(
        &mut self,
        packages: Vec<KuduDriverExportSelection>,
        language: crate::language::Language,
    ) {
        if packages.is_empty() {
            self.export_error =
                Some(driver_text(language, "driver_export_select_first").to_owned());
            return;
        }
        if packages.len() > MAX_KUDU_DRIVER_EXPORT_COUNT {
            self.export_error = Some(driver_text(language, "driver_export_limit_error").to_owned());
            return;
        }
        if let Some(target_directory) = rfd::FileDialog::new().pick_folder() {
            self.export_error = None;
            self.export_confirmation = Some(KuduDriverExportRequest {
                confirmed: false,
                target_directory: target_directory.to_string_lossy().into_owned(),
                output_directory: None,
                packages,
            });
        }
    }

    fn start_local_scan(&mut self) {
        if self.busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Scanning);
        self.progress = None;
        self.error = None;
        self.rollback_error = self.backup_root_error.clone();
        self.scan_result = None;
        self.packages.clear();
        self.rollback_backups.clear();
        thread::spawn(move || {
            let progress_sender = sender.clone();
            let progress = move |progress| {
                let _ = progress_sender.send(WorkerMessage::Progress(progress));
            };
            let packages = provider.scan_packages(&progress);
            let backups = provider.list_rollback_backups();
            let _ = sender.send(WorkerMessage::LocalScanFinished(packages, backups));
        });
    }

    fn start_full_scan(&mut self) {
        if self.busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Scanning);
        self.progress = None;
        self.error = None;
        self.update_error = None;
        self.rollback_error = self.backup_root_error.clone();
        self.notice = None;
        self.scan_result = None;
        self.update_scan_result = None;
        self.packages.clear();
        self.updates.clear();
        self.ignored_updates.clear();
        self.updates_disabled = false;
        thread::spawn(move || {
            let progress_sender = sender.clone();
            let progress = move |progress| {
                let _ = progress_sender.send(WorkerMessage::Progress(progress));
            };
            let packages = provider.scan_packages(&progress);
            let updates = provider.scan_updates(&progress);
            let backups = provider.list_rollback_backups();
            let _ = sender.send(WorkerMessage::ScanFinished(packages, updates, backups));
        });
    }

    fn start_apply(&mut self, request: KuduDriverApplyRequest) {
        if self.busy() || !request.confirmed {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Applying);
        self.action_result = None;
        self.action_error = None;
        self.notice = None;
        self.progress = None;
        thread::spawn(move || {
            let progress_sender = sender.clone();
            let progress = move |progress| {
                let _ = progress_sender.send(WorkerMessage::Progress(progress));
            };
            let result = provider.apply(&request, &progress);
            let _ = sender.send(WorkerMessage::ApplyFinished(result));
        });
    }

    fn start_restore(&mut self, path: String) {
        if self.busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Restoring);
        self.action_result = None;
        self.action_error = None;
        self.notice = None;
        self.progress = None;
        thread::spawn(move || {
            let progress_sender = sender.clone();
            let progress = move |progress| {
                let _ = progress_sender.send(WorkerMessage::Progress(progress));
            };
            let request = KuduDriverRestoreRequest {
                confirmed: true,
                exported_inf_path: path.clone(),
            };
            let result = provider.restore_exported_driver(&request, &progress);
            let _ = sender.send(WorkerMessage::RestoreFinished(path, result));
        });
    }

    fn start_ignore(&mut self, id: String, ignored: bool) {
        if self.busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Ignoring);
        self.progress = None;
        self.update_error = None;
        self.notice = None;
        thread::spawn(move || {
            let result = provider.set_update_ignored(&id, ignored);
            let _ = sender.send(WorkerMessage::IgnoreFinished(id, ignored, result));
        });
    }

    fn start_export(&mut self, request: KuduDriverExportRequest) {
        if self.busy() || !request.confirmed {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let cancellation = Arc::new(AtomicBool::new(false));
        let worker_cancellation = Arc::clone(&cancellation);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Exporting);
        self.export_cancellation = Some(cancellation);
        self.export_result = None;
        self.export_error = None;
        self.notice = None;
        self.progress = None;
        thread::spawn(move || {
            let progress_sender = sender.clone();
            let progress = move |progress| {
                let _ = progress_sender.send(WorkerMessage::Progress(progress));
            };
            let is_cancelled = || worker_cancellation.load(Ordering::Acquire);
            let result = provider.export_packages(&request, &progress, &is_cancelled);
            let _ = sender.send(WorkerMessage::ExportFinished(result));
        });
    }
}

fn export_selection(package: &KuduDriverPackage) -> KuduDriverExportSelection {
    KuduDriverExportSelection {
        published_name: package.published_name.clone(),
        original_name: package.original_name.clone(),
        provider: package.provider.clone(),
        class_name: package.class_name.clone(),
        version: package.version.clone(),
    }
}

fn export_summary(language: crate::language::Language, result: &KuduDriverExportResult) -> String {
    let exported = result
        .items
        .iter()
        .filter(|item| item.status == KuduDriverExportItemStatus::Exported)
        .count();
    let failed = result
        .items
        .iter()
        .filter(|item| item.status == KuduDriverExportItemStatus::Failed)
        .count();
    let skipped = result
        .items
        .iter()
        .filter(|item| item.status == KuduDriverExportItemStatus::SkippedChanged)
        .count();
    let pending = result
        .items
        .iter()
        .filter(|item| item.status == KuduDriverExportItemStatus::NotAttempted)
        .count();
    driver_text(language, "driver_export_result_summary")
        .replace("{exported}", &exported.to_string())
        .replace("{failed}", &failed.to_string())
        .replace("{skipped}", &skipped.to_string())
        .replace("{pending}", &pending.to_string())
        .replace(
            "{cancelled}",
            if result.cancelled {
                driver_text(language, "driver_cancelled_suffix")
            } else {
                ""
            },
        )
        .replace(
            "{destination}",
            if result.output_directory.is_empty() {
                driver_text(language, "driver_no_destination_suffix")
            } else {
                ""
            },
        )
}

fn driver_text(language: crate::language::Language, key: &str) -> &'static str {
    crate::language::text(language, key)
}

fn has_pending_update_result(result: &KuduDriverActionResult) -> bool {
    result
        .errors
        .iter()
        .any(|error| error.item == "Windows Update 结果待定")
}

fn binding_label(
    language: crate::language::Language,
    state: KuduDriverBindingState,
) -> &'static str {
    match state {
        KuduDriverBindingState::BoundToDeviceRecord => {
            driver_text(language, "driver_bound_to_device")
        }
        KuduDriverBindingState::NoDeviceRecord => driver_text(language, "driver_no_device_record"),
        KuduDriverBindingState::Unknown => driver_text(language, "driver_unknown"),
    }
}

fn binding_filter_label(language: crate::language::Language, value: &str) -> &'static str {
    match value {
        "bound" => driver_text(language, "driver_bound_to_device"),
        "unbound" => driver_text(language, "driver_no_device_record"),
        "unknown" => driver_text(language, "driver_unknown"),
        _ => driver_text(language, "driver_all_binding_states"),
    }
}

fn age_filter_label(language: crate::language::Language, value: &str) -> &'static str {
    match value {
        "candidate" => driver_text(language, "driver_superseded_candidates"),
        "other" => driver_text(language, "driver_other_packages"),
        _ => driver_text(language, "driver_all_version_states"),
    }
}

fn sort_label(language: crate::language::Language, sort: InventorySort) -> &'static str {
    match sort {
        InventorySort::PublishedName => driver_text(language, "driver_column_published_inf"),
        InventorySort::Provider => driver_text(language, "driver_column_provider"),
        InventorySort::ClassName => driver_text(language, "driver_column_device_class"),
        InventorySort::Version => driver_text(language, "driver_column_version"),
        InventorySort::Size => driver_text(language, "driver_column_package_size"),
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1_073_741_824 {
        format!("{:.1} GiB", bytes as f64 / 1_073_741_824.0)
    } else if bytes >= 1_048_576 {
        format!("{:.1} MiB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn compare_inventory_versions(left: &str, right: &str) -> std::cmp::Ordering {
    fn numeric_parts(value: &str) -> Option<Vec<u64>> {
        value
            .split('.')
            .map(|part| {
                (!part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
                    .then(|| part.parse::<u64>().ok())
                    .flatten()
            })
            .collect()
    }

    match (numeric_parts(left), numeric_parts(right)) {
        (Some(left_parts), Some(right_parts)) => {
            for index in 0..left_parts.len().max(right_parts.len()) {
                match left_parts
                    .get(index)
                    .copied()
                    .unwrap_or(0)
                    .cmp(&right_parts.get(index).copied().unwrap_or(0))
                {
                    std::cmp::Ordering::Equal => {}
                    order => return order,
                }
            }
            std::cmp::Ordering::Equal
        }
        _ => left.to_ascii_lowercase().cmp(&right.to_ascii_lowercase()),
    }
}
