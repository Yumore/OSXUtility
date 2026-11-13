use crate::material_card;
use app_core::kudu_leftovers::{
    KuduLeftoverItem, KuduLeftoversCleanResult, KuduLeftoversCleaner, KuduLeftoversScanResult,
    KuduLeftoversScanner,
};
use app_material::ThemeMode;
use eframe::egui;
use std::collections::BTreeSet;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Operation {
    Scan,
    Clean,
}

enum WorkerMessage {
    Scan(Result<KuduLeftoversScanResult, String>),
    Clean(Result<KuduLeftoversCleanResult, String>),
}

/// Reviews and safely recycles candidate directories left by uninstalled software.
pub(super) struct KuduLeftoversPanel {
    scanner: Arc<dyn KuduLeftoversScanner>,
    cleaner: Arc<dyn KuduLeftoversCleaner>,
    scan: Option<KuduLeftoversScanResult>,
    selected_ids: BTreeSet<String>,
    confirmation_open: bool,
    result: Option<KuduLeftoversCleanResult>,
    error: Option<String>,
    operation: Option<Operation>,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
}

impl KuduLeftoversPanel {
    pub(super) fn new(
        scanner: Arc<dyn KuduLeftoversScanner>,
        cleaner: Arc<dyn KuduLeftoversCleaner>,
    ) -> Self {
        Self {
            scanner,
            cleaner,
            scan: None,
            selected_ids: BTreeSet::new(),
            confirmation_open: false,
            result: None,
            error: None,
            operation: None,
            receiver: None,
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.operation.is_some()
    }

    pub(super) fn refresh_on_entry(&mut self) {
        if !self.is_busy() {
            self.start_scan();
        }
    }

    pub(super) fn poll(&mut self, context: &egui::Context) {
        self.poll_worker();
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, theme: ThemeMode, host_busy: bool) {
        self.poll(ui.ctx());
        material_card(ui, theme, |ui| {
            ui.label("This scan reads installed applications and refreshes local software-owner history to identify possible leftovers. Results are review candidates only; nothing is selected or cleaned automatically.");
            ui.colored_label(
                app_material::warning(),
                "Before cleanup, the provider rechecks the scan session, paths and file identities, then moves selected directories to the Windows Recycle Bin. It never deletes raw paths directly.",
            );

            let controls_busy = self.is_busy() || host_busy || self.confirmation_open;
            ui.horizontal(|ui| {
                let label = if self.scan.is_some() {
                    "Rescan leftovers"
                } else {
                    "Scan uninstall leftovers"
                };
                if ui
                    .add_enabled(!controls_busy, egui::Button::new(label))
                    .clicked()
                {
                    self.start_scan();
                }
                if let Some(scan) = &self.scan {
                    ui.label(format!(
                        "{} candidates · {} total",
                        scan.total_items,
                        format_size(scan.total_size)
                    ));
                }
                if !self.selected_ids.is_empty() {
                    ui.label(format!("{} selected", self.selected_ids.len()));
                }
            });

            if let Some(operation) = self.operation {
                crate::loading(
                    ui,
                    match operation {
                        Operation::Scan => "Scanning uninstall leftovers...",
                        Operation::Clean => "Moving selected folders to the Recycle Bin...",
                    },
                );
            }

            if let Some(error) = &self.error {
                ui.colored_label(app_material::error(), error);
            }

            if let Some(scan) = self.scan.clone() {
                if scan.results.is_empty() {
                    ui.label("No eligible uninstall leftovers were found.");
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("kudu_leftovers_candidates")
                        .max_height(420.0)
                        .show(ui, |ui| {
                            for category in &scan.results {
                                ui.separator();
                                ui.strong(format!(
                                    "{} · {} items · {}",
                                    category.subcategory,
                                    category.items.len(),
                                    format_size(category.total_size)
                                ));
                                for item in &category.items {
                                    self.render_candidate(ui, item, controls_busy);
                                }
                            }
                        });
                }

                if !self.selected_ids.is_empty() {
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(!controls_busy, egui::Button::new("Clear selection"))
                            .clicked()
                        {
                            self.selected_ids.clear();
                        }
                        if ui
                            .add_enabled(
                                !controls_busy && self.selected_count(&scan) > 0,
                                egui::Button::new("Review selected items..."),
                            )
                            .clicked()
                        {
                            self.confirmation_open = true;
                        }
                    });
                }
            }

            if let Some(result) = &self.result {
                ui.separator();
                ui.strong(format!(
                    "Recycle Bin operation complete: {} processed · {} skipped · about {} reclaimed",
                    result.files_deleted,
                    result.files_skipped,
                    format_size(result.total_cleaned)
                ));
                if result.needs_elevation {
                    ui.colored_label(
                        app_material::warning(),
                        "Some items require administrator privileges. Restart the app as administrator, rescan, and review them again.",
                    );
                }
                for item_error in &result.errors {
                    ui.colored_label(
                        app_material::error(),
                        format!("{}: {}", item_error.path, item_error.reason),
                    );
                }
            }
        });
        self.show_confirmation(ui.ctx(), host_busy);
    }

    fn render_candidate(&mut self, ui: &mut egui::Ui, item: &KuduLeftoverItem, busy: bool) {
        let mut selected = self.selected_ids.contains(&item.id);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!busy, egui::Checkbox::new(&mut selected, ""))
                .changed()
            {
                if selected {
                    self.selected_ids.insert(item.id.clone());
                } else {
                    self.selected_ids.remove(&item.id);
                }
                self.result = None;
                self.error = None;
            }
            ui.vertical(|ui| {
                ui.strong(format!("{} · {}", item.subcategory, format_size(item.size)));
                ui.label(format!("Path: {}", item.path));
                ui.small(format!(
                    "Last modified: {}",
                    format_unix_milliseconds(item.last_modified)
                ));
            });
        });
    }

    fn show_confirmation(&mut self, context: &egui::Context, host_busy: bool) {
        if !self.confirmation_open {
            return;
        }
        let selected = self
            .scan
            .as_ref()
            .map(|scan| selected_items(scan, &self.selected_ids))
            .unwrap_or_default();
        let selected_size = selected
            .iter()
            .fold(0_u64, |sum, item| sum.saturating_add(item.size));
        let mut open = self.confirmation_open;
        let mut cancel = false;
        let mut confirm = false;
        egui::Window::new("Confirm Recycle Bin cleanup")
            .collapsible(false)
            .resizable(true)
            .open(&mut open)
            .show(context, |ui| {
                ui.label(format!(
                    "Review {} candidates totalling {}. The provider rechecks each file identity before moving it.",
                    selected.len(),
                    format_size(selected_size)
                ));
                egui::ScrollArea::vertical()
                    .id_salt("kudu_leftovers_confirmation_paths")
                    .max_height(260.0)
                    .show(ui, |ui| {
                        for item in &selected {
                            ui.label(&item.path);
                        }
                    });
                ui.colored_label(
                    app_material::warning(),
                    "Confirmed folders go to the Windows Recycle Bin. The app does not directly delete their paths.",
                );
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !host_busy && !self.is_busy() && !selected.is_empty(),
                            egui::Button::new("Move to Recycle Bin"),
                        )
                        .clicked()
                    {
                        confirm = true;
                    }
                    if ui.button("Back").clicked() {
                        cancel = true;
                    }
                });
            });
        self.confirmation_open = open && !cancel && !confirm;
        if confirm {
            self.start_clean();
        }
    }

    fn selected_count(&self, scan: &KuduLeftoversScanResult) -> usize {
        selected_items(scan, &self.selected_ids).len()
    }

    fn start_scan(&mut self) {
        if self.is_busy() {
            return;
        }
        let scanner = Arc::clone(&self.scanner);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(WorkerMessage::Scan(scanner.scan()));
        });
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Scan);
        self.scan = None;
        self.selected_ids.clear();
        self.confirmation_open = false;
        self.result = None;
        self.error = None;
    }

    fn start_clean(&mut self) {
        if self.is_busy() {
            return;
        }
        let Some(scan) = self.scan.as_ref() else {
            self.error =
                Some("No valid scan result is available. Scan again before cleanup.".to_owned());
            return;
        };
        if scan.session_id.trim().is_empty() {
            self.error = Some("The scan session expired. Scan again before cleanup.".to_owned());
            self.scan = None;
            self.selected_ids.clear();
            return;
        }
        let items = selected_items(scan, &self.selected_ids);
        if items.is_empty() {
            self.error = Some("Select at least one candidate directory first.".to_owned());
            return;
        }
        let scan_id = scan.session_id.clone();
        let paths: Vec<String> = items.into_iter().map(|item| item.path.clone()).collect();
        let cleaner = Arc::clone(&self.cleaner);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(WorkerMessage::Clean(
                cleaner.clean_selected_paths(&scan_id, &paths),
            ));
        });
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Clean);
        self.error = None;
        self.result = None;
    }

    fn poll_worker(&mut self) {
        let received = self.receiver.as_ref().map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(WorkerMessage::Scan(Ok(scan)))) => {
                self.receiver = None;
                self.operation = None;
                self.selected_ids.clear();
                if scan.session_id.trim().is_empty() {
                    self.scan = None;
                    self.error = Some("The scanner returned no valid session ID. These candidates cannot be safely changed.".to_owned());
                } else {
                    self.scan = Some(scan);
                    self.error = None;
                }
            }
            Some(Ok(WorkerMessage::Scan(Err(error)))) => {
                self.receiver = None;
                self.operation = None;
                self.scan = None;
                self.selected_ids.clear();
                self.error = Some(error);
            }
            Some(Ok(WorkerMessage::Clean(Ok(result)))) => {
                self.receiver = None;
                self.operation = None;
                self.scan = None;
                self.selected_ids.clear();
                self.confirmation_open = false;
                self.result = Some(result);
            }
            Some(Ok(WorkerMessage::Clean(Err(error)))) => {
                self.receiver = None;
                self.operation = None;
                self.scan = None;
                self.selected_ids.clear();
                self.confirmation_open = false;
                self.error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                let error = match self.operation {
                    Some(Operation::Scan) => "The uninstall-leftovers scan stopped unexpectedly.",
                    Some(Operation::Clean) => {
                        "The uninstall-leftovers cleanup stopped unexpectedly."
                    }
                    None => return,
                };
                self.receiver = None;
                self.operation = None;
                self.scan = None;
                self.selected_ids.clear();
                self.confirmation_open = false;
                self.error = Some(error.to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
    }
}

