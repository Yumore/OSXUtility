use app_core::cancellation::CancellationToken;
use app_core::kudu_app_space::{build_app_space_entries, KuduAppSpaceEntry};
use app_core::kudu_history::{CleanupReceipt, KuduHistoryProvider};
use app_core::kudu_system_cleaner::{
    managed_cleanup_authorized, validate_system_clean_scan, KuduSystemCleanExecutionResult,
    KuduSystemCleanProgress, KuduSystemCleanScanResult, KuduSystemCleanerProvider,
    KuduSystemManagedCleanupAction, KuduSystemManagedCleanupOutcome,
    KuduSystemManagedCleanupProvider, KuduSystemManagedCleanupTarget,
    KUDU_SYSTEM_CLEANER_DELETE_CONFIRMATION,
};
use app_material::ThemeMode;
use eframe::egui::{self, RichText};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::SystemTime;

#[path = "app_space/sort_order.rs"]
mod sort_order;
use sort_order::SortOrder;

pub(super) struct AppSpacePanel {
    provider: Arc<app_platform_windows::WindowsKuduSystemCleaner>,
    history_provider: Arc<app_platform_windows::WindowsKuduHistory>,
    managed_provider: Arc<app_integration::WindowsKuduSystemManagedCleanup>,
    scan: Option<KuduSystemCleanScanResult>,
    scan_receiver: Option<Receiver<Result<KuduSystemCleanScanResult, String>>>,
    progress_receiver: Option<Receiver<KuduSystemCleanProgress>>,
    cancellation: CancellationToken,
    progress: Option<KuduSystemCleanProgress>,
    execute_receiver: Option<
        Receiver<
            Result<
                (
                    KuduSystemCleanExecutionResult,
                    Result<CleanupReceipt, String>,
                ),
                String,
            >,
        >,
    >,
    managed_receiver: Option<Receiver<Result<KuduSystemManagedCleanupOutcome, String>>>,
    managed_cancellation: CancellationToken,
    managed_running: Option<KuduSystemManagedCleanupAction>,
    managed_confirmed: HashSet<String>,
    managed_confirmation: HashMap<String, String>,
    managed_outcome: Option<KuduSystemManagedCleanupOutcome>,
    managed_error: Option<String>,
    search: String,
    sort: SortOrder,
    selected_entry: String,
    confirmed: bool,
    close_browsers: bool,
    error: Option<String>,
    result: Option<KuduSystemCleanExecutionResult>,
    receipt_notice: Option<Result<String, String>>,
    receipts_changed: bool,
    history_events: Vec<(String, String, String)>,
}

impl Default for AppSpacePanel {
    fn default() -> Self {
        Self {
            provider: Arc::new(app_platform_windows::WindowsKuduSystemCleaner::default()),
            history_provider: Arc::new(app_platform_windows::WindowsKuduHistory::default()),
            managed_provider: Arc::new(app_integration::WindowsKuduSystemManagedCleanup),
            scan: None,
            scan_receiver: None,
            progress_receiver: None,
            cancellation: CancellationToken::default(),
            progress: None,
            execute_receiver: None,
            managed_receiver: None,
            managed_cancellation: CancellationToken::default(),
            managed_running: None,
            managed_confirmed: HashSet::new(),
            managed_confirmation: HashMap::new(),
            managed_outcome: None,
            managed_error: None,
            search: String::new(),
            sort: SortOrder::default(),
            selected_entry: String::new(),
            confirmed: false,
            close_browsers: false,
            error: None,
            result: None,
            receipt_notice: None,
            receipts_changed: false,
            history_events: Vec::new(),
        }
    }
}

impl AppSpacePanel {
    pub(super) fn cleaner_provider(&self) -> Arc<app_platform_windows::WindowsKuduSystemCleaner> {
        Arc::clone(&self.provider)
    }

    pub(super) fn history_provider(&self) -> Arc<app_platform_windows::WindowsKuduHistory> {
        Arc::clone(&self.history_provider)
    }

