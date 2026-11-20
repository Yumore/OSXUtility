use crate::kudu_history_share_panel::KuduHistorySharePanel;
use app_core::kudu_history::{
    CleanupOutcome, CleanupReceipt, CleanupReceiptDetailsPage, KuduCleanupReceiptStore,
    KuduHistoryProvider,
};
use app_core::kudu_history_share::{share_cleanup_activity, CleanupShareData};
use app_core::kudu_system_cleaner::{KuduSystemCleanExecutionResult, KuduSystemCleanerProvider};
use app_material::ThemeMode;
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::SystemTime;

const DETAILS_PAGE_SIZE: usize = 50;

type ReceiptLoad = Receiver<Result<Vec<CleanupReceipt>, String>>;
type DetailsLoad = Receiver<Result<CleanupReceiptDetailsPage, String>>;
type ClearResult = Receiver<Result<(), String>>;
type RetryResult = Receiver<
    Result<
        (
            KuduSystemCleanExecutionResult,
            Result<CleanupReceipt, String>,
        ),
        String,
    >,
>;
type ExportResult = Receiver<Result<String, String>>;
type ShareHistoryLoad = Receiver<Result<CleanupShareData, String>>;

pub(super) struct KuduCleanupReceiptsPanel {
    cleaner: Arc<dyn KuduSystemCleanerProvider>,
    history: Arc<dyn KuduCleanupReceiptStore>,
    share_history_provider: Option<Arc<dyn KuduHistoryProvider>>,
    receipts: Vec<CleanupReceipt>,
    selected_id: Option<String>,
    details: CleanupReceiptDetailsPage,
    page: usize,
    loaded: bool,
    load_receiver: Option<ReceiptLoad>,
    details_receiver: Option<DetailsLoad>,
    clear_receiver: Option<ClearResult>,
    retry_receiver: Option<RetryResult>,
    export_receiver: Option<ExportResult>,
    confirm_clear: bool,
    clear_confirmed: bool,
    retry_confirm_id: Option<String>,
    retry_confirmed: bool,
    error: Option<String>,
    notice: Option<String>,
    share_history_receiver: Option<ShareHistoryLoad>,
    share_message: Option<Result<String, String>>,
    history_events: Vec<(String, String, String)>,
    retry_results: Vec<(
        KuduSystemCleanExecutionResult,
        Result<CleanupReceipt, String>,
    )>,
}

