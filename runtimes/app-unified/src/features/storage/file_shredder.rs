use app_core::cancellation::CancellationToken;
use app_core::kudu_file_shredder::{
    KuduFileShredderProvider, KuduShredProgress, KuduShredResult, KuduShredScanResult,
    KUDU_FILE_SHREDDER_CONFIRMATION, KUDU_FILE_SHREDDER_MAX_SELECTIONS,
};
use app_material::ThemeMode;
use eframe::egui::{self, ProgressBar, TextEdit};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

type ScanResult = Result<KuduShredScanResult, String>;
type ShredResult = Result<KuduShredResult, String>;

pub(super) struct FileShredderHistoryEvent {
    pub(super) action: String,
    pub(super) target: String,
    pub(super) detail: String,
}

pub(super) struct KuduFileShredderPanel {
    provider: Arc<dyn KuduFileShredderProvider>,
    scan: Option<KuduShredScanResult>,
    scan_receiver: Option<mpsc::Receiver<ScanResult>>,
    scan_cancellation: CancellationToken,
    scan_running: bool,
    progress: Arc<Mutex<Option<KuduShredProgress>>>,
    selected: BTreeSet<String>,
    confirmed: bool,
    confirmation: String,
    result_receiver: Option<mpsc::Receiver<ShredResult>>,
    result: Option<KuduShredResult>,
    running: bool,
    error: Option<String>,
    history_events: Vec<FileShredderHistoryEvent>,
}

