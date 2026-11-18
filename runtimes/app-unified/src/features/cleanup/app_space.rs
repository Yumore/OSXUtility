use crate::activity_task_handle::ActivityTaskHandle;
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

const PRIVACY_TARGET_PAGE_SIZE: usize = 300;

pub(super) struct AppSpacePanel {
    activity_tasks: ActivityTaskHandle,
    provider: Arc<app_platform_windows::WindowsKuduSystemCleaner>,
    history_provider: Arc<app_platform_windows::WindowsKuduHistory>,
    managed_provider: Arc<app_integration::WindowsKuduSystemManagedCleanup>,
    scan: Option<KuduSystemCleanScanResult>,
    scan_receiver: Option<Receiver<Result<KuduSystemCleanScanResult, String>>>,
    progress_receiver: Option<Receiver<KuduSystemCleanProgress>>,
    scan_activity: Option<crate::activity_task_reporter::ActivityTaskReporter>,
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
    execute_activity: Option<crate::activity_task_reporter::ActivityTaskReporter>,
    managed_receiver: Option<Receiver<Result<KuduSystemManagedCleanupOutcome, String>>>,
    managed_activity: Option<crate::activity_task_reporter::ActivityTaskReporter>,
    managed_cancellation: CancellationToken,
    managed_running: Option<KuduSystemManagedCleanupAction>,
    managed_confirmed: HashSet<String>,
    managed_confirmation: HashMap<String, String>,
    target_review_pages: HashMap<String, usize>,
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

impl AppSpacePanel {
    pub(super) fn new(activity_tasks: ActivityTaskHandle) -> Self {
        Self {
            activity_tasks,
            provider: Arc::new(app_platform_windows::WindowsKuduSystemCleaner::default()),
            history_provider: Arc::new(app_platform_windows::WindowsKuduHistory::default()),
            managed_provider: Arc::new(app_integration::WindowsKuduSystemManagedCleanup),
            scan: None,
            scan_receiver: None,
            progress_receiver: None,
            scan_activity: None,
            cancellation: CancellationToken::default(),
            progress: None,
            execute_receiver: None,
            execute_activity: None,
            managed_receiver: None,
            managed_activity: None,
            managed_cancellation: CancellationToken::default(),
            managed_running: None,
            managed_confirmed: HashSet::new(),
            managed_confirmation: HashMap::new(),
            target_review_pages: HashMap::new(),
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

    pub(super) fn cleaner_provider(&self) -> Arc<app_platform_windows::WindowsKuduSystemCleaner> {
        Arc::clone(&self.provider)
    }

    pub(super) fn history_provider(&self) -> Arc<app_platform_windows::WindowsKuduHistory> {
        Arc::clone(&self.history_provider)
    }

    pub(super) fn apply_retry_result(
        &mut self,
        language: crate::language::Language,
        execution: KuduSystemCleanExecutionResult,
        receipt: Result<CleanupReceipt, String>,
    ) {
        self.remove_recycled_items(&execution.recycled_ids);
        self.receipt_notice = Some(
            receipt
                .map(|receipt| {
                    crate::language::text_with_values(
                        language,
                        "app_space_retry_receipt_saved",
                        &[("id", receipt.id)],
                    )
                })
                .map_err(|error| {
                    crate::language::text_with_values(
                        language,
                        "app_space_retry_receipt_failed",
                        &[("error", error)],
                    )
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
        language: crate::language::Language,
        theme: ThemeMode,
        other_cleanup_busy: bool,
    ) -> Option<String> {
        ui.label(crate::language::text(language, "app_space_description"));
        ui.horizontal(|ui| {
            let scan_key = if self.scan.is_some() {
                "app_space_rescan"
            } else {
                "app_space_scan"
            };
            if ui
                .add_enabled(
                    !self.busy() && !other_cleanup_busy,
                    egui::Button::new(crate::language::text(language, scan_key)),
                )
                .clicked()
            {
                self.start_scan(language);
            }
            if ui
                .add_enabled(
                    self.scan_receiver.is_some(),
                    egui::Button::new(crate::language::text(language, "app_space_cancel_scan")),
                )
                .clicked()
            {
                self.cancellation.cancel();
            }
        });

        if let Some(progress) = &self.progress {
            crate::loading(
                ui,
                &crate::language::text_with_values(
                    language,
                    "app_space_scan_progress",
                    &[
                        ("completed", progress.completed_targets.to_string()),
                        ("total", progress.total_targets.to_string()),
                        ("items", progress.items_found.to_string()),
                        ("bytes", format_bytes(progress.bytes_found)),
                    ],
                ),
            );
            if !progress.current_path.is_empty() {
                ui.small(&progress.current_path);
            }
        } else if self.scan_receiver.is_some() {
            crate::loading(ui, crate::language::text(language, "app_space_scanning"));
        }
        if self.execute_receiver.is_some() {
            crate::loading(ui, crate::language::text(language, "app_space_rechecking"));
        }
        if let Some(error) = &self.managed_error {
            ui.colored_label(app_material::error(), error);
        }
        if self.managed_receiver.is_some() {
            ui.horizontal(|ui| {
                crate::loading(
                    ui,
                    crate::language::text(language, "app_space_managed_running"),
                );
                if ui
                    .button(crate::language::text(
                        language,
                        "app_space_cancel_operation",
                    ))
                    .clicked()
                {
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
            ui.label(crate::language::text_with_values(
                language,
                "app_space_scan_complete",
                &[
                    ("duration", duration_ms.to_string()),
                    ("targets", target_count.to_string()),
                    ("items", item_count.to_string()),
                    ("bytes", format_bytes(bytes)),
                ],
            ));
            if !skipped.is_empty() {
                ui.colored_label(
                    app_material::warning(),
                    crate::language::text_with_values(
                        language,
                        "app_space_admin_required",
                        &[
                            ("count", skipped.len().to_string()),
                            ("targets", skipped.join(", ")),
                        ],
                    ),
                );
            }
            if !unsupported.is_empty() {
                ui.colored_label(
                    app_material::warning(),
                    crate::language::text_with_values(
                        language,
                        "app_space_unsupported_rules",
                        &[("rules", unsupported.join(", "))],
                    ),
                );
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.busy(),
                        egui::Button::new(crate::language::text(language, "app_space_select_all")),
                    )
                    .clicked()
                {
                    for item in self
                        .scan
                        .iter_mut()
                        .flat_map(|scan| scan.targets.iter_mut())
                        .flat_map(|target| &mut target.items)
                    {
                        if !item.bypass_recency_cutoff {
                            item.selected = true;
                        }
                    }
                    self.confirmed = false;
                }
                if ui
                    .add_enabled(
                        !self.busy(),
                        egui::Button::new(crate::language::text(
                            language,
                            "app_space_clear_selection",
                        )),
                    )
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
            open_uninstaller = self.show_app_entries(ui, theme, language);
            self.show_target_review(ui, language);
            self.show_managed_actions(ui, theme, other_cleanup_busy, language);
            let selected_count = self
                .scan
                .as_ref()
                .into_iter()
                .flat_map(|scan| &scan.targets)
                .flat_map(|target| &target.items)
                .filter(|item| item.selected)
                .count();
            ui.label(crate::language::text_with_values(
                language,
                "app_space_selected_count",
                &[("count", selected_count.to_string())],
            ));
            if selected_count > 0 {
                ui.add_enabled_ui(!self.busy(), |ui| {
                    ui.checkbox(
                        &mut self.close_browsers,
                        crate::language::text(language, "app_space_force_close_browsers"),
                    );
                    ui.checkbox(
                        &mut self.confirmed,
                        crate::language::text(language, "app_space_confirm_recycle"),
                    );
                });
                if ui
                    .add_enabled(
                        self.confirmed && !self.busy() && !other_cleanup_busy,
                        egui::Button::new(crate::language::text(
                            language,
                            "app_space_recycle_selected",
                        )),
                    )
                    .clicked()
                {
                    self.start_recycle(language);
                }
            }
        } else if self.scan_receiver.is_none() {
            ui.label(crate::language::text(language, "app_space_scan_hint"));
        }

        if let Some(result) = &self.result {
            ui.separator();
            ui.label(crate::language::text_with_values(
                language,
                "app_space_recycle_summary",
                &[
                    ("count", result.recycled_ids.len().to_string()),
                    ("bytes", format_bytes(result.bytes_recovered)),
                ],
            ));
            for (process, error) in &result.browser_process_termination_failures {
                ui.colored_label(
                    app_material::warning(),
                    crate::language::text_with_values(
                        language,
                        "app_space_close_process_failed",
                        &[("process", process.clone()), ("error", error.clone())],
                    ),
                );
            }
            if !result.browser_processes_terminated.is_empty() {
                ui.label(crate::language::text_with_values(
                    language,
                    "app_space_closed_processes",
                    &[("processes", result.browser_processes_terminated.join(", "))],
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
            ui.colored_label(
                color,
                crate::language::text(
                    language,
                    if outcome.success {
                        "app_space_managed_succeeded"
                    } else {
                        "app_space_managed_failed"
                    },
                ),
            );
            ui.label(crate::language::text_with_values(
                language,
                "app_space_managed_provider_summary",
                &[("summary", outcome.summary.clone())],
            ));
            ui.label(crate::language::text_with_values(
                language,
                "app_space_exit_code_duration",
                &[
                    ("code", format!("{:?}", outcome.exit_code)),
                    ("duration", outcome.elapsed_milliseconds.to_string()),
                ],
            ));
            if !outcome.output.trim().is_empty() {
                egui::CollapsingHeader::new(crate::language::text(
                    language,
                    "app_space_view_managed_output",
                ))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(180.0)
                        .show(ui, |ui| ui.monospace(&outcome.output));
                });
            }
        }
        open_uninstaller
    }

    fn show_managed_actions(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        other_busy: bool,
        language: crate::language::Language,
    ) {
        let targets = self
            .scan
            .as_ref()
            .map(|scan| scan.managed_actions.clone())
            .unwrap_or_default();
        if targets.is_empty() {
            return;
        }
        ui.separator();
        ui.heading(crate::language::text(
            language,
            "app_space_native_operations",
        ));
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
                ui.label(managed_action_impact(language, target.action));
                if ui
                    .checkbox(
                        &mut checked,
                        crate::language::text(language, "app_space_confirm_managed"),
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
                    ui.label(crate::language::text_with_values(
                        language,
                        "app_space_enter_confirmation",
                        &[("phrase", target.action.confirmation_phrase().to_owned())],
                    ));
                    ui.add(egui::TextEdit::singleline(confirmation).desired_width(280.0));
                });
                let authorized = managed_cleanup_authorized(target.action, checked, confirmation);
                if ui
                    .add_enabled(
                        authorized && !busy && !other_busy,
                        egui::Button::new(crate::language::text_with_values(
                            language,
                            "app_space_run_managed",
                            &[("target", target.subcategory.clone())],
                        )),
                    )
                    .clicked()
                {
                    run_target = Some(target.clone());
                }
            });
        }
        if let Some(target) = run_target {
            self.start_managed_cleanup(target, language);
        }
    }

    fn show_app_entries(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
    ) -> Option<String> {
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
                crate::language::text(language, "app_space_inventory_unavailable"),
            );
        } else if scan.app_space_inventory_scan_error_count > 0
            || scan.app_space_inventory_omitted_count > 0
        {
            ui.label(crate::language::text_with_values(
                language,
                "app_space_inventory_partial",
                &[
                    (
                        "failed",
                        scan.app_space_inventory_scan_error_count.to_string(),
                    ),
                    (
                        "omitted",
                        scan.app_space_inventory_omitted_count.to_string(),
                    ),
                ],
            ));
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(search)
                    .hint_text(crate::language::text(language, "app_space_search_hint"))
                    .desired_width(260.0),
            );
            egui::ComboBox::from_id_salt("unified_app_space_sort")
                .selected_text(match *sort {
                    SortOrder::CacheSize => crate::language::text(language, "app_space_sort_cache"),
                    SortOrder::InstalledSize => {
                        crate::language::text(language, "app_space_sort_installed_size")
                    }
                    SortOrder::Name => crate::language::text(language, "app_space_sort_name"),
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        sort,
                        SortOrder::CacheSize,
                        crate::language::text(language, "app_space_sort_cache"),
                    );
                    ui.selectable_value(
                        sort,
                        SortOrder::InstalledSize,
                        crate::language::text(language, "app_space_sort_installed_size"),
                    );
                    ui.selectable_value(
                        sort,
                        SortOrder::Name,
                        crate::language::text(language, "app_space_sort_name"),
                    );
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
                crate::language::text(language, "app_space_no_candidates")
            } else {
                crate::language::text(language, "app_space_no_matches")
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
                                ui.label(crate::language::text(language, "app_space_installed"));
                            } else {
                                ui.label(crate::language::text(language, "app_space_cache_rule"));
                            }
                            ui.label(crate::language::text_with_values(
                                language,
                                "app_space_entry_summary",
                                &[
                                    (
                                        "installed",
                                        entry
                                            .installed_size_bytes
                                            .map(format_bytes)
                                            .unwrap_or_else(|| {
                                                crate::language::text(language, "app_space_unknown")
                                                    .to_owned()
                                            }),
                                    ),
                                    ("cache", format_bytes(entry.cache_bytes)),
                                    ("items", entry.item_count.to_string()),
                                    ("selected", selected_count.to_string()),
                                ],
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
                ui.label(crate::language::text(
                    language,
                    "app_space_cache_rule_owner",
                ));
            }
            ui.horizontal(|ui| {
                ui.label(crate::language::text_with_values(
                    language,
                    "app_space_installed_size",
                    &[(
                        "size",
                        selected
                            .installed_size_bytes
                            .map(format_bytes)
                            .unwrap_or_else(|| {
                                crate::language::text(language, "app_space_not_reported").to_owned()
                            }),
                    )],
                ));
                ui.label(crate::language::text_with_values(
                    language,
                    "app_space_cache_summary",
                    &[
                        ("bytes", format_bytes(selected.cache_bytes)),
                        ("items", selected.item_count.to_string()),
                    ],
                ));
            });
            if selected.installed_program {
                open_uninstaller = ui
                    .button(crate::language::text(
                        language,
                        "app_space_open_uninstaller",
                    ))
                    .clicked();
            }
        });
        if open_uninstaller {
            Some(selected.name.clone())
        } else {
            None
        }
    }

    fn show_target_review(&mut self, ui: &mut egui::Ui, language: crate::language::Language) {
        let busy = self.busy();
        let confirmed = &mut self.confirmed;
        let target_review_pages = &mut self.target_review_pages;
        let Some(scan) = &mut self.scan else {
            return;
        };
        egui::ScrollArea::vertical()
            .max_height(260.0)
            .show(ui, |ui| {
                for target in &mut scan.targets {
                    let target_label =
                        localized_privacy_target_label(language, &target.subcategory);
                    let optional = if target.optional_cache_reset {
                        crate::language::text(language, "app_space_optional_cache_suffix")
                    } else {
                        ""
                    };
                    egui::CollapsingHeader::new(crate::language::text_with_values(
                        language,
                        "app_space_target_summary",
                        &[
                            ("target", target_label),
                            ("optional", optional.to_owned()),
                            ("items", target.items.len().to_string()),
                            ("bytes", format_bytes(target.total_size_bytes)),
                        ],
                    ))
                    .show(ui, |ui| {
                        if let Some(note) = privacy_target_note(language, &target.subcategory) {
                            ui.label(note);
                        }
                        if target.optional_cache_reset {
                            ui.label(crate::language::text(
                                language,
                                "app_space_optional_cache_warning",
                            ));
                        }
                        let privacy_target =
                            target.items.iter().any(|item| item.bypass_recency_cutoff);
                        let page_count = target.items.len().div_ceil(PRIVACY_TARGET_PAGE_SIZE);
                        let page = if privacy_target {
                            let page = target_review_pages
                                .entry(target.subcategory.clone())
                                .or_default();
                            *page = (*page).min(page_count.saturating_sub(1));
                            if page_count > 1 {
                                ui.horizontal(|ui| {
                                    if ui
                                        .add_enabled(
                                            !busy && *page > 0,
                                            egui::Button::new(privacy_page_previous_label(
                                                language,
                                            )),
                                        )
                                        .clicked()
                                    {
                                        *page = (*page).saturating_sub(1);
                                    }
                                    ui.label(privacy_page_count_label(
                                        language,
                                        *page + 1,
                                        page_count,
                                    ));
                                    if ui
                                        .add_enabled(
                                            !busy && *page + 1 < page_count,
                                            egui::Button::new(privacy_page_next_label(language)),
                                        )
                                        .clicked()
                                    {
                                        *page = (*page).saturating_add(1);
                                    }
                                });
                            }
                            *page
                        } else {
                            0
                        };
                        let start = if privacy_target {
                            page.saturating_mul(PRIVACY_TARGET_PAGE_SIZE)
                        } else {
                            0
                        };
                        for item in target
                            .items
                            .iter_mut()
                            .skip(start)
                            .take(PRIVACY_TARGET_PAGE_SIZE)
                        {
                            ui.horizontal(|ui| {
                                if ui
                                    .add_enabled(!busy, egui::Checkbox::new(&mut item.selected, ""))
                                    .changed()
                                {
                                    *confirmed = false;
                                }
                                ui.label(format!(
                                    "{} · {}",
                                    item.path,
                                    format_bytes(item.size_bytes)
                                ));
                            });
                        }
                        if !privacy_target && target.items.len() > PRIVACY_TARGET_PAGE_SIZE {
                            ui.label(crate::language::text_with_values(
                                language,
                                "app_space_more_items",
                                &[(
                                    "count",
                                    (target.items.len() - PRIVACY_TARGET_PAGE_SIZE).to_string(),
                                )],
                            ));
                        }
                    });
                }
            });
    }

    fn start_scan(&mut self, language: crate::language::Language) {
        if self.busy() {
            return;
        }
        self.scan = None;
        self.target_review_pages.clear();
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
        let mut activity = self.activity_tasks.begin_cancellable(
            crate::language::text(language, "app_space_activity_scan"),
            crate::language::text(language, "nav_cleanup"),
            cancellation.clone(),
        );
        activity.progress(
            crate::language::text(language, "app_space_activity_scan_stage"),
            None,
            None,
            String::new(),
        );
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
        self.scan_activity = Some(activity);
    }

    fn start_recycle(&mut self, language: crate::language::Language) {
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
        let mut activity = self.activity_tasks.begin(
            crate::language::text(language, "app_space_activity_recycle"),
            crate::language::text(language, "nav_cleanup"),
        );
        activity.progress(
            crate::language::text(language, "app_space_activity_recycle_stage"),
            None,
            None,
            String::new(),
        );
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
        self.execute_activity = Some(activity);
        self.confirmed = false;
        self.result = None;
        self.error = None;
        self.receipt_notice = None;
    }

    fn start_managed_cleanup(
        &mut self,
        target: KuduSystemManagedCleanupTarget,
        language: crate::language::Language,
    ) {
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
        let mut activity = self.activity_tasks.begin_cancellable(
            managed_action_name(language, target.action),
            crate::language::text(language, "nav_cleanup"),
            cancellation.clone(),
        );
        activity.progress(
            crate::language::text(language, "app_space_activity_managed_stage"),
            None,
            None,
            String::new(),
        );
        let (sender, receiver) = mpsc::channel();
        let action = target.action;
        std::thread::spawn(move || {
            let result = provider.execute(&target, true, &confirmation, &worker_cancellation);
            let _ = sender.send(result);
        });
        self.managed_cancellation = cancellation;
        self.managed_running = Some(action);
        self.managed_receiver = Some(receiver);
        self.managed_activity = Some(activity);
        self.managed_confirmed.remove(&key);
        self.managed_confirmation.insert(key, String::new());
        self.managed_outcome = None;
        self.managed_error = None;
    }

    pub(super) fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
        self.poll_scan(language);
        self.poll_recycle(language);
        self.poll_managed_cleanup(language);
        if self.busy() {
            context.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    fn poll_scan(&mut self, language: crate::language::Language) {
        let progress_updates = self
            .progress_receiver
            .as_ref()
            .map(|receiver| receiver.try_iter().collect::<Vec<_>>())
            .unwrap_or_default();
        for progress in progress_updates {
            let message = crate::language::text_with_values(
                language,
                "app_space_activity_scan_progress",
                &[
                    ("items", progress.items_found.to_string()),
                    ("bytes", format_bytes(progress.bytes_found)),
                ],
            );
            if let Some(activity) = self.scan_activity.as_mut() {
                activity.progress(
                    crate::language::text(language, "app_space_activity_scan_stage"),
                    Some(progress.completed_targets as u64),
                    Some(progress.total_targets as u64),
                    message,
                );
            }
            self.progress = Some(progress);
        }
        let scanned = self.scan_receiver.as_ref().map(Receiver::try_recv);
        match scanned {
            Some(Ok(Ok(scan))) => {
                self.scan_receiver = None;
                self.progress_receiver = None;
                self.progress = None;
                match validate_system_clean_scan(&scan) {
                    Ok(()) => {
                        let item_count = scan
                            .targets
                            .iter()
                            .map(|target| target.items.len())
                            .sum::<usize>();
                        let bytes = scan
                            .targets
                            .iter()
                            .map(|target| target.total_size_bytes)
                            .fold(0_u64, u64::saturating_add);
                        let partial = !scan.skipped_for_elevation.is_empty()
                            || !scan.unsupported_targets.is_empty()
                            || scan.app_space_inventory_scan_error_count > 0
                            || scan.app_space_inventory_omitted_count > 0;
                        let summary = crate::language::text_with_values(
                            language,
                            "app_space_activity_scan_result",
                            &[
                                ("targets", scan.targets.len().to_string()),
                                ("items", item_count.to_string()),
                                ("bytes", format_bytes(bytes)),
                            ],
                        );
                        finish_activity(
                            &mut self.scan_activity,
                            if partial {
                                app_core::status::OperationStatus::Partial
                            } else {
                                app_core::status::OperationStatus::Success
                            },
                            summary,
                        );
                        self.scan = Some(scan);
                    }
                    Err(error) => {
                        finish_activity(
                            &mut self.scan_activity,
                            app_core::status::OperationStatus::Failure,
                            crate::language::text(language, "activity_task_status_failure")
                                .to_owned(),
                        );
                        self.error = Some(error);
                    }
                }
            }
            Some(Ok(Err(error))) => {
                self.scan_receiver = None;
                self.progress_receiver = None;
                self.progress = None;
                let cancelled = self.cancellation.is_cancelled();
                finish_activity(
                    &mut self.scan_activity,
                    if cancelled {
                        app_core::status::OperationStatus::Cancelled
                    } else {
                        app_core::status::OperationStatus::Failure
                    },
                    crate::language::text(
                        language,
                        if cancelled {
                            "activity_task_status_cancelled"
                        } else {
                            "activity_task_status_failure"
                        },
                    )
                    .to_owned(),
                );
                self.error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.scan_receiver = None;
                self.progress_receiver = None;
                self.progress = None;
                finish_activity(
                    &mut self.scan_activity,
                    app_core::status::OperationStatus::Failure,
                    crate::language::text(language, "app_space_scan_stopped").to_owned(),
                );
                self.error =
                    Some(crate::language::text(language, "app_space_scan_stopped").to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
    }

    fn poll_recycle(&mut self, language: crate::language::Language) {
        let recycled = self.execute_receiver.as_ref().map(Receiver::try_recv);
        match recycled {
            Some(Ok(Ok((result, receipt)))) => {
                self.execute_receiver = None;
                self.remove_recycled_items(&result.recycled_ids);
                let status = if result.failed.is_empty() {
                    app_core::status::OperationStatus::Success
                } else if result.recycled_ids.is_empty() {
                    app_core::status::OperationStatus::Failure
                } else {
                    app_core::status::OperationStatus::Partial
                };
                let summary = crate::language::text_with_values(
                    language,
                    "app_space_activity_recycle_result",
                    &[
                        ("moved", result.recycled_ids.len().to_string()),
                        (
                            "total",
                            (result.recycled_ids.len() + result.failed.len()).to_string(),
                        ),
                        ("bytes", format_bytes(result.bytes_recovered)),
                        ("failed", result.failed.len().to_string()),
                    ],
                );
                finish_activity(&mut self.execute_activity, status, summary);
                self.history_events.push((
                    crate::language::text(language, "app_space_cleanup_action").to_owned(),
                    "Windows".to_owned(),
                    crate::language::text_with_values(
                        language,
                        "app_space_history_recycled",
                        &[
                            ("moved", result.recycled_ids.len().to_string()),
                            (
                                "total",
                                (result.recycled_ids.len() + result.failed.len()).to_string(),
                            ),
                            ("bytes", result.bytes_recovered.to_string()),
                            ("failed", result.failed.len().to_string()),
                        ],
                    ),
                ));
                self.result = Some(result);
                self.receipt_notice = Some(match receipt {
                    Ok(receipt) => {
                        self.receipts_changed = true;
                        Ok(crate::language::text_with_values(
                            language,
                            "app_space_receipt_saved",
                            &[("id", receipt.id)],
                        ))
                    }
                    Err(error) => Err(crate::language::text_with_values(
                        language,
                        "app_space_receipt_failed",
                        &[("error", error)],
                    )),
                });
            }
            Some(Ok(Err(error))) => {
                self.execute_receiver = None;
                finish_activity(
                    &mut self.execute_activity,
                    app_core::status::OperationStatus::Failure,
                    crate::language::text(language, "activity_task_status_failure").to_owned(),
                );
                self.history_events.push((
                    crate::language::text(language, "app_space_cleanup_action").to_owned(),
                    "Windows".to_owned(),
                    error.clone(),
                ));
                self.error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.execute_receiver = None;
                let error = crate::language::text(language, "app_space_cleanup_stopped").to_owned();
                finish_activity(
                    &mut self.execute_activity,
                    app_core::status::OperationStatus::Failure,
                    error.clone(),
                );
                self.history_events.push((
                    crate::language::text(language, "app_space_cleanup_action").to_owned(),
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

    fn poll_managed_cleanup(&mut self, language: crate::language::Language) {
        let managed = self
            .managed_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match managed {
            Some(Ok(Ok(outcome))) => {
                let cancelled = self.managed_cancellation.is_cancelled() && !outcome.success;
                let status = if outcome.success {
                    app_core::status::OperationStatus::Success
                } else if cancelled {
                    app_core::status::OperationStatus::Cancelled
                } else {
                    app_core::status::OperationStatus::Failure
                };
                let summary_key = if outcome.success {
                    "app_space_managed_succeeded"
                } else if cancelled {
                    "activity_task_status_cancelled"
                } else {
                    "app_space_managed_failed"
                };
                finish_activity(
                    &mut self.managed_activity,
                    status,
                    crate::language::text(language, summary_key).to_owned(),
                );
                self.managed_receiver = None;
                self.managed_running = None;
                self.history_events.push((
                    outcome
                        .action
                        .map(|action| managed_action_name(language, action).to_owned())
                        .unwrap_or_else(|| {
                            crate::language::text(language, "app_space_managed_action").to_owned()
                        }),
                    "Windows".to_owned(),
                    outcome.summary.clone(),
                ));
                self.managed_outcome = Some(outcome);
                self.managed_error = None;
            }
            Some(Ok(Err(error))) => {
                let cancelled = self.managed_cancellation.is_cancelled();
                finish_activity(
                    &mut self.managed_activity,
                    if cancelled {
                        app_core::status::OperationStatus::Cancelled
                    } else {
                        app_core::status::OperationStatus::Failure
                    },
                    crate::language::text(
                        language,
                        if cancelled {
                            "activity_task_status_cancelled"
                        } else {
                            "activity_task_status_failure"
                        },
                    )
                    .to_owned(),
                );
                let action = self
                    .managed_running
                    .take()
                    .map(|action| managed_action_name(language, action).to_owned())
                    .unwrap_or_else(|| {
                        crate::language::text(language, "app_space_managed_action").to_owned()
                    });
                self.managed_receiver = None;
                self.history_events
                    .push((action, "Windows".to_owned(), error.clone()));
                self.managed_error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                let cancelled = self.managed_cancellation.is_cancelled();
                finish_activity(
                    &mut self.managed_activity,
                    if cancelled {
                        app_core::status::OperationStatus::Cancelled
                    } else {
                        app_core::status::OperationStatus::Failure
                    },
                    crate::language::text(
                        language,
                        if cancelled {
                            "activity_task_status_cancelled"
                        } else {
                            "app_space_managed_stopped"
                        },
                    )
                    .to_owned(),
                );
                let action = self
                    .managed_running
                    .take()
                    .map(|action| managed_action_name(language, action).to_owned())
                    .unwrap_or_else(|| {
                        crate::language::text(language, "app_space_managed_action").to_owned()
                    });
                self.managed_receiver = None;
                let error = crate::language::text(language, "app_space_managed_stopped").to_owned();
                self.history_events
                    .push((action, "Windows".to_owned(), error.clone()));
                self.managed_error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
    }
}

fn finish_activity(
    activity: &mut Option<crate::activity_task_reporter::ActivityTaskReporter>,
    status: app_core::status::OperationStatus,
    summary: String,
) {
    if let Some(mut activity) = activity.take() {
        activity.finish(status, summary);
    }
}

fn managed_target_key(target: &KuduSystemManagedCleanupTarget) -> String {
    format!(
        "{:?}\u{1f}{}\u{1f}{:?}",
        target.action, target.subcategory, target.identity
    )
}

fn localized_privacy_target_label(
    language: crate::language::Language,
    subcategory: &str,
) -> String {
    let label = match (language.effective(), subcategory) {
        (crate::language::Language::SimplifiedChinese, "Recent Items Shortcuts") => {
            "最近项目快捷方式"
        }
        (crate::language::Language::TraditionalChinese, "Recent Items Shortcuts") => "最近項目捷徑",
        (_, "Recent Items Shortcuts") => "Recent Item Shortcuts",
        (crate::language::Language::SimplifiedChinese, "Office Recent File Shortcuts") => {
            "Office 最近文件快捷方式"
        }
        (crate::language::Language::TraditionalChinese, "Office Recent File Shortcuts") => {
            "Office 最近檔案捷徑"
        }
        (_, "Office Recent File Shortcuts") => "Office Recent File Shortcuts",
        _ => return subcategory.to_owned(),
    };
    label.to_owned()
}

fn privacy_target_note(
    language: crate::language::Language,
    subcategory: &str,
) -> Option<&'static str> {
    match (language.effective(), subcategory) {
        (crate::language::Language::SimplifiedChinese, "Recent Items Shortcuts") => Some(
            "仅限 Windows：扫描 Windows Recent 目录中的直接 .lnk 文件。请逐项勾选后移除；跳转列表、已固定项目和注册表中的最近文档列表不会更改，应用之后可能重新创建快捷方式。",
        ),
        (crate::language::Language::TraditionalChinese, "Recent Items Shortcuts") => Some(
            "僅限 Windows：掃描 Windows Recent 目錄中的直接 .lnk 檔案。請逐項勾選後移除；跳轉清單、已釘選項目和登錄中的最近文件清單不會變更，應用程式之後可能重新建立捷徑。",
        ),
        (_, "Recent Items Shortcuts") => Some(
            "Windows only: Scans direct .lnk files in Windows Recent. Select each one to remove it; Jump Lists, pinned items, and registry recent-document lists are unchanged. Apps may recreate shortcuts later.",
        ),
        (crate::language::Language::SimplifiedChinese, "Office Recent File Shortcuts") => Some(
            "仅限 Windows：扫描 Office Recent 目录中的直接 .lnk 文件。请逐项勾选后移除；Office 应用内的最近记录和注册表 MRU 列表不受影响。",
        ),
        (crate::language::Language::TraditionalChinese, "Office Recent File Shortcuts") => Some(
            "僅限 Windows：掃描 Office Recent 目錄中的直接 .lnk 檔案。請逐項勾選後移除；Office 應用程式內的最近記錄和登錄 MRU 清單不受影響。",
        ),
        (_, "Office Recent File Shortcuts") => Some(
            "Windows only: Scans direct .lnk files in Office Recent. Select each one to remove it; Office's in-app recent list and registry MRU lists are unchanged.",
        ),
        _ => None,
    }
}

fn privacy_page_previous_label(language: crate::language::Language) -> &'static str {
    match language.effective() {
        crate::language::Language::SimplifiedChinese => "上一页",
        crate::language::Language::TraditionalChinese => "上一頁",
        _ => "Previous",
    }
}

fn privacy_page_next_label(language: crate::language::Language) -> &'static str {
    match language.effective() {
        crate::language::Language::SimplifiedChinese => "下一页",
        crate::language::Language::TraditionalChinese => "下一頁",
        _ => "Next",
    }
}

fn privacy_page_count_label(
    language: crate::language::Language,
    current_page: usize,
    page_count: usize,
) -> String {
    match language.effective() {
        crate::language::Language::SimplifiedChinese => {
            format!("第 {current_page} 页，共 {page_count} 页")
        }
        crate::language::Language::TraditionalChinese => {
            format!("第 {current_page} 頁，共 {page_count} 頁")
        }
        _ => format!("Page {current_page} of {page_count}"),
    }
}

fn managed_action_name(
    language: crate::language::Language,
    action: KuduSystemManagedCleanupAction,
) -> &'static str {
    let key = match action {
        KuduSystemManagedCleanupAction::DeliveryOptimization => "app_space_action_delivery",
        KuduSystemManagedCleanupAction::WindowsComponents => "app_space_action_components",
        KuduSystemManagedCleanupAction::DockerBuildCache => "app_space_action_docker",
        KuduSystemManagedCleanupAction::PnpmUnusedPackages => "app_space_action_pnpm",
        KuduSystemManagedCleanupAction::UvUnusedPackages => "app_space_action_uv",
        KuduSystemManagedCleanupAction::DatabaseOptimization => "app_space_action_database",
        KuduSystemManagedCleanupAction::OrphanedEnvironmentEntry => "app_space_action_environment",
    };
    crate::language::text(language, key)
}

fn managed_action_impact(
    language: crate::language::Language,
    action: KuduSystemManagedCleanupAction,
) -> &'static str {
    let key = match action {
        KuduSystemManagedCleanupAction::DeliveryOptimization => "app_space_impact_delivery",
        KuduSystemManagedCleanupAction::WindowsComponents => "app_space_impact_components",
        KuduSystemManagedCleanupAction::DockerBuildCache => "app_space_impact_docker",
        KuduSystemManagedCleanupAction::PnpmUnusedPackages => "app_space_impact_pnpm",
        KuduSystemManagedCleanupAction::UvUnusedPackages => "app_space_impact_uv",
        KuduSystemManagedCleanupAction::DatabaseOptimization => "app_space_impact_database",
        KuduSystemManagedCleanupAction::OrphanedEnvironmentEntry => "app_space_impact_environment",
    };
    crate::language::text(language, key)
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
