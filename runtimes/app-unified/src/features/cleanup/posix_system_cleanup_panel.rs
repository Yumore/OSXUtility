use crate::activity_task_handle::ActivityTaskHandle;
use app_core::cancellation::CancellationToken;
use app_core::kudu_cleanup_receipt::new_cleanup_receipt;
use app_core::kudu_config::{setting_at_path, KuduSettingsProvider};
use app_core::kudu_history::{CleanupReceipt, KuduCleanupReceiptStore};
use app_core::kudu_system_cleaner::{
    validate_system_clean_scan, KuduSystemCleanExecutionResult, KuduSystemCleanProgress,
    KuduSystemCleanScanResult, KuduSystemCleanerProvider, KUDU_SYSTEM_CLEANER_DELETE_CONFIRMATION,
};
use app_material::ThemeMode;
use eframe::egui;
use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

const ITEMS_PER_PAGE: usize = 100;

type ScanReceiver = Receiver<Result<KuduSystemCleanScanResult, String>>;
type ExecuteReceiver = Receiver<
    Result<
        (
            KuduSystemCleanExecutionResult,
            Result<CleanupReceipt, String>,
        ),
        String,
    >,
>;

pub(super) struct PosixSystemCleanupPanel {
    activity_tasks: ActivityTaskHandle,
    provider: Arc<dyn KuduSystemCleanerProvider>,
    history: Arc<dyn KuduCleanupReceiptStore>,
    settings: Arc<dyn KuduSettingsProvider>,
    scan: Option<KuduSystemCleanScanResult>,
    scan_receiver: Option<ScanReceiver>,
    progress_receiver: Option<Receiver<KuduSystemCleanProgress>>,
    execute_receiver: Option<ExecuteReceiver>,
    scan_activity: Option<crate::activity_task_reporter::ActivityTaskReporter>,
    execute_activity: Option<crate::activity_task_reporter::ActivityTaskReporter>,
    cancellation: CancellationToken,
    selected: HashSet<String>,
    confirmed: bool,
    close_browsers_before_clean: bool,
    search: String,
    page: usize,
    error: Option<String>,
    notice: Option<Result<String, String>>,
    progress: Option<KuduSystemCleanProgress>,
    receipts_changed: bool,
    history_events: Vec<(String, String, String)>,
}