impl KuduFileShredderPanel {
    pub(super) fn new(provider: Arc<dyn KuduFileShredderProvider>) -> Self {
        Self {
            provider,
            scan: None,
            scan_receiver: None,
            scan_cancellation: CancellationToken::default(),
            scan_running: false,
            progress: Arc::new(Mutex::new(None)),
            selected: BTreeSet::new(),
            confirmed: false,
            confirmation: String::new(),
            result_receiver: None,
            result: None,
            running: false,
            error: None,
            history_events: Vec::new(),
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.scan_running || self.running
    }

    pub(super) fn take_history_events(&mut self) -> Vec<FileShredderHistoryEvent> {
        std::mem::take(&mut self.history_events)
    }

    pub(super) fn poll(&mut self, context: &egui::Context) {
        let scan_result = self
            .scan_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match scan_result {
            Some(Ok(Ok(result))) => {
                self.scan_receiver = None;
                self.scan_running = false;
                let detail = format!(
                    "Found {} selected items and {} files; skipped {} items.",
                    result.entries.len(),
                    result
                        .entries
                        .iter()
                        .map(|entry| entry.file_count)
                        .sum::<usize>(),
                    result.skipped
                );
                self.scan = Some(result);
                self.record_history("Scan File Shredder Candidates", detail);
            }
            Some(Ok(Err(error))) => {
                self.scan_receiver = None;
                self.scan_running = false;
                self.error = Some(error.clone());
                self.record_history(
                    "Scan File Shredder Candidates",
                    "Scan failed; see the page for details.".to_owned(),
                );
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.scan_receiver = None;
                self.scan_running = false;
                self.error = Some("文件粉碎扫描任务意外退出。".to_owned());
                self.record_history(
                    "Scan File Shredder Candidates",
                    "Scan worker exited unexpectedly.".to_owned(),
                );
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }

        let result = self
            .result_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match result {
            Some(Ok(Ok(result))) => {
                self.result_receiver = None;
                self.running = false;
                self.confirmed = false;
                self.confirmation.clear();
                self.selected.clear();
                self.scan = None;
                self.record_history(
                    "Shred Selected Files",
                    format!(
                        "Completed {} files; {} failed; {} bytes overwritten{}.",
                        result.shredded_files,
                        result.failed_files,
                        result.bytes_overwritten,
                        if result.cancelled { "; cancelled" } else { "" }
                    ),
                );
                self.result = Some(result);
            }
            Some(Ok(Err(error))) => {
                self.result_receiver = None;
                self.running = false;
                self.error = Some(error.clone());
                self.confirmed = false;
                self.confirmation.clear();
                self.selected.clear();
                self.scan = None;
                self.record_history(
                    "Shred Selected Files",
                    "Operation failed; see the page for details.".to_owned(),
                );
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.result_receiver = None;
                self.running = false;
                self.error = Some("文件粉碎任务意外退出。".to_owned());
                self.confirmed = false;
                self.confirmation.clear();
                self.selected.clear();
                self.scan = None;
                self.record_history(
                    "Shred Selected Files",
                    "Worker exited unexpectedly.".to_owned(),
                );
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }

        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    pub(super) fn render(&mut self, ui: &mut egui::Ui, theme: ThemeMode, host_busy: bool) {
        self.show_contents(ui, theme, host_busy);
    }

    fn show_contents(&mut self, ui: &mut egui::Ui, theme: ThemeMode, host_busy: bool) {
        let busy = host_busy || self.is_busy();
        crate::material_card(ui, theme, |ui| {
            ui.colored_label(
                app_material::warning(),
                "Irreversible operation: ordinary files are overwritten with random data and zeroes, then removed. Only empty directories with verified identities are removed. Cancellation can leave the current file partially overwritten. SSDs, copy-on-write filesystems, snapshots, cloud sync, and storage firmware may retain copies, so forensic erasure is not guaranteed. Do not select files you need to keep.",
            );
            ui.weak("Limits: 100 selected paths, 100,000 ordinary files, and 50 directory levels per scan. Links, hard-linked files, protected system locations, and reparse points are skipped.");
        });
        crate::material_card(ui, theme, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(!busy, egui::Button::new("Choose files…"))
                    .clicked()
                {
                    if let Some(paths) = rfd::FileDialog::new().pick_files() {
                        self.start_scan(paths, host_busy);
                    }
                }
                if ui
                    .add_enabled(!busy, egui::Button::new("Choose folders…"))
                    .clicked()
                {
                    if let Some(paths) = rfd::FileDialog::new().pick_folders() {
                        self.start_scan(paths, host_busy);
                    }
                }
                if ui
                    .add_enabled(self.is_busy(), egui::Button::new("Cancel"))
                    .clicked()
                {
                    self.cancel();
                }
            });
        });

        if self.scan_running || self.running {
            crate::material_card(ui, theme, |ui| {
                let progress = self.progress.lock().ok().and_then(|value| value.clone());
                if let Some(progress) = progress {
                    ui.horizontal_wrapped(|ui| {
                        let progress_unit = if self.running { "files" } else { "paths" };
                        ui.spinner();
                        ui.label(if self.running {
                            "Overwriting and removing selected files…"
                        } else {
                            "Scanning selected paths…"
                        });
                        ui.label(format!(
                            "{} / {} {} · {} / {} bytes",
                            progress.files_completed,
                            progress.total_files,
                            progress_unit,
                            progress.bytes_completed,
                            progress.total_bytes
                        ));
                    });
                    if progress.total_files > 0 {
                        ui.add(
                            ProgressBar::new(
                                progress.files_completed as f32 / progress.total_files as f32,
                            )
                            .desired_width(260.0),
                        );
                    }
                    if !progress.current_path.is_empty() {
                        ui.weak(&progress.current_path);
                    }
                } else {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Preparing file operation…");
                    });
                }
            });
        }