fn selected_items<'a>(
    scan: &'a KuduLeftoversScanResult,
    selected_ids: &BTreeSet<String>,
) -> Vec<&'a KuduLeftoverItem> {
    scan.results
        .iter()
        .flat_map(|category| &category.items)
        .filter(|item| selected_ids.contains(&item.id))
        .collect()
}

fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", bytes, UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn format_unix_milliseconds(milliseconds: u64) -> String {
    const DAY_SECONDS: i64 = 86_400;
    let timestamp_seconds = milliseconds / 1_000;
    let Ok(timestamp_seconds) = i64::try_from(timestamp_seconds) else {
        return format!("{milliseconds} Unix milliseconds");
    };
    let days = timestamp_seconds.div_euclid(DAY_SECONDS);
    let seconds_of_day = timestamp_seconds.rem_euclid(DAY_SECONDS);
    let shifted_days = days.saturating_add(719_468);
    let era = if shifted_days >= 0 {
        shifted_days
    } else {
        shifted_days.saturating_sub(146_096)
    }
    .div_euclid(146_097);
    let day_of_era = shifted_days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += if month <= 2 { 1 } else { 0 };
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC",
        seconds_of_day / 3_600,
        (seconds_of_day % 3_600) / 60,
        seconds_of_day % 60
    )
}