impl KuduCleanupReceiptsPanel {
    pub(super) fn new(
        cleaner: Arc<dyn KuduSystemCleanerProvider>,
        history: Arc<dyn KuduCleanupReceiptStore>,
        share_history_provider: Option<Arc<dyn KuduHistoryProvider>>,
    ) -> Self {
        Self {
            cleaner,
            history,
            share_history_provider,
            receipts: Vec::new(),
            selected_id: None,
            details: CleanupReceiptDetailsPage::default(),
            page: 0,
            loaded: false,
            load_receiver: None,
            details_receiver: None,
            clear_receiver: None,
            retry_receiver: None,
            export_receiver: None,
            confirm_clear: false,
            clear_confirmed: false,
            retry_confirm_id: None,
            retry_confirmed: false,
            error: None,
            notice: None,
            share_history_receiver: None,
            share_message: None,
            history_events: Vec::new(),
            retry_results: Vec::new(),
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.load_receiver.is_some()
            || self.details_receiver.is_some()
            || self.clear_receiver.is_some()
            || self.retry_receiver.is_some()
            || self.export_receiver.is_some()
            || self.share_history_receiver.is_some()
    }

    pub(super) fn invalidate(&mut self) {
        self.loaded = false;
    }

    pub(super) fn take_history_event(&mut self) -> Option<(String, String, String)> {
        if self.history_events.is_empty() {
            None
        } else {
            Some(self.history_events.remove(0))
        }
    }

    pub(super) fn take_retry_result(
        &mut self,
    ) -> Option<(
        KuduSystemCleanExecutionResult,
        Result<CleanupReceipt, String>,
    )> {
        if self.retry_results.is_empty() {
            None
        } else {
            Some(self.retry_results.remove(0))
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        other_busy: bool,
        share_panel: &mut KuduHistorySharePanel,
    ) {
        self.poll(ui.ctx(), share_panel, language);
        if !self.loaded && self.load_receiver.is_none() {
            self.start_load();
        }

        let text = |key| crate::language::text(language, key);
        ui.label(text("cleanup_receipts_description"));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !self.busy() && !other_busy,
                    egui::Button::new(text("cleanup_receipts_refresh")),
                )
                .clicked()
            {
                self.loaded = false;
                self.start_load();
            }
            if self.share_history_provider.is_some() {
                if ui
                    .add_enabled(
                        !self.busy() && !other_busy,
                        egui::Button::new(text("cleanup_receipts_share_history")),
                    )
                    .clicked()
                {
                    self.start_share_history();
                }
            }
            if ui
                .add_enabled(
                    !self.busy() && !other_busy,
                    egui::Button::new(text("cleanup_receipts_clear_all")),
                )
                .clicked()
            {
                self.confirm_clear = true;
                self.clear_confirmed = false;
            }
        });
        if self.confirm_clear {
            ui.colored_label(
                app_material::warning(),
                text("cleanup_receipts_clear_warning"),
            );
            ui.checkbox(
                &mut self.clear_confirmed,
                text("cleanup_receipts_clear_acknowledgement"),
            );
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        self.clear_confirmed && !self.busy() && !other_busy,
                        egui::Button::new(text("cleanup_receipts_confirm_clear")),
                    )
                    .clicked()
                {
                    self.start_clear();
                }
                if ui.button(text("cleanup_receipts_cancel")).clicked() {
                    self.confirm_clear = false;
                    self.clear_confirmed = false;
                }
            });
        }
        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(notice) = &self.notice {
            ui.colored_label(app_material::success(), notice);
        }
        if let Some(message) = &self.share_message {
            match message {
                Ok(message) => ui.colored_label(app_material::warning(), message),
                Err(error) => ui.colored_label(app_material::error(), error),
            };
        }
        if self.load_receiver.is_some() {
            crate::loading(ui, text("cleanup_receipts_loading_receipts"));
        }
        if self.details_receiver.is_some() {
            crate::loading(ui, text("cleanup_receipts_loading_details"));
        }
        if self.clear_receiver.is_some() {
            crate::loading(ui, text("cleanup_receipts_clearing_receipts"));
        }
        if self.retry_receiver.is_some() {
            crate::loading(ui, text("cleanup_receipts_retrying_items"));
        }
        if self.export_receiver.is_some() {
            crate::loading(ui, text("cleanup_receipts_exporting"));
        }
        if self.share_history_receiver.is_some() {
            crate::loading(ui, text("cleanup_receipts_preparing_share"));
        }
        if self.loaded && self.receipts.is_empty() && self.load_receiver.is_none() {
            ui.label(text("cleanup_receipts_empty"));
        }

        let selected = self
            .selected_id
            .as_ref()
            .and_then(|id| self.receipts.iter().find(|receipt| &receipt.id == id))
            .cloned();
        let mut selected_by_click = None;
        ui.columns(2, |columns| {
            egui::ScrollArea::vertical().show(&mut columns[0], |ui| {
                for receipt in &self.receipts {
                    let is_selected = self.selected_id.as_deref() == Some(receipt.id.as_str());
                    let state = if receipt.failed > 0 || receipt.skipped > 0 {
                        text("cleanup_receipts_state_review")
                    } else {
                        text("cleanup_receipts_state_complete")
                    };
                    let category_names = receipt
                        .categories
                        .iter()
                        .map(|category| category.name.as_str())
                        .collect::<Vec<_>>()
                        .join(text("cleanup_receipts_category_separator"));
                    let origin = match receipt.origin {
                        app_core::kudu_history::DeletionOrigin::Local => {
                            text("cleanup_receipts_origin_local")
                        }
                        app_core::kudu_history::DeletionOrigin::Cloud => {
                            text("cleanup_receipts_origin_cloud")
                        }
                        app_core::kudu_history::DeletionOrigin::Cli => {
                            text("cleanup_receipts_origin_cli")
                        }
                    };
                    let button = egui::Button::new(receipt_text(
                        language,
                        "cleanup_receipts_list_item",
                        &[
                            ("started", receipt.started_at.clone()),
                            ("categories", category_names),
                            ("state", state.to_owned()),
                            ("origin", origin.to_owned()),
                            ("recovered", format_bytes(receipt.removed_bytes)),
                            ("id", receipt.id.clone()),
                        ],
                    ))
                    .selected(is_selected);
                    if ui
                        .add_enabled(!self.busy() && !other_busy, button)
                        .clicked()
                    {
                        selected_by_click = Some(receipt.id.clone());
                    }
                }
            });
            egui::ScrollArea::vertical().show(&mut columns[1], |ui| {
                if let Some(receipt) = selected {
                    self.show_receipt_details(ui, theme, language, other_busy, &receipt);
                } else if self.loaded && self.receipts.is_empty() {
                    ui.label(text("cleanup_receipts_none_to_show"));
                } else {
                    ui.label(text("cleanup_receipts_select_prompt"));
                }
            });
        });
        if let Some(id) = selected_by_click {
            self.selected_id = Some(id);
            self.page = 0;
            self.details = CleanupReceiptDetailsPage::default();
            self.start_details();
        }
    }

    fn show_receipt_details(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        other_busy: bool,
        receipt: &CleanupReceipt,
    ) {
        let text = |key| crate::language::text(language, key);
        crate::material_card(ui, theme, |ui| {
            ui.heading(text("cleanup_receipts_detail_title"));
            ui.label(receipt_text(
                language,
                "cleanup_receipts_started_completed",
                &[
                    ("started", receipt.started_at.clone()),
                    ("completed", receipt.completed_at.clone()),
                ],
            ));
            ui.label(receipt_text(
                language,
                "cleanup_receipts_item_counts",
                &[
                    ("found", optional_count(receipt.found)),
                    ("unselected", optional_count(receipt.unselected)),
                    ("selected", receipt.selected.to_string()),
                    ("attempted", receipt.attempted.to_string()),
                ],
            ));
            ui.horizontal_wrapped(|ui| {
                ui.label(receipt_text(
                    language,
                    "cleanup_receipts_deleted_count",
                    &[("count", receipt.deleted.to_string())],
                ));
                ui.label(receipt_text(
                    language,
                    "cleanup_receipts_skipped_count",
                    &[("count", receipt.skipped.to_string())],
                ));
                ui.colored_label(
                    app_material::error(),
                    receipt_text(
                        language,
                        "cleanup_receipts_failed_count",
                        &[("count", receipt.failed.to_string())],
                    ),
                );
            });
            ui.label(receipt_text(
                language,
                "cleanup_receipts_size_summary",
                &[
                    ("selected", format_bytes(receipt.selected_bytes)),
                    ("recovered", format_bytes(receipt.removed_bytes)),
                    ("unknown", receipt.unknown_size_items.to_string()),
                ],
            ));
            if let Some(parent_id) = &receipt.parent_id {
                ui.small(receipt_text(
                    language,
                    "cleanup_receipts_retry_of",
                    &[("id", parent_id.clone())],
                ));
            }
            let retryable = self.cleaner.cleanup_receipt_retryable_count(&receipt.id);
            ui.horizontal_wrapped(|ui| {
                ui.label(receipt_text(
                    language,
                    "cleanup_receipts_retryable_count",
                    &[("count", retryable.to_string())],
                ));
                if ui
                    .add_enabled(
                        retryable > 0 && !self.busy() && !other_busy,
                        egui::Button::new(text("cleanup_receipts_retry_failed")),
                    )
                    .clicked()
                {
                    self.retry_confirm_id = Some(receipt.id.clone());
                    self.retry_confirmed = false;
                }
            });
            if self.retry_confirm_id.as_deref() == Some(receipt.id.as_str()) {
                ui.colored_label(
                    app_material::warning(),
                    text("cleanup_receipts_retry_warning"),
                );
                ui.checkbox(
                    &mut self.retry_confirmed,
                    text("cleanup_receipts_retry_acknowledgement"),
                );
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            self.retry_confirmed && !self.busy() && !other_busy,
                            egui::Button::new(text("cleanup_receipts_confirm_retry")),
                        )
                        .clicked()
                    {
                        self.start_retry(receipt.id.clone());
                    }
                    if ui.button(text("cleanup_receipts_cancel")).clicked() {
                        self.retry_confirm_id = None;
                        self.retry_confirmed = false;
                    }
                });
            }
            if !receipt.path_logging {
                ui.small(text("cleanup_receipts_paths_not_recorded"));
            }
            for reason in &receipt.reasons {
                ui.small(receipt_text(
                    language,
                    "cleanup_receipts_reason_count",
                    &[
                        ("reason", reason.reason.clone()),
                        ("count", reason.count.to_string()),
                    ],
                ));
            }
            for volume in &receipt.volume_changes {
                let direction = if volume.delta < 0 {
                    text("cleanup_receipts_decreased_by")
                } else {
                    text("cleanup_receipts_increased_by")
                };
                ui.small(receipt_text(
                    language,
                    "cleanup_receipts_volume_change",
                    &[
                        ("volume", volume.volume.clone()),
                        ("direction", direction.to_owned()),
                        ("amount", format_bytes(volume.delta.unsigned_abs())),
                    ],
                ));
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.busy() && !other_busy,
                        egui::Button::new(text("cleanup_receipts_export_json")),
                    )
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter(text("cleanup_receipts_json_filter"), &["json"])
                        .set_file_name("kudu-cleanup-receipt.json")
                        .save_file()
                    {
                        self.start_export(receipt.id.clone(), path);
                    }
                }
                ui.label(receipt_text(
                    language,
                    "cleanup_receipts_details_count",
                    &[
                        ("visible", self.details.items.len().to_string()),
                        ("total", self.details.total.to_string()),
                    ],
                ));
            });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        self.page > 0 && self.details_receiver.is_none(),
                        egui::Button::new(text("cleanup_receipts_previous_page")),
                    )
                    .clicked()
                {
                    self.page -= 1;
                    self.start_details();
                }
                let page_count = self.details.total.div_ceil(DETAILS_PAGE_SIZE).max(1);
                ui.label(receipt_text(
                    language,
                    "cleanup_receipts_page_count",
                    &[
                        ("current", (self.page + 1).to_string()),
                        ("total", page_count.to_string()),
                    ],
                ));
                if ui
                    .add_enabled(
                        (self.page + 1) * DETAILS_PAGE_SIZE < self.details.total
                            && self.details_receiver.is_none(),
                        egui::Button::new(text("cleanup_receipts_next_page")),
                    )
                    .clicked()
                {
                    self.page += 1;
                    self.start_details();
                }
            });
            egui::Grid::new("unified_kudu_cleanup_receipt_items")
                .striped(true)
                .show(ui, |ui| {
                    ui.strong(text("cleanup_receipts_column_item"));
                    ui.strong(text("cleanup_receipts_column_outcome"));
                    ui.strong(text("cleanup_receipts_column_reason"));
                    ui.strong(text("cleanup_receipts_column_recovered"));
                    ui.end_row();
                    for item in &self.details.items {
                        ui.label(if receipt.path_logging {
                            item.path.as_deref().unwrap_or(&item.category)
                        } else {
                            &item.category
                        });
                        ui.label(match item.outcome {
                            CleanupOutcome::Deleted => text("cleanup_receipts_outcome_deleted"),
                            CleanupOutcome::Skipped => text("cleanup_receipts_outcome_skipped"),
                            CleanupOutcome::Failed => text("cleanup_receipts_outcome_failed"),
                        });
                        ui.label(if item.reason.is_empty() {
                            "—"
                        } else {
                            &item.reason
                        });
                        ui.label(format_bytes(item.removed_bytes));
                        ui.end_row();
                    }
                });
            if receipt.details_truncated > 0 {
                ui.colored_label(
                    app_material::warning(),
                    receipt_text(
                        language,
                        "cleanup_receipts_truncated_details",
                        &[("count", receipt.details_truncated.to_string())],
                    ),
                );
            }
        });
    }

    fn start_share_history(&mut self) {
        if self.busy() {
            return;
        }
        let Some(history) = self.share_history_provider.as_ref().map(Arc::clone) else {
            return;
        };
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = history.load().and_then(|entries| {
                history
                    .load_cleanup_receipts()
                    .map(|receipts| share_cleanup_activity(&entries, &receipts))
            });
            let _ = sender.send(result);
        });
        self.share_history_receiver = Some(receiver);
        self.share_message = None;
    }

    fn start_load(&mut self) {
        if self.load_receiver.is_some() {
            return;
        }
        let history = Arc::clone(&self.history);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(history.load_cleanup_receipts());
        });
        self.load_receiver = Some(receiver);
        self.error = None;
    }

    fn start_details(&mut self) {
        let Some(id) = self.selected_id.clone() else {
            self.details = CleanupReceiptDetailsPage::default();
            return;
        };
        if self.details_receiver.is_some() {
            return;
        }
        let history = Arc::clone(&self.history);
        let page = self.page;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(history.load_cleanup_receipt_details(&id, page));
        });
        self.details_receiver = Some(receiver);
        self.error = None;
    }

    fn start_clear(&mut self) {
        if !self.clear_confirmed || self.clear_receiver.is_some() {
            return;
        }
        let history = Arc::clone(&self.history);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(history.clear_cleanup_receipts(true));
        });
        self.clear_receiver = Some(receiver);
        self.confirm_clear = false;
        self.clear_confirmed = false;
        self.error = None;
        self.notice = None;
    }

    fn start_retry(&mut self, receipt_id: String) {
        if !self.retry_confirmed || self.retry_receiver.is_some() {
            return;
        }
        let cleaner = Arc::clone(&self.cleaner);
        let history = Arc::clone(&self.history);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = cleaner
                .retry_cleanup_receipt(&receipt_id, true)
                .map(|retry| {
                    let failed_ids = retry
                        .execution
                        .failed
                        .iter()
                        .map(|(id, _)| id.clone())
                        .collect::<Vec<_>>();
                    let child = app_core::kudu_cleanup_receipt::new_cleanup_receipt(
                        &retry.items,
                        &retry.execution,
                        retry.items.len(),
                        Some(receipt_id),
                        SystemTime::now(),
                    );
                    let receipt = history.record_cleanup_receipt(child);
                    if let Ok(receipt) = &receipt {
                        cleaner.cache_failed_cleanup_receipt(
                            &receipt.id,
                            &retry.scan_id,
                            &failed_ids,
                        );
                    }
                    (retry.execution, receipt)
                });
            let _ = sender.send(result);
        });
        self.retry_receiver = Some(receiver);
        self.retry_confirm_id = None;
        self.retry_confirmed = false;
        self.error = None;
        self.notice = None;
    }

    fn start_export(&mut self, id: String, path: PathBuf) {
        let history = Arc::clone(&self.history);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = history.export_cleanup_receipt(&id, &path).map(|()| id);
            let _ = sender.send(result);
        });
        self.export_receiver = Some(receiver);
        self.error = None;
        self.notice = None;
    }

    fn poll(
        &mut self,
        context: &egui::Context,
        share_panel: &mut KuduHistorySharePanel,
        language: crate::language::Language,
    ) {
        if let Some(result) = take_result(&mut self.share_history_receiver, language) {
            match result {
                Ok(data) if data.can_share() => {
                    share_panel.open_history(data, context);
                    self.share_message = None;
                }
                Ok(_) => {
                    self.share_message = Some(Ok(crate::language::text(
                        language,
                        "cleanup_receipts_share_unavailable",
                    )
                    .to_owned()));
                }
                Err(error) => {
                    self.share_message = Some(Err(error));
                }
            }
        }
        if let Some(result) = take_result(&mut self.load_receiver, language) {
            match result {
                Ok(receipts) => {
                    self.loaded = true;
                    self.selected_id = self
                        .selected_id
                        .as_ref()
                        .filter(|id| receipts.iter().any(|receipt| &receipt.id == *id))
                        .cloned()
                        .or_else(|| receipts.first().map(|receipt| receipt.id.clone()));
                    self.receipts = receipts;
                    self.page = 0;
                    self.details = CleanupReceiptDetailsPage::default();
                    self.start_details();
                }
                Err(error) => {
                    self.loaded = true;
                    self.error = Some(error);
                }
            }
        }
        if let Some(result) = take_result(&mut self.details_receiver, language) {
            match result {
                Ok(details) => self.details = details,
                Err(error) => self.error = Some(error),
            }
        }
        if let Some(result) = take_result(&mut self.clear_receiver, language) {
            match result {
                Ok(()) => {
                    self.cleaner.clear_cleanup_receipt_retries();
                    self.receipts.clear();
                    self.selected_id = None;
                    self.details = CleanupReceiptDetailsPage::default();
                    self.loaded = true;
                    self.notice = Some(
                        crate::language::text(language, "cleanup_receipts_cleared_notice")
                            .to_owned(),
                    );
                    self.history_events.push(receipt_history_event(
                        language,
                        "cleanup_receipts_history_clear_action",
                        "cleanup_receipts_history_clear_success",
                        &[],
                    ));
                }
                Err(error) => {
                    self.history_events.push(receipt_history_event(
                        language,
                        "cleanup_receipts_history_clear_action",
                        "cleanup_receipts_history_clear_failure",
                        &[("detail", error.clone())],
                    ));
                    self.error = Some(error);
                }
            }
        }
        if let Some(result) = take_result(&mut self.retry_receiver, language) {
            match result {
                Ok((execution, receipt)) => {
                    self.history_events.push(receipt_history_event(
                        language,
                        "cleanup_receipts_history_retry_action",
                        "cleanup_receipts_history_retry_summary",
                        &[
                            (
                                "attempted",
                                (execution.recycled_ids.len() + execution.failed.len()).to_string(),
                            ),
                            ("succeeded", execution.recycled_ids.len().to_string()),
                            ("failed", execution.failed.len().to_string()),
                        ],
                    ));
                    match &receipt {
                        Ok(receipt) => {
                            self.selected_id = Some(receipt.id.clone());
                            self.page = 0;
                            self.notice = Some(receipt_text(
                                language,
                                "cleanup_receipts_retry_saved_notice",
                                &[("id", receipt.id.clone())],
                            ));
                            self.loaded = false;
                            self.start_load();
                        }
                        Err(error) => {
                            self.error = Some(receipt_text(
                                language,
                                "cleanup_receipts_retry_receipt_error",
                                &[("detail", error.clone())],
                            ));
                        }
                    }
                    self.retry_results.push((execution, receipt));
                }
                Err(error) => {
                    self.history_events.push(receipt_history_event(
                        language,
                        "cleanup_receipts_history_retry_action",
                        "cleanup_receipts_history_retry_failure",
                        &[("detail", error.clone())],
                    ));
                    self.error = Some(error);
                }
            }
        }
        if let Some(result) = take_result(&mut self.export_receiver, language) {
            match result {
                Ok(id) => {
                    self.history_events.push(receipt_history_event(
                        language,
                        "cleanup_receipts_history_export_action",
                        "cleanup_receipts_history_export_success",
                        &[("id", id)],
                    ));
                    self.notice = Some(
                        crate::language::text(language, "cleanup_receipts_exported_notice")
                            .to_owned(),
                    );
                }
                Err(error) => {
                    self.history_events.push(receipt_history_event(
                        language,
                        "cleanup_receipts_history_export_action",
                        "cleanup_receipts_history_export_failure",
                        &[("detail", error.clone())],
                    ));
                    self.error = Some(error);
                }
            }
        }
        if self.busy() {
            context.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
}

fn take_result<T>(
    receiver: &mut Option<Receiver<Result<T, String>>>,
    language: crate::language::Language,
) -> Option<Result<T, String>> {
    let result = receiver.as_ref().map(Receiver::try_recv);
    match result {
        Some(Ok(result)) => {
            *receiver = None;
            Some(result)
        }
        Some(Err(mpsc::TryRecvError::Disconnected)) => {
            *receiver = None;
            Some(Err(crate::language::text(
                language,
                "cleanup_receipts_worker_stopped",
            )
            .to_owned()))
        }
        Some(Err(mpsc::TryRecvError::Empty)) | None => None,
    }
}

fn receipt_history_event(
    language: crate::language::Language,
    action_key: &str,
    detail_key: &str,
    values: &[(&str, String)],
) -> (String, String, String) {
    (
        crate::language::text(language, action_key).to_owned(),
        crate::language::text(language, "cleanup_receipts_history_target").to_owned(),
        receipt_text(language, detail_key, values),
    )
}

fn receipt_text(
    language: crate::language::Language,
    key: &str,
    values: &[(&str, String)],
) -> String {
    let template = crate::language::text(language, key);
    let mut rendered = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        rendered.push_str(&rest[..open]);
        rest = &rest[open..];
        let Some(close) = rest.find('}') else {
            rendered.push_str(rest);
            return rendered;
        };
        let name = &rest[1..close];
        if let Some((_, replacement)) = values.iter().find(|(candidate, _)| *candidate == name) {
            rendered.push_str(replacement);
        } else {
            rendered.push_str(&rest[..=close]);
        }
        rest = &rest[close + 1..];
    }
    rendered.push_str(rest);
    rendered
}

fn optional_count(value: Option<u64>) -> String {
    value.map_or_else(|| "—".to_owned(), |value| value.to_string())
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}
