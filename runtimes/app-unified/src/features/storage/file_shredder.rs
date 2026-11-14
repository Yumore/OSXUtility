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

    pub(super) fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
        let scan_result = self
            .scan_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match scan_result {
            Some(Ok(Ok(result))) => {
                self.scan_receiver = None;
                self.scan_running = false;
                let detail = file_shredder_text(
                    language,
                    "file_shredder_history_scan_complete",
                    &[
                        ("items", result.entries.len().to_string()),
                        (
                            "files",
                            result
                                .entries
                                .iter()
                                .map(|entry| entry.file_count)
                                .sum::<usize>()
                                .to_string(),
                        ),
                        ("skipped", result.skipped.to_string()),
                    ],
                );
                self.scan = Some(result);
                self.record_history(language, "file_shredder_action_scan", detail);
            }
            Some(Ok(Err(error))) => {
                self.scan_receiver = None;
                self.scan_running = false;
                self.error = Some(error.clone());
                self.record_history(
                    language,
                    "file_shredder_action_scan",
                    crate::language::text(language, "file_shredder_history_scan_failed").to_owned(),
                );
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.scan_receiver = None;
                self.scan_running = false;
                self.error = Some("File shredder scan worker exited unexpectedly.".to_owned());
                self.record_history(
                    language,
                    "file_shredder_action_scan",
                    crate::language::text(language, "file_shredder_history_scan_worker_exited")
                        .to_owned(),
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
                let cancelled = if result.cancelled {
                    crate::language::text(language, "file_shredder_cancelled_suffix")
                } else {
                    ""
                };
                let detail = file_shredder_text(
                    language,
                    "file_shredder_history_shred_complete",
                    &[
                        ("files", result.shredded_files.to_string()),
                        ("failed", result.failed_files.to_string()),
                        ("bytes", result.bytes_overwritten.to_string()),
                        ("cancelled", cancelled.to_owned()),
                    ],
                );
                self.record_history(language, "file_shredder_action_shred", detail);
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
                    language,
                    "file_shredder_action_shred",
                    crate::language::text(language, "file_shredder_history_operation_failed")
                        .to_owned(),
                );
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.result_receiver = None;
                self.running = false;
                self.error = Some("File shredder operation worker exited unexpectedly.".to_owned());
                self.confirmed = false;
                self.confirmation.clear();
                self.selected.clear();
                self.scan = None;
                self.record_history(
                    language,
                    "file_shredder_action_shred",
                    crate::language::text(
                        language,
                        "file_shredder_history_operation_worker_exited",
                    )
                    .to_owned(),
                );
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }

        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    pub(super) fn render(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        host_busy: bool,
    ) {
        self.show_contents(ui, theme, language, host_busy);
    }

    fn show_contents(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        host_busy: bool,
    ) {
        let busy = host_busy || self.is_busy();
        crate::material_card(ui, theme, |ui| {
            ui.colored_label(
                app_material::warning(),
                crate::language::text(language, "file_shredder_warning"),
            );
            ui.weak(crate::language::text(language, "file_shredder_limits"));
        });
        crate::material_card(ui, theme, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(crate::language::text(
                            language,
                            "file_shredder_choose_files",
                        )),
                    )
                    .clicked()
                {
                    if let Some(paths) = rfd::FileDialog::new().pick_files() {
                        self.start_scan(paths, host_busy);
                    }
                }
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(crate::language::text(
                            language,
                            "file_shredder_choose_folders",
                        )),
                    )
                    .clicked()
                {
                    if let Some(paths) = rfd::FileDialog::new().pick_folders() {
                        self.start_scan(paths, host_busy);
                    }
                }
                if ui
                    .add_enabled(
                        self.is_busy(),
                        egui::Button::new(crate::language::text(language, "file_shredder_cancel")),
                    )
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
                        let progress_unit = crate::language::text(
                            language,
                            if self.running {
                                "file_shredder_progress_files"
                            } else {
                                "file_shredder_progress_paths"
                            },
                        );
                        ui.spinner();
                        ui.label(if self.running {
                            crate::language::text(language, "file_shredder_progress_shredding")
                        } else {
                            crate::language::text(language, "file_shredder_progress_scanning")
                        });
                        ui.label(file_shredder_text(
                            language,
                            "file_shredder_progress_summary",
                            &[
                                ("completed", progress.files_completed.to_string()),
                                ("total", progress.total_files.to_string()),
                                ("unit", progress_unit.to_owned()),
                                ("bytes_completed", progress.bytes_completed.to_string()),
                                ("bytes_total", progress.total_bytes.to_string()),
                            ],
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
                        ui.label(crate::language::text(
                            language,
                            "file_shredder_progress_preparing",
                        ));
                    });
                }
            });
        }

        if let Some(error) = &self.error {
            crate::material_card(ui, theme, |ui| {
                ui.colored_label(
                    app_material::error(),
                    localized_file_shredder_message(language, error),
                );
            });
        }
        if let Some(scan) = self.scan.clone() {
            crate::material_card(ui, theme, |ui| {
                self.show_scan(ui, scan, language, host_busy);
            });
        }
        if let Some(result) = &self.result {
            crate::material_card(ui, theme, |ui| {
                let cancelled = if result.cancelled {
                    crate::language::text(language, "file_shredder_cancelled_suffix")
                } else {
                    ""
                };
                ui.label(file_shredder_text(
                    language,
                    "file_shredder_result_summary",
                    &[
                        ("files", result.shredded_files.to_string()),
                        ("failed", result.failed_files.to_string()),
                        ("bytes", result.bytes_overwritten.to_string()),
                        ("cancelled", cancelled.to_owned()),
                    ],
                ));
                for error in result.errors.iter().take(100) {
                    ui.colored_label(
                        app_material::error(),
                        format!("{}: {}", error.path, error.reason),
                    );
                }
                if result.errors.len() > 100 {
                    ui.weak(file_shredder_text(
                        language,
                        "file_shredder_error_details_limit",
                        &[
                            ("shown", "100".to_owned()),
                            ("total", result.errors.len().to_string()),
                        ],
                    ));
                }
            });
        }
    }

    fn show_scan(
        &mut self,
        ui: &mut egui::Ui,
        scan: KuduShredScanResult,
        language: crate::language::Language,
        host_busy: bool,
    ) {
        let busy = host_busy || self.is_busy();
        ui.label(file_shredder_text(
            language,
            "file_shredder_scan_summary",
            &[
                ("items", scan.entries.len().to_string()),
                (
                    "files",
                    scan.entries
                        .iter()
                        .map(|entry| entry.file_count)
                        .sum::<usize>()
                        .to_string(),
                ),
                (
                    "depth",
                    if scan.depth_limited {
                        crate::language::text(language, "file_shredder_depth_limited").to_owned()
                    } else {
                        String::new()
                    },
                ),
                ("skipped", scan.skipped.to_string()),
            ],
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
                        file_shredder_text(
                            language,
                            "file_shredder_entry_summary",
                            &[
                                ("name", entry.name.clone()),
                                (
                                    "kind",
                                    crate::language::text(
                                        language,
                                        if entry.is_directory {
                                            "file_shredder_kind_folder"
                                        } else {
                                            "file_shredder_kind_file"
                                        },
                                    )
                                    .to_owned(),
                                ),
                                ("files", entry.file_count.to_string()),
                                (
                                    "size",
                                    format!("{:.2}", entry.size_bytes as f64 / 1_048_576.0),
                                ),
                            ],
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
                    crate::language::text(language, "file_shredder_review_confirmation"),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.label(file_shredder_text(
                        language,
                        "file_shredder_type_confirmation",
                        &[("phrase", KUDU_FILE_SHREDDER_CONFIRMATION.to_owned())],
                    ));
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
                        egui::Button::new(crate::language::text(
                            language,
                            "file_shredder_shred_selected",
                        )),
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

    fn record_history(
        &mut self,
        language: crate::language::Language,
        action_key: &str,
        detail: String,
    ) {
        self.history_events.push(FileShredderHistoryEvent {
            action: crate::language::text(language, action_key).to_owned(),
            target: crate::language::text(language, "file_shredder_target").to_owned(),
            detail,
        });
    }
}

fn localized_file_shredder_message(language: crate::language::Language, message: &str) -> String {
    let key = match message {
        "File shredder scan worker exited unexpectedly." => "file_shredder_error_scan_worker",
        "File shredder operation worker exited unexpectedly." => {
            "file_shredder_error_operation_worker"
        }
        _ => return message.to_owned(),
    };
    crate::language::text(language, key).to_owned()
}

fn file_shredder_text(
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