        if let Some(error) = &self.error {
            crate::material_card(ui, theme, |ui| {
                ui.colored_label(app_material::error(), error);
            });
        }
        if let Some(scan) = self.scan.clone() {
            crate::material_card(ui, theme, |ui| {
                self.show_scan(ui, scan, host_busy);
            });
        }
        if let Some(result) = &self.result {
            crate::material_card(ui, theme, |ui| {
                ui.label(format!(
                    "Result: {} files completed, {} failed; {} bytes overwritten{}.",
                    result.shredded_files,
                    result.failed_files,
                    result.bytes_overwritten,
                    if result.cancelled { "; cancelled" } else { "" }
                ));
                for error in result.errors.iter().take(100) {
                    ui.colored_label(
                        app_material::error(),
                        format!("{}: {}", error.path, error.reason),
                    );
                }
                if result.errors.len() > 100 {
                    ui.weak(format!(
                        "Showing 100 of {} error details.",
                        result.errors.len()
                    ));
                }
            });
        }
    }

    fn show_scan(&mut self, ui: &mut egui::Ui, scan: KuduShredScanResult, host_busy: bool) {
        let busy = host_busy || self.is_busy();
        ui.label(format!(
            "Found {} selected items and {} ordinary files{}. Skipped {} items.",
            scan.entries.len(),
            scan.entries
                .iter()
                .map(|entry| entry.file_count)
                .sum::<usize>(),
            if scan.depth_limited {
                " (directory depth limit reached)"
            } else {
                ""
            },
            scan.skipped
        ));
        for entry in &scan.entries {
            let mut selected = self.selected.contains(&entry.id);
            let can_select =
                !busy && (selected || self.selected.len() < KUDU_FILE_SHREDDER_MAX_SELECTIONS);
            if ui
                .add_enabled(
                    can_select,
                    egui::Checkbox::new(
                        &mut selected,
                        format!(
                            "{} · {} · {} files · {:.2} MB",
                            entry.name,
                            if entry.is_directory { "folder" } else { "file" },
                            entry.file_count,
                            entry.size_bytes as f64 / 1_048_576.0
                        ),
                    ),
                )
                .changed()
            {
                if selected {
                    self.selected.insert(entry.id.clone());
                } else {
                    self.selected.remove(&entry.id);
                }
                self.confirmed = false;
                self.confirmation.clear();
            }
            ui.weak(&entry.path);
        }
        if !self.selected.is_empty() {
            ui.add_enabled_ui(!busy, |ui| {
                ui.checkbox(
                    &mut self.confirmed,
                    "I reviewed every path and accept that this is irreversible",
                );
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("Type {KUDU_FILE_SHREDDER_CONFIRMATION}"));
                    ui.add(
                        TextEdit::singleline(&mut self.confirmation)
                            .desired_width(260.0)
                            .hint_text(KUDU_FILE_SHREDDER_CONFIRMATION),
                    );
                });
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !busy
                            && self.confirmed
                            && self.confirmation == KUDU_FILE_SHREDDER_CONFIRMATION,
                        egui::Button::new("Shred selected items"),
                    )
                    .clicked()
                {
                    self.start_shred(host_busy);
                }
            });
        }
    }

    fn start_scan(&mut self, paths: Vec<PathBuf>, host_busy: bool) {
        if host_busy || self.is_busy() || paths.is_empty() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let cancellation = CancellationToken::default();
        self.scan_cancellation = cancellation.clone();
        let progress = Arc::clone(&self.progress);
        if let Ok(mut value) = progress.lock() {
            *value = None;
        }
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let report = |value| {
                if let Ok(mut current) = progress.lock() {
                    *current = Some(value);
                }
            };
            let _ = sender.send(provider.scan_paths(&paths, &cancellation, &report));
        });
        self.scan_receiver = Some(receiver);
        self.scan_running = true;
        self.scan = None;
        self.selected.clear();
        self.confirmed = false;
        self.confirmation.clear();
        self.result = None;
        self.error = None;
    }

    fn start_shred(&mut self, host_busy: bool) {
        if host_busy
            || self.is_busy()
            || !self.confirmed
            || self.confirmation != KUDU_FILE_SHREDDER_CONFIRMATION
            || self.selected.is_empty()
            || self.selected.len() > KUDU_FILE_SHREDDER_MAX_SELECTIONS
        {
            return;
        }
        let Some(scan) = self.scan.as_ref() else {
            return;
        };
        let provider = Arc::clone(&self.provider);
        let scan_id = scan.scan_id.clone();
        let ids = self.selected.iter().cloned().collect::<Vec<_>>();
        let confirmation = self.confirmation.clone();
        let cancellation = CancellationToken::default();
        self.scan_cancellation = cancellation.clone();
        let progress = Arc::clone(&self.progress);
        if let Ok(mut value) = progress.lock() {
            *value = None;
        }
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let report = |value| {
                if let Ok(mut current) = progress.lock() {
                    *current = Some(value);
                }
            };
            let _ = sender.send(provider.shred_selected(
                &scan_id,
                &ids,
                true,
                &confirmation,
                &cancellation,
                &report,
            ));
        });
        self.result_receiver = Some(receiver);
        self.running = true;
        self.result = None;
        self.error = None;
    }

    fn cancel(&mut self) {
        if self.is_busy() {
            self.scan_cancellation.cancel();
        }
    }

    fn record_history(&mut self, action: &str, detail: String) {
        self.history_events.push(FileShredderHistoryEvent {
            action: action.to_owned(),
            target: "Selected paths".to_owned(),
            detail,
        });
    }
}