    pub(super) fn apply_retry_result(
        &mut self,
        execution: KuduSystemCleanExecutionResult,
        receipt: Result<CleanupReceipt, String>,
    ) {
        self.remove_recycled_items(&execution.recycled_ids);
        self.receipt_notice = Some(
            receipt
                .map(|receipt| format!("Retry receipt saved: {}", receipt.id))
                .map_err(|error| {
                    format!("Retry completed, but its receipt could not be saved: {error}")
                }),
        );
        if self.receipt_notice.as_ref().is_some_and(Result::is_ok) {
            self.receipts_changed = true;
        }
        self.result = Some(execution);
    }

    pub(super) fn busy(&self) -> bool {
        self.scan_receiver.is_some()
            || self.execute_receiver.is_some()
            || self.managed_receiver.is_some()
    }

    pub(super) fn take_history_event(&mut self) -> Option<(String, String, String)> {
        if self.history_events.is_empty() {
            None
        } else {
            Some(self.history_events.remove(0))
        }
    }

    pub(super) fn take_receipts_changed(&mut self) -> bool {
        std::mem::take(&mut self.receipts_changed)
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        other_cleanup_busy: bool,
    ) -> Option<String> {
        self.poll(ui.ctx());
        ui.label("Review installed apps and cache candidates. Selected items are rechecked before they are moved to the Recycle Bin.");
        ui.horizontal(|ui| {
            let scan_label = if self.scan.is_some() {
                "Rescan apps and caches"
            } else {
                "Scan apps and caches"
            };
            if ui
                .add_enabled(
                    !self.busy() && !other_cleanup_busy,
                    egui::Button::new(scan_label),
                )
                .clicked()
            {
                self.start_scan();
            }
            if ui
                .add_enabled(
                    self.scan_receiver.is_some(),
                    egui::Button::new("Cancel scan"),
                )
                .clicked()
            {
                self.cancellation.cancel();
            }
        });

        if let Some(progress) = &self.progress {
            crate::loading(
                ui,
                &format!(
                    "Scanning {} of {} · {} items · {}",
                    progress.completed_targets,
                    progress.total_targets,
                    progress.items_found,
                    format_bytes(progress.bytes_found)
                ),
            );
            if !progress.current_path.is_empty() {
                ui.small(&progress.current_path);
            }
        } else if self.scan_receiver.is_some() {
            crate::loading(ui, "Scanning application and system caches...");
        }
        if self.execute_receiver.is_some() {
            crate::loading(
                ui,
                "Rechecking selected items and moving them to the Recycle Bin...",
            );
        }
        if let Some(error) = &self.managed_error {
            ui.colored_label(app_material::error(), error);
        }
        if self.managed_receiver.is_some() {
            ui.horizontal(|ui| {
                crate::loading(ui, "Running Windows maintenance operation...");
                if ui.button("Cancel operation").clicked() {
                    self.managed_cancellation.cancel();
                }
            });
        }
        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }

        let mut open_uninstaller = None;
        if self.scan.is_some() {
            let (duration_ms, target_count, item_count, bytes, skipped, unsupported) = {
                let scan = self.scan.as_ref().expect("scan presence checked");
                (
                    scan.duration_ms,
                    scan.targets.len(),
                    scan.targets
                        .iter()
                        .map(|target| target.items.len())
                        .sum::<usize>(),
                    scan.targets.iter().fold(0_u64, |total, target| {
                        total.saturating_add(target.total_size_bytes)
                    }),
                    scan.skipped_for_elevation.clone(),
                    scan.unsupported_targets.clone(),
                )
            };
            ui.label(format!(
                "Scanned {} ms · {} cache targets · {} items · {}",
                duration_ms,
                target_count,
                item_count,
                format_bytes(bytes)
            ));
            if !skipped.is_empty() {
                ui.colored_label(
                    app_material::warning(),
                    format!(
                        "{} targets require administrator access: {}",
                        skipped.len(),
                        skipped.join(", ")
                    ),
                );
            }
            if !unsupported.is_empty() {
                ui.colored_label(
                    app_material::warning(),
                    format!("Unsupported cleanup rules: {}", unsupported.join(", ")),
                );
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!self.busy(), egui::Button::new("Select all candidates"))
                    .clicked()
                {
                    for item in self
                        .scan
                        .iter_mut()
                        .flat_map(|scan| scan.targets.iter_mut())
                        .flat_map(|target| &mut target.items)
                    {
                        item.selected = true;
                    }
                    self.confirmed = false;
                }
                if ui
                    .add_enabled(!self.busy(), egui::Button::new("Clear selection"))
                    .clicked()
                {
                    for item in self
                        .scan
                        .iter_mut()
                        .flat_map(|scan| scan.targets.iter_mut())
                        .flat_map(|target| &mut target.items)
                    {
                        item.selected = false;
                    }
                    self.confirmed = false;
                }
            });
            open_uninstaller = self.show_app_entries(ui, theme);
            self.show_target_review(ui);
            self.show_managed_actions(ui, theme, other_cleanup_busy);
            let selected_count = self
                .scan
                .as_ref()
                .into_iter()
                .flat_map(|scan| &scan.targets)
                .flat_map(|target| &target.items)
                .filter(|item| item.selected)
                .count();
            ui.label(format!("Selected {selected_count} items"));
            if selected_count > 0 {
                ui.add_enabled_ui(!self.busy(), |ui| {
                    ui.checkbox(
                        &mut self.close_browsers,
                        "Force close known browser processes first (unsaved work may be lost)",
                    );
                    ui.checkbox(
                        &mut self.confirmed,
                        "I reviewed the candidates and confirm moving the selected items to the Recycle Bin",
                    );
                });
                if ui
                    .add_enabled(
                        self.confirmed && !self.busy() && !other_cleanup_busy,
                        egui::Button::new("Move selected items to Recycle Bin"),
                    )
                    .clicked()
                {
                    self.start_recycle();
                }
            }
        } else if self.scan_receiver.is_none() {
            ui.label("Scan to list installed software and cache candidates. Review each candidate before recycling it.");
        }

        if let Some(result) = &self.result {
            ui.separator();
            ui.label(format!(
                "Moved {} items to the Recycle Bin · recovered about {}",
                result.recycled_ids.len(),
                format_bytes(result.bytes_recovered)
            ));
            for (process, error) in &result.browser_process_termination_failures {
                ui.colored_label(
                    app_material::warning(),
                    format!("Could not close {process}: {error}"),
                );
            }
            if !result.browser_processes_terminated.is_empty() {
                ui.label(format!(
                    "Closed browser processes: {}",
                    result.browser_processes_terminated.join(", ")
                ));
            }
            for (id, error) in &result.failed {
                ui.colored_label(app_material::error(), format!("{id}: {error}"));
            }
        }
        if let Some(notice) = &self.receipt_notice {
            match notice {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(message) => {
                    ui.colored_label(app_material::warning(), message);
                }
            }
        }
        if let Some(outcome) = &self.managed_outcome {
            ui.separator();
            let color = if outcome.success {
                app_material::success()
            } else {
                app_material::error()
            };
            ui.colored_label(color, &outcome.summary);
            ui.label(format!(
                "Exit code {:?} · {} ms",
                outcome.exit_code, outcome.elapsed_milliseconds
            ));
            if !outcome.output.trim().is_empty() {
                egui::CollapsingHeader::new("View maintenance command output").show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(180.0)
                        .show(ui, |ui| ui.monospace(&outcome.output));
                });
            }
        }
        open_uninstaller
    }

    fn show_managed_actions(&mut self, ui: &mut egui::Ui, theme: ThemeMode, other_busy: bool) {
        let targets = self
            .scan
            .as_ref()
            .map(|scan| scan.managed_actions.clone())
            .unwrap_or_default();
        if targets.is_empty() {
            return;
        }
        ui.separator();
        ui.heading("Native maintenance operations");
        let busy = self.busy();
        let managed_confirmed = &mut self.managed_confirmed;
        let managed_confirmation = &mut self.managed_confirmation;
        let mut run_target = None;
        for target in targets {
            let key = managed_target_key(&target);
            let confirmation = managed_confirmation.entry(key.clone()).or_default();
            let mut checked = managed_confirmed.contains(&key);
            crate::material_card(ui, theme, |ui| {
                ui.strong(&target.subcategory);
                ui.label(target.action.impact());
                if ui
                    .checkbox(
                        &mut checked,
                        "I reviewed the impact and confirm this operation",
                    )
                    .changed()
                {
                    if checked {
                        managed_confirmed.insert(key.clone());
                    } else {
                        managed_confirmed.remove(&key);
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("Enter {}", target.action.confirmation_phrase()));
                    ui.add(egui::TextEdit::singleline(confirmation).desired_width(280.0));
                });
                let authorized = managed_cleanup_authorized(target.action, checked, confirmation);
                if ui
                    .add_enabled(
                        authorized && !busy && !other_busy,
                        egui::Button::new(format!("Run {}", target.subcategory)),
                    )
                    .clicked()
                {
                    run_target = Some(target.clone());
                }
            });
        }
        if let Some(target) = run_target {
            self.start_managed_cleanup(target);
        }
    }

    fn show_app_entries(&mut self, ui: &mut egui::Ui, theme: ThemeMode) -> Option<String> {
        let busy = self.busy();
        let search = &mut self.search;
        let sort = &mut self.sort;
        let selected_entry = &mut self.selected_entry;
        let confirmed = &mut self.confirmed;
        let Some(scan) = &mut self.scan else {
            return None;
        };
        if !scan.app_space_inventory_available {
            ui.colored_label(
                app_material::warning(),
                "The installed software inventory is unavailable; showing cache owners inferred from cleanup rules.",
            );
        } else if scan.app_space_inventory_scan_error_count > 0
            || scan.app_space_inventory_omitted_count > 0
        {
            ui.label(format!(
                "Software inventory is partial: {} entries could not be read; {} were omitted at the safety limit.",
                scan.app_space_inventory_scan_error_count,
                scan.app_space_inventory_omitted_count
            ));
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(search)
                    .hint_text("Search apps or cache names")
                    .desired_width(260.0),
            );
            egui::ComboBox::from_id_salt("unified_app_space_sort")
                .selected_text(match *sort {
                    SortOrder::CacheSize => "Cache size",
                    SortOrder::InstalledSize => "Installed size",
                    SortOrder::Name => "Name",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(sort, SortOrder::CacheSize, "Cache size");
                    ui.selectable_value(sort, SortOrder::InstalledSize, "Installed size");
                    ui.selectable_value(sort, SortOrder::Name, "Name");
                });
        });
        let mut entries = build_app_space_entries(&scan.app_space_inventory, &scan.targets);
        if !search.trim().is_empty() {
            let needle = search.trim().to_lowercase();
            entries.retain(|entry| {
                entry.name.to_lowercase().contains(&needle)
                    || entry.publisher.to_lowercase().contains(&needle)
            });
        }
        match *sort {
            SortOrder::CacheSize => entries.sort_by_key(|entry| {
                (
                    std::cmp::Reverse(entry.cache_bytes),
                    entry.name.to_lowercase(),
                )
            }),
            SortOrder::InstalledSize => entries.sort_by_key(|entry| {
                (
                    entry.installed_size_bytes.is_none(),
                    std::cmp::Reverse(entry.installed_size_bytes.unwrap_or_default()),
                    entry.name.to_lowercase(),
                )
            }),
            SortOrder::Name => entries.sort_by_key(|entry| entry.name.to_lowercase()),
        }
        if entries.is_empty() {
            ui.label(if search.trim().is_empty() {
                "No application cache candidates were found."
            } else {
                "No matching app or cache."
            });
            return None;
        }
        if !entries
            .iter()
            .any(|entry| entry_key(entry) == *selected_entry)
        {
            *selected_entry = entries.first().map(entry_key).unwrap_or_default();
        }
        egui::ScrollArea::vertical()
            .max_height(220.0)
            .show(ui, |ui| {
                for entry in &entries {
                    let all_selected = !entry.target_indices.is_empty()
                        && entry.target_indices.iter().all(|&index| {
                            scan.targets[index].items.iter().all(|item| item.selected)
                        });
                    let selected_count = entry
                        .target_indices
                        .iter()
                        .flat_map(|&index| &scan.targets[index].items)
                        .filter(|item| item.selected)
                        .count();
                    crate::material_card(ui, theme, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let mut selected = all_selected;
                            if ui
                                .add_enabled(
                                    !entry.target_indices.is_empty() && !busy,
                                    egui::Checkbox::new(&mut selected, ""),
                                )
                                .changed()
                            {
                                for &index in &entry.target_indices {
                                    for item in &mut scan.targets[index].items {
                                        item.selected = selected;
                                    }
                                }
                                *confirmed = false;
                            }
                            if ui
                                .selectable_label(
                                    *selected_entry == entry_key(entry),
                                    RichText::new(&entry.name).strong(),
                                )
                                .clicked()
                            {
                                *selected_entry = entry_key(entry);
                            }
                            if !entry.publisher.is_empty() {
                                ui.label(&entry.publisher);
                            } else if entry.installed_program {
                                ui.label("Installed");
                            } else {
                                ui.label("Cache rule");
                            }
                            ui.label(format!(
                                "Installed {} · cache {} · {} items · {} selected",
                                entry
                                    .installed_size_bytes
                                    .map(format_bytes)
                                    .unwrap_or_else(|| "unknown".to_owned()),
                                format_bytes(entry.cache_bytes),
                                entry.item_count,
                                selected_count
                            ));
                        });
                    });
                }
            });

        let selected = entries
            .iter()
            .find(|entry| entry_key(entry) == *selected_entry)?;
        let mut open_uninstaller = false;
        crate::material_card(ui, theme, |ui| {
            ui.strong(&selected.name);
            if !selected.publisher.is_empty() {
                ui.label(&selected.publisher);
            } else if !selected.installed_program {
                ui.label("Cache rule owner; no unique installed software entry matched.");
            }
            ui.horizontal(|ui| {
                ui.label(format!(
                    "Installed size: {}",
                    selected
                        .installed_size_bytes
                        .map(format_bytes)
                        .unwrap_or_else(|| "Not reported".to_owned())
                ));
                ui.label(format!(
                    "Cache: {} · {} items",
                    format_bytes(selected.cache_bytes),
                    selected.item_count
                ));
            });
            if selected.installed_program {
                open_uninstaller = ui.button("Open software uninstaller").clicked();
            }
        });
        if open_uninstaller {
            Some(selected.name.clone())
        } else {
            None
        }
    }

    fn show_target_review(&mut self, ui: &mut egui::Ui) {
        let busy = self.busy();
        let confirmed = &mut self.confirmed;
        let Some(scan) = &mut self.scan else {
            return;
        };
        egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            for target in &mut scan.targets {
                let optional = if target.optional_cache_reset {
                    " · optional cache reset"
                } else {
                    ""
                };
                egui::CollapsingHeader::new(format!(
                    "{}{} · {} items · {}",
                    target.subcategory,
                    optional,
                    target.items.len(),
                    format_bytes(target.total_size_bytes)
                ))
                .show(ui, |ui| {
                    if target.optional_cache_reset {
                        ui.label("This cache is unselected by default. Clearing it may slow the next application or game launch.");
                    }
                    for item in target.items.iter_mut().take(300) {
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(!busy, egui::Checkbox::new(&mut item.selected, ""))
                                .changed()
                            {
                                *confirmed = false;
                            }
                            ui.label(format!("{} · {}", item.path, format_bytes(item.size_bytes)));
                        });
                    }
                    if target.items.len() > 300 {
                        ui.label(format!("Showing first 300; {} more items are included in selection.", target.items.len() - 300));
                    }
                });
            }
        });
    }

    fn start_scan(&mut self) {
        if self.busy() {
            return;
        }
        self.scan = None;
        self.error = None;
        self.result = None;
        self.progress = None;
        self.confirmed = false;
        self.managed_outcome = None;
        self.managed_error = None;
        self.close_browsers =
            app_platform_windows::load_kudu_close_browsers_before_clean().unwrap_or(false);
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let provider = Arc::clone(&self.provider);
        let managed_provider = Arc::clone(&self.managed_provider);
        let (sender, receiver) = mpsc::channel();
        let (progress_sender, progress_receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let mut result = provider.scan(&worker_cancellation, &|progress| {
                let _ = progress_sender.send(progress);
            });
            if let Ok(scan) = result.as_mut() {
                if !worker_cancellation.is_cancelled() {
                    scan.managed_actions
                        .extend(managed_provider.discover_app_actions(&worker_cancellation));
                }
            }
            let _ = sender.send(result);
        });
        self.cancellation = cancellation;
        self.scan_receiver = Some(receiver);
        self.progress_receiver = Some(progress_receiver);
    }

    fn start_recycle(&mut self) {
        let Some(scan) = self.scan.as_ref() else {
            return;
        };
        let ids = scan
            .targets
            .iter()
            .flat_map(|target| target.items.iter())
            .filter(|item| item.selected)
            .map(|item| item.id.clone())
            .collect::<Vec<_>>();
        if ids.is_empty() || !self.confirmed {
            return;
        }
        let scan_id = scan.scan_id.clone();
        let selected_items = scan
            .targets
            .iter()
            .flat_map(|target| target.items.iter())
            .filter(|item| item.selected)
            .cloned()
            .collect::<Vec<_>>();
        let found = scan.targets.iter().map(|target| target.items.len()).sum();
        let started_at = SystemTime::now();
        let provider = Arc::clone(&self.provider);
        let history_provider = Arc::clone(&self.history_provider);
        let close_browsers = self.close_browsers;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = provider
                .recycle_selected(
                    &scan_id,
                    &ids,
                    KUDU_SYSTEM_CLEANER_DELETE_CONFIRMATION,
                    close_browsers,
                )
                .map(|execution| {
                    let failed_ids = execution
                        .failed
                        .iter()
                        .map(|(id, _)| id.clone())
                        .collect::<Vec<_>>();
                    let receipt = app_core::kudu_cleanup_receipt::new_cleanup_receipt(
                        &selected_items,
                        &execution,
                        found,
                        None,
                        started_at,
                    );
                    let saved = history_provider.record_cleanup_receipt(receipt);
                    if let Ok(receipt) = &saved {
                        provider.cache_failed_cleanup_receipt(&receipt.id, &scan_id, &failed_ids);
                    }
                    (execution, saved)
                });
            let _ = sender.send(result);
        });
        self.execute_receiver = Some(receiver);
        self.confirmed = false;
        self.result = None;
        self.error = None;
        self.receipt_notice = None;
    }

    fn start_managed_cleanup(&mut self, target: KuduSystemManagedCleanupTarget) {
        if self.busy() {
            return;
        }
        let key = managed_target_key(&target);
        let confirmed = self.managed_confirmed.contains(&key);
        let confirmation = self
            .managed_confirmation
            .get(&key)
            .map(String::as_str)
            .unwrap_or_default()
            .to_owned();
        if !managed_cleanup_authorized(target.action, confirmed, &confirmation) {
            return;
        }
        let provider = Arc::clone(&self.managed_provider);
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        let action = target.action;
        std::thread::spawn(move || {
            let result = provider.execute(&target, true, &confirmation, &worker_cancellation);
            let _ = sender.send(result);
        });
        self.managed_cancellation = cancellation;
        self.managed_running = Some(action);
        self.managed_receiver = Some(receiver);
        self.managed_confirmed.remove(&key);
        self.managed_confirmation.insert(key, String::new());
        self.managed_outcome = None;
        self.managed_error = None;
    }

    fn poll(&mut self, context: &egui::Context) {
        self.poll_scan();
        self.poll_recycle();
        self.poll_managed_cleanup();
        if self.busy() {
            context.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    fn poll_scan(&mut self) {
        if let Some(receiver) = self.progress_receiver.as_ref() {
            for progress in receiver.try_iter() {
                self.progress = Some(progress);
            }
        }
        let scanned = self.scan_receiver.as_ref().map(Receiver::try_recv);
        match scanned {
            Some(Ok(Ok(scan))) => {
                self.scan_receiver = None;
                self.progress_receiver = None;
                self.progress = None;
                match validate_system_clean_scan(&scan) {
                    Ok(()) => self.scan = Some(scan),
                    Err(error) => self.error = Some(error),
                }
            }
            Some(Ok(Err(error))) => {
                self.scan_receiver = None;
                self.progress_receiver = None;
                self.progress = None;
                self.error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.scan_receiver = None;
                self.progress_receiver = None;
                self.progress = None;
                self.error = Some("The application cache scan stopped unexpectedly.".to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
    }

    fn poll_recycle(&mut self) {
        let recycled = self.execute_receiver.as_ref().map(Receiver::try_recv);
        match recycled {
            Some(Ok(Ok((result, receipt)))) => {
                self.execute_receiver = None;
                self.remove_recycled_items(&result.recycled_ids);
                self.history_events.push((
                    "Kudu Application Cache Cleanup".to_owned(),
                    "Windows".to_owned(),
                    format!(
                        "Moved {} of {} selected items to the Recycle Bin; recovered about {} bytes; {} items failed.",
                        result.recycled_ids.len(),
                        result.recycled_ids.len() + result.failed.len(),
                        result.bytes_recovered,
                        result.failed.len()
                    ),
                ));
                self.result = Some(result);
                self.receipt_notice = Some(match receipt {
                    Ok(receipt) => {
                        self.receipts_changed = true;
                        Ok(format!("Cleanup receipt saved: {}", receipt.id))
                    }
                    Err(error) => Err(format!(
                        "Cleanup completed, but its receipt could not be saved: {error}"
                    )),
                });
            }
            Some(Ok(Err(error))) => {
                self.execute_receiver = None;
                self.history_events.push((
                    "Kudu Application Cache Cleanup".to_owned(),
                    "Windows".to_owned(),
                    error.clone(),
                ));
                self.error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.execute_receiver = None;
                let error = "The cache cleanup stopped unexpectedly.".to_owned();
                self.history_events.push((
                    "Kudu Application Cache Cleanup".to_owned(),
                    "Windows".to_owned(),
                    error.clone(),
                ));
                self.error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
    }

    fn remove_recycled_items(&mut self, recycled_ids: &[String]) {
        if let Some(scan) = self.scan.as_mut() {
            for target in &mut scan.targets {
                target.items.retain(|item| !recycled_ids.contains(&item.id));
                target.total_size_bytes = target
                    .items
                    .iter()
                    .fold(0_u64, |total, item| total.saturating_add(item.size_bytes));
            }
            scan.targets.retain(|target| !target.items.is_empty());
        }
    }

    fn poll_managed_cleanup(&mut self) {
        let managed = self
            .managed_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match managed {
            Some(Ok(Ok(outcome))) => {
                self.managed_receiver = None;
                self.managed_running = None;
                self.history_events.push((
                    outcome
                        .action
                        .map(KuduSystemManagedCleanupAction::label)
                        .unwrap_or("Kudu System Cleanup")
                        .to_owned(),
                    "Windows".to_owned(),
                    outcome.summary.clone(),
                ));
                self.managed_outcome = Some(outcome);
                self.managed_error = None;
            }
            Some(Ok(Err(error))) => {
                let action = self
                    .managed_running
                    .take()
                    .map(KuduSystemManagedCleanupAction::label)
                    .unwrap_or("Kudu System Cleanup")
                    .to_owned();
                self.managed_receiver = None;
                self.history_events
                    .push((action, "Windows".to_owned(), error.clone()));
                self.managed_error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                let action = self
                    .managed_running
                    .take()
                    .map(KuduSystemManagedCleanupAction::label)
                    .unwrap_or("Kudu System Cleanup")
                    .to_owned();
                self.managed_receiver = None;
                let error = "The Windows maintenance operation stopped unexpectedly.".to_owned();
                self.history_events
                    .push((action, "Windows".to_owned(), error.clone()));
                self.managed_error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
    }
}

fn managed_target_key(target: &KuduSystemManagedCleanupTarget) -> String {
    format!(
        "{:?}\u{1f}{}\u{1f}{:?}",
        target.action, target.subcategory, target.identity
    )
}

fn entry_key(entry: &KuduAppSpaceEntry) -> String {
    format!(
        "{}\u{1f}{}",
        entry.name.to_lowercase(),
        entry.publisher.to_lowercase()
    )
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}