impl PosixSystemCleanupPanel {
    pub(super) fn new(
        activity_tasks: ActivityTaskHandle,
        provider: Arc<dyn KuduSystemCleanerProvider>,
        history: Arc<dyn KuduCleanupReceiptStore>,
        settings: Arc<dyn KuduSettingsProvider>,
    ) -> Self {
        Self {
            activity_tasks,
            provider,
            history,
            settings,
            scan: None,
            scan_receiver: None,
            progress_receiver: None,
            execute_receiver: None,
            scan_activity: None,
            execute_activity: None,
            cancellation: CancellationToken::default(),
            selected: HashSet::new(),
            confirmed: false,
            close_browsers_before_clean: false,
            search: String::new(),
            page: 0,
            error: None,
            notice: None,
            progress: None,
            receipts_changed: false,
            history_events: Vec::new(),
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.scan_receiver.is_some() || self.execute_receiver.is_some()
    }

    pub(super) fn take_receipts_changed(&mut self) -> bool {
        std::mem::take(&mut self.receipts_changed)
    }

    pub(super) fn apply_retry_result(
        &mut self,
        language: crate::language::Language,
        execution: KuduSystemCleanExecutionResult,
        receipt: Result<CleanupReceipt, String>,
    ) {
        self.remove_recycled_items(&execution.recycled_ids);
        self.confirmed = false;
        self.notice = Some(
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
        if self.notice.as_ref().is_some_and(Result::is_ok) {
            self.receipts_changed = true;
        }
    }

    fn remove_recycled_items(&mut self, recycled_ids: &[String]) {
        let recycled_ids = recycled_ids
            .iter()
            .map(String::as_str)
            .collect::<HashSet<_>>();
        if let Some(scan) = self.scan.as_mut() {
            scan.targets.retain_mut(|target| {
                target
                    .items
                    .retain(|item| !recycled_ids.contains(item.id.as_str()));
                !target.items.is_empty()
            });
        }
        self.selected
            .retain(|id| !recycled_ids.contains(id.as_str()));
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
        language: crate::language::Language,
        other_operations_busy: bool,
    ) {
        self.poll(ui.ctx(), language);
        let text = |key| crate::language::text(language, key);
        crate::material_card(ui, theme, |ui| {
            ui.label(text("kudu_system_cleanup_description"));
            ui.small(text("kudu_system_cleanup_review_hint"));
            ui.horizontal(|ui| {
                let scan_label = if self.scan.is_some() {
                    "kudu_system_cleanup_rescan"
                } else {
                    "kudu_system_cleanup_scan"
                };
                if ui
                    .add_enabled(
                        !self.busy() && !other_operations_busy,
                        egui::Button::new(text(scan_label)),
                    )
                    .clicked()
                {
                    self.start_scan(language);
                }
                if ui
                    .add_enabled(
                        self.scan_receiver.is_some(),
                        egui::Button::new(text("app_space_cancel_scan")),
                    )
                    .clicked()
                {
                    self.cancellation.cancel();
                }
            });

            if self.scan_receiver.is_some() {
                crate::loading(ui, text("kudu_system_cleanup_scanning"));
            }
            if self.execute_receiver.is_some() {
                crate::loading(ui, text("kudu_system_cleanup_cleaning"));
            }
            if let Some(progress) = &self.progress {
                ui.small(crate::language::text_with_values(
                    language,
                    "app_space_scan_progress",
                    &[
                        ("completed", progress.completed_targets.to_string()),
                        ("total", progress.total_targets.to_string()),
                        ("items", progress.items_found.to_string()),
                        ("bytes", format_bytes(progress.bytes_found)),
                    ],
                ));
            }
            if let Some(error) = &self.error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some(notice) = &self.notice {
                match notice {
                    Ok(message) => {
                        ui.colored_label(app_material::success(), message);
                    }
                    Err(message) => {
                        ui.colored_label(app_material::error(), message);
                    }
                }
            }

            if self.scan.is_some() {
                self.show_scan_results(ui, language, other_operations_busy);
            }
        });
    }

    fn show_scan_results(
        &mut self,
        ui: &mut egui::Ui,
        language: crate::language::Language,
        other_operations_busy: bool,
    ) {
        let Some(scan) = self.scan.as_ref() else {
            return;
        };
        let text = |key| crate::language::text(language, key);
        let candidate_count = scan
            .targets
            .iter()
            .map(|target| target.items.len())
            .sum::<usize>();
        let total_bytes = scan
            .targets
            .iter()
            .flat_map(|target| target.items.iter())
            .map(|item| item.size_bytes)
            .fold(0_u64, u64::saturating_add);
        ui.label(crate::language::text_with_values(
            language,
            "kudu_system_cleanup_scan_summary",
            &[
                ("targets", scan.targets.len().to_string()),
                ("items", candidate_count.to_string()),
                ("bytes", format_bytes(total_bytes)),
                ("duration", scan.duration_ms.to_string()),
            ],
        ));
        if !scan.unsupported_targets.is_empty() || !scan.skipped_for_elevation.is_empty() {
            let unsupported = scan
                .unsupported_targets
                .iter()
                .chain(scan.skipped_for_elevation.iter())
                .take(40)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            ui.colored_label(
                app_material::warning(),
                crate::language::text_with_values(
                    language,
                    "kudu_system_cleanup_partial",
                    &[
                        (
                            "count",
                            (scan.unsupported_targets.len() + scan.skipped_for_elevation.len())
                                .to_string(),
                        ),
                        ("targets", unsupported),
                    ],
                ),
            );
        }
        if candidate_count == 0 {
            ui.label(text("kudu_system_cleanup_empty"));
            return;
        }

        let panel_busy = self.busy();
        ui.horizontal(|ui| {
            ui.label(text("kudu_system_cleanup_filter"));
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .desired_width(220.0)
                    .hint_text(text("kudu_system_cleanup_filter_hint")),
            );
            if ui
                .add_enabled(
                    !self.selected.is_empty() && !panel_busy,
                    egui::Button::new(text("app_space_clear_selection")),
                )
                .clicked()
            {
                self.selected.clear();
                self.confirmed = false;
            }
        });

        let needle = self.search.trim().to_lowercase();
        let filtered = scan
            .targets
            .iter()
            .flat_map(|target| {
                target
                    .items
                    .iter()
                    .map(move |item| (target.subcategory.as_str(), item))
            })
            .filter(|(target, item)| {
                needle.is_empty()
                    || target.to_lowercase().contains(&needle)
                    || item.path.to_lowercase().contains(&needle)
            })
            .collect::<Vec<_>>();
        let page_count = filtered
            .len()
            .saturating_add(ITEMS_PER_PAGE - 1)
            .checked_div(ITEMS_PER_PAGE)
            .unwrap_or_default()
            .max(1);
        self.page = self.page.min(page_count.saturating_sub(1));
        let page_start = self.page.saturating_mul(ITEMS_PER_PAGE);
        let rows = filtered
            .iter()
            .skip(page_start)
            .take(ITEMS_PER_PAGE)
            .copied()
            .collect::<Vec<_>>();
        let mut selection_changes = Vec::new();
        egui::ScrollArea::vertical()
            .id_salt("posix_kudu_system_cleanup_candidates")
            .max_height(360.0)
            .show(ui, |ui| {
                for (target, item) in rows {
                    ui.horizontal(|ui| {
                        let mut selected = self.selected.contains(&item.id);
                        if ui.checkbox(&mut selected, "").changed() {
                            selection_changes.push((item.id.clone(), selected));
                        }
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(target).strong());
                            ui.small(&item.path);
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.small(format_bytes(item.size_bytes));
                        });
                    });
                    ui.separator();
                }
            });
        for (id, selected) in selection_changes {
            if selected {
                self.selected.insert(id);
            } else {
                self.selected.remove(&id);
            }
            self.confirmed = false;
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.page > 0,
                    egui::Button::new(text("kudu_system_cleanup_previous_page")),
                )
                .clicked()
            {
                self.page = self.page.saturating_sub(1);
            }
            ui.label(crate::language::text_with_values(
                language,
                "kudu_system_cleanup_page",
                &[
                    ("page", (self.page + 1).to_string()),
                    ("pages", page_count.to_string()),
                    ("count", filtered.len().to_string()),
                ],
            ));
            if ui
                .add_enabled(
                    self.page + 1 < page_count,
                    egui::Button::new(text("kudu_system_cleanup_next_page")),
                )
                .clicked()
            {
                self.page = (self.page + 1).min(page_count.saturating_sub(1));
            }
        });

        let selected_items = scan
            .targets
            .iter()
            .flat_map(|target| target.items.iter())
            .filter(|item| self.selected.contains(&item.id))
            .collect::<Vec<_>>();
        let selected_bytes = selected_items
            .iter()
            .map(|item| item.size_bytes)
            .fold(0_u64, u64::saturating_add);
        ui.label(crate::language::text_with_values(
            language,
            "kudu_system_cleanup_selected",
            &[
                ("count", selected_items.len().to_string()),
                ("bytes", format_bytes(selected_bytes)),
            ],
        ));
        ui.checkbox(
            &mut self.close_browsers_before_clean,
            text("app_space_force_close_browsers"),
        );
        ui.checkbox(&mut self.confirmed, text("kudu_system_cleanup_confirm"));
        if ui
            .add_enabled(
                !selected_items.is_empty()
                    && self.confirmed
                    && !self.busy()
                    && !other_operations_busy,
                egui::Button::new(text("kudu_system_cleanup_execute")),
            )
            .clicked()
        {
            self.start_cleanup(language);
        }
    }

    fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
        let updates = self
            .progress_receiver
            .as_ref()
            .map(|receiver| receiver.try_iter().collect::<Vec<_>>())
            .unwrap_or_default();
        for progress in updates {
            if let Some(activity) = self.scan_activity.as_mut() {
                activity.progress(
                    crate::language::text(language, "app_space_activity_scan_stage"),
                    Some(progress.completed_targets as u64),
                    Some(progress.total_targets as u64),
                    crate::language::text_with_values(
                        language,
                        "app_space_activity_scan_progress",
                        &[
                            ("completed", progress.completed_targets.to_string()),
                            ("total", progress.total_targets.to_string()),
                            ("items", progress.items_found.to_string()),
                            ("bytes", format_bytes(progress.bytes_found)),
                        ],
                    ),
                );
            }
            self.progress = Some(progress);
        }
        self.poll_scan(language);
        self.poll_cleanup(language);
        if self.busy() {
            context.request_repaint_after(Duration::from_millis(120));
        }
    }

    fn poll_scan(&mut self, language: crate::language::Language) {
        let scanned = self.scan_receiver.as_ref().map(Receiver::try_recv);
        match scanned {
            Some(Ok(result)) => {
                self.scan_receiver = None;
                self.progress_receiver = None;
                self.progress = None;
                match result {
                    Ok(scan) => match validate_system_clean_scan(&scan) {
                        Ok(()) => {
                            let item_count = scan
                                .targets
                                .iter()
                                .map(|target| target.items.len())
                                .sum::<usize>();
                            let bytes = scan
                                .targets
                                .iter()
                                .flat_map(|target| target.items.iter())
                                .map(|item| item.size_bytes)
                                .fold(0_u64, u64::saturating_add);
                            let partial = !scan.skipped_for_elevation.is_empty()
                                || !scan.unsupported_targets.is_empty();
                            let summary = crate::language::text_with_values(
                                language,
                                "kudu_system_cleanup_scan_summary",
                                &[
                                    ("targets", scan.targets.len().to_string()),
                                    ("items", item_count.to_string()),
                                    ("bytes", format_bytes(bytes)),
                                    ("duration", scan.duration_ms.to_string()),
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
                            self.error = None;
                            self.notice = None;
                            self.selected.clear();
                            self.confirmed = false;
                            self.page = 0;
                        }
                        Err(error) => {
                            finish_activity(
                                &mut self.scan_activity,
                                app_core::status::OperationStatus::Failure,
                                error.clone(),
                            );
                            self.error = Some(error);
                        }
                    },
                    Err(error) => {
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
                                    "kudu_system_cleanup_scan_cancelled"
                                } else {
                                    "activity_task_status_failure"
                                },
                            )
                            .to_owned(),
                        );
                        self.error = Some(if cancelled {
                            crate::language::text(language, "kudu_system_cleanup_scan_cancelled")
                                .to_owned()
                        } else {
                            error
                        });
                    }
                }
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.scan_receiver = None;
                self.progress_receiver = None;
                self.progress = None;
                let error =
                    crate::language::text(language, "kudu_system_cleanup_scan_stopped").to_owned();
                finish_activity(
                    &mut self.scan_activity,
                    app_core::status::OperationStatus::Failure,
                    error.clone(),
                );
                self.error = Some(error);
            }
            Some(Err(TryRecvError::Empty)) | None => {}
        }
    }

    fn poll_cleanup(&mut self, language: crate::language::Language) {
        let cleaned = self.execute_receiver.as_ref().map(Receiver::try_recv);
        match cleaned {
            Some(Ok(Ok((execution, receipt)))) => {
                self.execute_receiver = None;
                self.confirmed = false;
                self.selected.clear();
                self.remove_recycled_items(&execution.recycled_ids);
                let total = execution.recycled_ids.len() + execution.failed.len();
                let status = if execution.failed.is_empty() {
                    app_core::status::OperationStatus::Success
                } else if execution.recycled_ids.is_empty() {
                    app_core::status::OperationStatus::Failure
                } else {
                    app_core::status::OperationStatus::Partial
                };
                let summary = crate::language::text_with_values(
                    language,
                    "kudu_system_cleanup_result",
                    &[
                        ("moved", execution.recycled_ids.len().to_string()),
                        ("total", total.to_string()),
                        ("bytes", format_bytes(execution.bytes_recovered)),
                        ("failed", execution.failed.len().to_string()),
                    ],
                );
                finish_activity(&mut self.execute_activity, status, summary.clone());
                self.history_events.push((
                    crate::language::text(language, "kudu_system_cleanup_action").to_owned(),
                    platform_label().to_owned(),
                    summary.clone(),
                ));
                self.notice = Some(Ok(summary.clone()));
                self.error = None;
                match receipt {
                    Ok(receipt) => {
                        self.receipts_changed = true;
                        self.notice = Some(Ok(crate::language::text_with_values(
                            language,
                            "kudu_system_cleanup_receipt_saved",
                            &[("result", summary), ("id", receipt.id)],
                        )));
                    }
                    Err(error) => {
                        self.error = Some(crate::language::text_with_values(
                            language,
                            "app_space_receipt_failed",
                            &[("error", error)],
                        ));
                    }
                }
            }
            Some(Ok(Err(error))) => {
                self.execute_receiver = None;
                finish_activity(
                    &mut self.execute_activity,
                    app_core::status::OperationStatus::Failure,
                    error.clone(),
                );
                self.history_events.push((
                    crate::language::text(language, "kudu_system_cleanup_action").to_owned(),
                    platform_label().to_owned(),
                    error.clone(),
                ));
                self.error = Some(error);
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.execute_receiver = None;
                let error =
                    crate::language::text(language, "kudu_system_cleanup_stopped").to_owned();
                finish_activity(
                    &mut self.execute_activity,
                    app_core::status::OperationStatus::Failure,
                    error.clone(),
                );
                self.error = Some(error);
            }
            Some(Err(TryRecvError::Empty)) | None => {}
        }
    }

    fn start_scan(&mut self, language: crate::language::Language) {
        self.error = None;
        self.notice = None;
        self.progress = None;
        self.scan = None;
        self.selected.clear();
        self.confirmed = false;
        self.close_browsers_before_clean = self.configured_close_browsers_before_clean();
        self.page = 0;
        self.cancellation = CancellationToken::default();
        let cancellation = self.cancellation.clone();
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        let (progress_sender, progress_receiver) = mpsc::channel();
        let mut activity = self.activity_tasks.begin_cancellable(
            crate::language::text(language, "kudu_system_cleanup_activity_scan"),
            crate::language::text(language, "nav_cleanup"),
            cancellation.clone(),
        );
        activity.progress(
            crate::language::text(language, "app_space_activity_scan_stage"),
            None,
            None,
            String::new(),
        );
        std::thread::spawn(move || {
            let result = provider.scan(&cancellation, &|progress| {
                let _ = progress_sender.send(progress);
            });
            let _ = sender.send(result);
        });
        self.scan_receiver = Some(receiver);
        self.progress_receiver = Some(progress_receiver);
        self.scan_activity = Some(activity);
    }

    fn configured_close_browsers_before_clean(&self) -> bool {
        self.settings
            .read_config()
            .ok()
            .flatten()
            .and_then(|config| {
                setting_at_path(&config, "cleaner.closeBrowsersBeforeClean")
                    .and_then(serde_json::Value::as_bool)
            })
            .unwrap_or(false)
    }

    fn start_cleanup(&mut self, language: crate::language::Language) {
        let Some(scan) = self.scan.as_ref() else {
            return;
        };
        let selected_items = scan
            .targets
            .iter()
            .flat_map(|target| target.items.iter())
            .filter(|item| self.selected.contains(&item.id))
            .cloned()
            .collect::<Vec<_>>();
        if selected_items.is_empty() || !self.confirmed {
            return;
        }
        let ids = selected_items
            .iter()
            .map(|item| item.id.clone())
            .collect::<Vec<_>>();
        let scan_id = scan.scan_id.clone();
        let found = scan
            .targets
            .iter()
            .map(|target| target.items.len())
            .sum::<usize>();
        let started_at = SystemTime::now();
        let close_browsers = self.close_browsers_before_clean;
        let provider = Arc::clone(&self.provider);
        let history = Arc::clone(&self.history);
        let mut activity = self.activity_tasks.begin(
            crate::language::text(language, "kudu_system_cleanup_activity_clean"),
            crate::language::text(language, "nav_cleanup"),
        );
        activity.progress(
            crate::language::text(language, "kudu_system_cleanup_activity_stage"),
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
                    let receipt =
                        new_cleanup_receipt(&selected_items, &execution, found, None, started_at);
                    let saved = history.record_cleanup_receipt(receipt);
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
        self.error = None;
        self.notice = None;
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

fn platform_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "macOS"
    } else if cfg!(target_os = "linux") {
        "Linux"
    } else {
        "POSIX"
    }
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}
