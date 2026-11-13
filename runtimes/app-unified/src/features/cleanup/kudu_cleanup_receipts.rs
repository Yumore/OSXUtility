use crate::kudu_history_share_panel::KuduHistorySharePanel;
use app_core::kudu_history::{
    CleanupOutcome, CleanupReceipt, CleanupReceiptDetailsPage, KuduHistoryProvider,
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
    cleaner: Arc<app_platform_windows::WindowsKuduSystemCleaner>,
    history: Arc<app_platform_windows::WindowsKuduHistory>,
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
        cleaner: Arc<app_platform_windows::WindowsKuduSystemCleaner>,
        history: Arc<app_platform_windows::WindowsKuduHistory>,
    ) -> Self {
        Self {
            cleaner,
            history,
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
        other_busy: bool,
        share_panel: &mut KuduHistorySharePanel,
    ) {
        self.poll(ui.ctx(), share_panel);
        if !self.loaded && self.load_receiver.is_none() {
            self.start_load();
        }

        ui.label("Review cleanup receipts, inspect item outcomes, retry eligible failures, or export a receipt as JSON.");
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !self.busy() && !other_busy,
                    egui::Button::new("Refresh receipts"),
                )
                .clicked()
            {
                self.loaded = false;
                self.start_load();
            }
            if ui
                .add_enabled(
                    !self.busy() && !other_busy,
                    egui::Button::new("Share cleanup history"),
                )
                .clicked()
            {
                self.start_share_history();
            }
            if ui
                .add_enabled(
                    !self.busy() && !other_busy,
                    egui::Button::new("Clear all receipts…"),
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
                "Clearing removes the receipt index and detail files and cannot be undone.",
            );
            ui.checkbox(
                &mut self.clear_confirmed,
                "I understand and want to clear every cleanup receipt",
            );
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        self.clear_confirmed && !self.busy() && !other_busy,
                        egui::Button::new("Confirm clear receipts"),
                    )
                    .clicked()
                {
                    self.start_clear();
                }
                if ui.button("Cancel").clicked() {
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
            crate::loading(ui, "Loading cleanup receipts...");
        }
        if self.details_receiver.is_some() {
            crate::loading(ui, "Loading receipt details...");
        }
        if self.clear_receiver.is_some() {
            crate::loading(ui, "Clearing cleanup receipts...");
        }
        if self.retry_receiver.is_some() {
            crate::loading(ui, "Revalidating and retrying failed cleanup items...");
        }
        if self.export_receiver.is_some() {
            crate::loading(ui, "Exporting cleanup receipt...");
        }
        if self.share_history_receiver.is_some() {
            crate::loading(ui, "Preparing shareable cleanup history...");
        }
        if self.loaded && self.receipts.is_empty() && self.load_receiver.is_none() {
            ui.label("No cleanup receipts have been recorded.");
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
                        "Needs review"
                    } else {
                        "Complete"
                    };
                    let category_names = receipt
                        .categories
                        .iter()
                        .map(|category| category.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    let origin = match receipt.origin {
                        app_core::kudu_history::DeletionOrigin::Local => "Local",
                        app_core::kudu_history::DeletionOrigin::Cloud => "Cloud",
                        app_core::kudu_history::DeletionOrigin::Cli => "CLI",
                    };
                    let button = egui::Button::new(format!(
                        "{}\n{} · {} · {}\nRecovered {} · {}",
                        receipt.started_at,
                        category_names,
                        state,
                        origin,
                        format_bytes(receipt.removed_bytes),
                        receipt.id,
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
                    self.show_receipt_details(ui, theme, other_busy, &receipt);
                } else if self.loaded && self.receipts.is_empty() {
                    ui.label("There is no receipt to show.");
                } else {
                    ui.label("Select a receipt to view its details.");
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
        other_busy: bool,
        receipt: &CleanupReceipt,
    ) {
        crate::material_card(ui, theme, |ui| {
            ui.heading("Cleanup receipt");
            ui.label(format!(
                "Started {} · completed {}",
                receipt.started_at, receipt.completed_at
            ));
            ui.label(format!(
                "Found {} · unselected {} · selected {} · attempted {}",
                optional_count(receipt.found),
                optional_count(receipt.unselected),
                receipt.selected,
                receipt.attempted,
            ));
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Deleted {}", receipt.deleted));
                ui.label(format!("Skipped {}", receipt.skipped));
                ui.colored_label(app_material::error(), format!("Failed {}", receipt.failed));
            });
            ui.label(format!(
                "Selected {} · recovered {} · unknown-size items {}",
                format_bytes(receipt.selected_bytes),
                format_bytes(receipt.removed_bytes),
                receipt.unknown_size_items,
            ));
            if let Some(parent_id) = &receipt.parent_id {
                ui.small(format!("Retry of receipt {parent_id}"));
            }
            let retryable = self.cleaner.cleanup_receipt_retryable_count(&receipt.id);
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "Retryable failures: {retryable} (session expires after 30 minutes)"
                ));
                if ui
                    .add_enabled(
                        retryable > 0 && !self.busy() && !other_busy,
                        egui::Button::new("Retry failed items…"),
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
                    "Each item will be checked again against the active scan session, exclusions, modification time, and file identity before retrying.",
                );
                ui.checkbox(
                    &mut self.retry_confirmed,
                    "I confirm retrying these failed cleanup items",
                );
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            self.retry_confirmed && !self.busy() && !other_busy,
                            egui::Button::new("Confirm retry"),
                        )
                        .clicked()
                    {
                        self.start_retry(receipt.id.clone());
                    }
                    if ui.button("Cancel").clicked() {
                        self.retry_confirm_id = None;
                        self.retry_confirmed = false;
                    }
                });
            }
            if !receipt.path_logging {
                ui.small("File paths were not recorded in this receipt.");
            }
            for reason in &receipt.reasons {
                ui.small(format!("{}: {} items", reason.reason, reason.count));
            }
            for volume in &receipt.volume_changes {
                let direction = if volume.delta < 0 {
                    "decreased by"
                } else {
                    "increased by"
                };
                ui.small(format!(
                    "Available space on {} {direction} {}",
                    volume.volume,
                    format_bytes(volume.delta.unsigned_abs()),
                ));
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.busy() && !other_busy,
                        egui::Button::new("Export JSON…"),
                    )
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("JSON", &["json"])
                        .set_file_name("kudu-cleanup-receipt.json")
                        .save_file()
                    {
                        self.start_export(receipt.id.clone(), path);
                    }
                }
                ui.label(format!(
                    "Details {} / {}",
                    self.details.items.len(),
                    self.details.total
                ));
            });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        self.page > 0 && self.details_receiver.is_none(),
                        egui::Button::new("Previous page"),
                    )
                    .clicked()
                {
                    self.page -= 1;
                    self.start_details();
                }
                let page_count = self.details.total.div_ceil(DETAILS_PAGE_SIZE).max(1);
                ui.label(format!("Page {} of {page_count}", self.page + 1));
                if ui
                    .add_enabled(
                        (self.page + 1) * DETAILS_PAGE_SIZE < self.details.total
                            && self.details_receiver.is_none(),
                        egui::Button::new("Next page"),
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
                    ui.strong("Item");
                    ui.strong("Outcome");
                    ui.strong("Reason");
                    ui.strong("Recovered");
                    ui.end_row();
                    for item in &self.details.items {
                        ui.label(if receipt.path_logging {
                            item.path.as_deref().unwrap_or(&item.category)
                        } else {
                            &item.category
                        });
                        ui.label(match item.outcome {
                            CleanupOutcome::Deleted => "Deleted",
                            CleanupOutcome::Skipped => "Skipped",
                            CleanupOutcome::Failed => "Failed",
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
                    format!(
                        "{} receipt detail items were truncated.",
                        receipt.details_truncated
                    ),
                );
            }
        });
    }

    fn start_share_history(&mut self) {
        if self.busy() {
            return;
        }
        let history = Arc::clone(&self.history);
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

    fn poll(&mut self, context: &egui::Context, share_panel: &mut KuduHistorySharePanel) {
        if let Some(result) = take_result(&mut self.share_history_receiver) {
            match result {
                Ok(data) if data.can_share() => {
                    share_panel.open_history(data, context);
                    self.share_message = None;
                }
                Ok(_) => {
                    self.share_message = Some(Ok(
                        "No completed cleanup history is available to share.".to_owned(),
                    ));
                }
                Err(error) => {
                    self.share_message = Some(Err(error));
                }
            }
        }
        if let Some(result) = take_result(&mut self.load_receiver) {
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
        if let Some(result) = take_result(&mut self.details_receiver) {
            match result {
                Ok(details) => self.details = details,
                Err(error) => self.error = Some(error),
            }
        }
        if let Some(result) = take_result(&mut self.clear_receiver) {
            match result {
                Ok(()) => {
                    self.cleaner.clear_cleanup_receipt_retries();
                    self.receipts.clear();
                    self.selected_id = None;
                    self.details = CleanupReceiptDetailsPage::default();
                    self.loaded = true;
                    self.notice = Some("Cleanup receipts cleared.".to_owned());
                    self.history_events.push((
                        "Clear Kudu Cleanup Receipts".to_owned(),
                        "Windows".to_owned(),
                        "Cleanup receipt index and detail files were cleared.".to_owned(),
                    ));
                }
                Err(error) => {
                    self.history_events.push((
                        "Clear Kudu Cleanup Receipts".to_owned(),
                        "Windows".to_owned(),
                        format!("Failed to clear cleanup receipts: {error}"),
                    ));
                    self.error = Some(error);
                }
            }
        }
        if let Some(result) = take_result(&mut self.retry_receiver) {
            match result {
                Ok((execution, receipt)) => {
                    self.history_events.push((
                        "Kudu Application Cache Cleanup Retry".to_owned(),
                        "Windows".to_owned(),
                        format!(
                            "Retried {} items; {} succeeded and {} failed.",
                            execution.recycled_ids.len() + execution.failed.len(),
                            execution.recycled_ids.len(),
                            execution.failed.len()
                        ),
                    ));
                    match &receipt {
                        Ok(receipt) => {
                            self.selected_id = Some(receipt.id.clone());
                            self.page = 0;
                            self.notice = Some(format!("Retry receipt saved: {}", receipt.id));
                            self.loaded = false;
                            self.start_load();
                        }
                        Err(error) => {
                            self.error = Some(format!(
                                "Retry completed, but its receipt could not be saved: {error}"
                            ));
                        }
                    }
                    self.retry_results.push((execution, receipt));
                }
                Err(error) => {
                    self.history_events.push((
                        "Kudu Application Cache Cleanup Retry".to_owned(),
                        "Windows".to_owned(),
                        format!("Cleanup retry failed: {error}"),
                    ));
                    self.error = Some(error);
                }
            }
        }
        if let Some(result) = take_result(&mut self.export_receiver) {
            match result {
                Ok(id) => {
                    self.history_events.push((
                        "Export Kudu Cleanup Receipt".to_owned(),
                        "Windows".to_owned(),
                        format!("Receipt {id} was exported as JSON."),
                    ));
                    self.notice = Some("Cleanup receipt exported as JSON.".to_owned());
                }
                Err(error) => {
                    self.history_events.push((
                        "Export Kudu Cleanup Receipt".to_owned(),
                        "Windows".to_owned(),
                        format!("Cleanup receipt export failed: {error}"),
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

fn take_result<T>(receiver: &mut Option<Receiver<Result<T, String>>>) -> Option<Result<T, String>> {
    let result = receiver.as_ref().map(Receiver::try_recv);
    match result {
        Some(Ok(result)) => {
            *receiver = None;
            Some(result)
        }
        Some(Err(mpsc::TryRecvError::Disconnected)) => {
            *receiver = None;
            Some(Err(
                "The background cleanup receipt task stopped unexpectedly.".to_owned(),
            ))
        }
        Some(Err(mpsc::TryRecvError::Empty)) | None => None,
    }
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
