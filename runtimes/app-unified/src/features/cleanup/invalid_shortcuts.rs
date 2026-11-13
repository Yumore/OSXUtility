use app_core::cancellation::CancellationToken;
use app_core::cleanup_operation::{CleanupExecutor, CleanupOperationResult};
use app_core::invalid_shortcut_scan::{
    prepare_invalid_shortcut_quarantine, InvalidShortcutScanAudit, InvalidShortcutScanner,
    INVALID_SHORTCUT_CLEAN_CONFIRMATION,
};
use app_core::operation_id::OperationId;
use app_core::platform::PlatformInfo;
use eframe::egui;
use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::Command;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Operation {
    Scan,
    Quarantine,
    Reveal,
}

enum WorkerMessage {
    Scan {
        generation: u64,
        audit: InvalidShortcutScanAudit,
    },
    Quarantine(Result<CleanupOperationResult, String>),
    Reveal(Result<(), String>),
}

pub(super) struct KuduInvalidShortcutsPanel {
    scanner: Arc<dyn InvalidShortcutScanner>,
    cleanup_executor: Arc<dyn CleanupExecutor>,
    platform: Arc<dyn PlatformInfo>,
    roots: Vec<String>,
    selected_roots: BTreeSet<String>,
    scan_generation: u64,
    audit: Option<InvalidShortcutScanAudit>,
    scan_cancellation: CancellationToken,
    selected_paths: BTreeSet<String>,
    confirmation: String,
    quarantine_result: Option<CleanupOperationResult>,
    error: Option<String>,
    operation: Option<Operation>,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    history_events: Vec<(String, String, String)>,
    entry_scan_started: bool,
}

impl KuduInvalidShortcutsPanel {
    pub(super) fn new() -> Self {
        use app_core::drive_roots::DriveRootsProvider;

        let mut roots = app_platform_windows::WindowsDriveRoots.available_roots();
        roots.sort();
        roots.dedup();
        let preferred = std::env::var("SystemDrive")
            .ok()
            .map(|drive| format!("{}\\", drive.trim_end_matches(['\\', '/'])));
        let selected_roots = preferred
            .filter(|root| roots.contains(root))
            .or_else(|| roots.first().cloned())
            .into_iter()
            .collect();

        Self {
            scanner: Arc::new(app_platform_windows::WindowsInvalidShortcutScanner),
            cleanup_executor: Arc::new(app_platform_windows::WindowsCleanupExecutor),
            platform: Arc::new(app_platform_windows::WindowsPlatform),
            roots,
            selected_roots,
            scan_generation: 0,
            audit: None,
            scan_cancellation: CancellationToken::default(),
            selected_paths: BTreeSet::new(),
            confirmation: String::new(),
            quarantine_result: None,
            error: None,
            operation: None,
            receiver: None,
            history_events: Vec::new(),
            entry_scan_started: false,
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.operation.is_some()
    }

    pub(super) fn take_history_event(&mut self) -> Option<(String, String, String)> {
        if self.history_events.is_empty() {
            None
        } else {
            Some(self.history_events.remove(0))
        }
    }

    pub(super) fn poll(&mut self, context: &egui::Context) {
        let received = self.receiver.as_ref().map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(WorkerMessage::Scan { generation, audit })) => {
                self.receiver = None;
                self.operation = None;
                if generation != self.scan_generation || audit.cancelled {
                    self.audit = None;
                    self.selected_paths.clear();
                    self.confirmation.clear();
                    self.history_events.push((
                        "Invalid shortcut cleanup".to_owned(),
                        "Scan selected local drives".to_owned(),
                        "Scan cancelled; partial results were discarded.".to_owned(),
                    ));
                } else {
                    let candidate_count = audit.candidates.len();
                    let error_count =
                        audit.scan_errors.len() + usize::from(audit.configuration_error.is_some());
                    self.error = None;
                    self.audit = Some(audit);
                    self.selected_paths.clear();
                    self.confirmation.clear();
                    self.quarantine_result = None;
                    self.history_events.push((
                        "Invalid shortcut cleanup".to_owned(),
                        "Scan selected local drives".to_owned(),
                        format!(
                            "Found {candidate_count} candidate(s); {error_count} scan/configuration error(s)."
                        ),
                    ));
                }
            }
            Some(Ok(WorkerMessage::Quarantine(Ok(result)))) => {
                self.receiver = None;
                self.operation = None;
                let failed = result.files.len().saturating_sub(result.moved_file_count);
                self.history_events.push((
                    "Invalid shortcut cleanup".to_owned(),
                    "Quarantine selected shortcuts".to_owned(),
                    format!(
                        "Moved {} shortcut(s); {failed} item(s) failed. A restore manifest was created.",
                        result.moved_file_count
                    ),
                ));
                self.quarantine_result = Some(result);
                self.audit = None;
                self.selected_paths.clear();
                self.confirmation.clear();
                self.error = None;
            }
            Some(Ok(WorkerMessage::Quarantine(Err(error)))) => {
                self.receiver = None;
                self.operation = None;
                self.error = Some(error);
                self.history_events.push((
                    "Invalid shortcut cleanup".to_owned(),
                    "Quarantine selected shortcuts".to_owned(),
                    "Quarantine was refused or failed; review the Cleanup page for details."
                        .to_owned(),
                ));
            }
            Some(Ok(WorkerMessage::Reveal(Ok(())))) => {
                self.receiver = None;
                self.operation = None;
            }
            Some(Ok(WorkerMessage::Reveal(Err(error)))) => {
                self.receiver = None;
                self.operation = None;
                self.error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                let message = match self.operation {
                    Some(Operation::Scan) => "Shortcut scan exited unexpectedly.",
                    Some(Operation::Quarantine) => "Shortcut quarantine exited unexpectedly.",
                    Some(Operation::Reveal) => "Reveal-location action exited unexpectedly.",
                    None => return,
                };
                self.receiver = None;
                self.operation = None;
                self.error = Some(message.to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    pub(super) fn render(&mut self, ui: &mut egui::Ui, other_operations_busy: bool) {
        if !self.entry_scan_started && !other_operations_busy {
            self.entry_scan_started = true;
            self.start_scan();
        }
        let controls_busy = other_operations_busy || self.is_busy();
        ui.heading("Invalid shortcuts");
        ui.label("Scan selected local fixed/removable drives for broken .lnk shortcuts. Before quarantine, Rust rescans and compares each selected file's parsed target and full-file SHA-256 fingerprint; moved shortcuts enter the recoverable cleanup quarantine.");
        if self.roots.is_empty() {
            ui.colored_label(
                app_material::warning(),
                "No fixed or removable local drives are available to scan.",
            );
        }

        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!controls_busy, egui::Button::new("Refresh drives"))
                .clicked()
            {
                self.refresh_roots();
            }
            if ui
                .add_enabled(
                    !controls_busy && !self.selected_roots.is_empty(),
                    egui::Button::new("Scan selected drives"),
                )
                .clicked()
            {
                self.start_scan();
            }
            if ui
                .add_enabled(
                    self.operation == Some(Operation::Scan)
                        && !self.scan_cancellation.is_cancelled(),
                    egui::Button::new("Stop scan"),
                )
                .clicked()
            {
                self.scan_cancellation.cancel();
            }
        });

        let roots = self.roots.clone();
        let mut selected_roots = self.selected_roots.clone();
        let mut roots_changed = false;
        ui.horizontal_wrapped(|ui| {
            for root in &roots {
                let mut selected = selected_roots.contains(root);
                if ui
                    .add_enabled(!controls_busy, egui::Checkbox::new(&mut selected, root))
                    .changed()
                {
                    roots_changed = true;
                    if selected {
                        selected_roots.insert(root.clone());
                    } else {
                        selected_roots.remove(root);
                    }
                }
            }
        });
        if roots_changed {
            self.selected_roots = selected_roots;
            self.invalidate_results();
        }

        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }
        match self.operation {
            Some(Operation::Scan) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Scanning selected drives for invalid shortcuts…");
                });
            }
            Some(Operation::Quarantine) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Rescanning and moving the selected shortcuts into quarantine…");
                });
            }
            Some(Operation::Reveal) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Opening the shortcut location…");
                });
            }
            None => {}
        }

        if let Some(audit) = self.audit.clone() {
            self.render_audit(ui, &audit, controls_busy);
        }
        if let Some(result) = &self.quarantine_result {
            ui.label(format!(
                "Quarantined {} shortcut(s). Restore manifest: {}",
                result.moved_file_count, result.manifest_path
            ));
            for file in result
                .files
                .iter()
                .filter(|file| file.quarantine_path.is_none())
            {
                ui.colored_label(
                    app_material::error(),
                    format!("Not quarantined: {} · {}", file.source_path, file.message),
                );
            }
        }
    }

    fn render_audit(
        &mut self,
        ui: &mut egui::Ui,
        audit: &InvalidShortcutScanAudit,
        controls_busy: bool,
    ) {
        if let Some(error) = &audit.configuration_error {
            ui.colored_label(app_material::error(), error);
        }
        for error in &audit.scan_errors {
            ui.label(format!("Scan warning: {error}"));
        }
        ui.label(format!(
            "Found {} candidate(s); {} selected.",
            audit.candidates.len(),
            self.selected_paths.len()
        ));
        if audit.candidates.is_empty() {
            return;
        }

        egui::ScrollArea::vertical()
            .max_height(220.0)
            .show(ui, |ui| {
                for candidate in &audit.candidates {
                    let path = &candidate.file.path;
                    let mut selected = self.selected_paths.contains(path);
                    let label = if candidate.target.is_empty() {
                        format!("{} · {}", candidate.reason, path)
                    } else {
                        format!("{} · {} → {}", candidate.reason, path, candidate.target)
                    };
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(!controls_busy, egui::Checkbox::new(&mut selected, label))
                            .changed()
                        {
                            if selected {
                                self.selected_paths.insert(path.clone());
                            } else {
                                self.selected_paths.remove(path);
                            }
                            self.confirmation.clear();
                        }
                        if ui
                            .add_enabled(!controls_busy, egui::Button::new("Show in Explorer"))
                            .clicked()
                        {
                            self.start_reveal(path.clone());
                        }
                    });
                }
            });

        if audit.configuration_error.is_none() && !audit.cancelled {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "Type {INVALID_SHORTCUT_CLEAN_CONFIRMATION} to quarantine selected items:"
                ));
                ui.add_enabled(
                    !controls_busy,
                    egui::TextEdit::singleline(&mut self.confirmation).desired_width(280.0),
                );
                if ui
                    .add_enabled(
                        !controls_busy
                            && !self.selected_paths.is_empty()
                            && self.confirmation == INVALID_SHORTCUT_CLEAN_CONFIRMATION,
                        egui::Button::new("Quarantine selected shortcuts"),
                    )
                    .clicked()
                {
                    self.start_quarantine();
                }
            });
        }
    }

    fn refresh_roots(&mut self) {
        use app_core::drive_roots::DriveRootsProvider;
        let mut roots = app_platform_windows::WindowsDriveRoots.available_roots();
        roots.sort();
        roots.dedup();
        let roots_set = roots.iter().cloned().collect::<BTreeSet<_>>();
        let mut selected = self
            .selected_roots
            .intersection(&roots_set)
            .cloned()
            .collect::<BTreeSet<_>>();
        if selected.is_empty() {
            if let Some(root) = roots.first() {
                selected.insert(root.clone());
            }
        }
        if roots != self.roots || selected != self.selected_roots {
            self.roots = roots;
            self.selected_roots = selected;
            self.invalidate_results();
        }
    }

    fn invalidate_results(&mut self) {
        self.scan_generation = self.scan_generation.wrapping_add(1);
        self.audit = None;
        self.selected_paths.clear();
        self.confirmation.clear();
        self.quarantine_result = None;
        self.error = None;
    }

    fn start_scan(&mut self) {
        if self.is_busy() {
            return;
        }
        if self.selected_roots.is_empty() {
            self.error = Some("Select at least one local drive to scan.".to_owned());
            return;
        }
        let scanner = Arc::clone(&self.scanner);
        let roots = self.selected_roots.iter().cloned().collect::<Vec<_>>();
        self.scan_generation = self.scan_generation.wrapping_add(1);
        let generation = self.scan_generation;
        let cancellation = CancellationToken::default();
        self.scan_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let audit = catch_unwind(AssertUnwindSafe(|| scanner.scan(&roots, &cancellation)))
                .unwrap_or_else(|_| InvalidShortcutScanAudit {
                    candidates: Vec::new(),
                    scan_errors: Vec::new(),
                    cancelled: false,
                    configuration_error: Some(
                        "The invalid-shortcut scanner exited unexpectedly.".to_owned(),
                    ),
                });
            let _ = sender.send(WorkerMessage::Scan { generation, audit });
        });
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Scan);
        self.audit = None;
        self.selected_paths.clear();
        self.confirmation.clear();
        self.quarantine_result = None;
        self.error = None;
    }

    fn start_quarantine(&mut self) {
        if self.is_busy()
            || self.confirmation != INVALID_SHORTCUT_CLEAN_CONFIRMATION
            || self.selected_paths.is_empty()
        {
            return;
        }
        let Some(preview) = self.audit.clone() else {
            return;
        };
        if preview.cancelled || preview.configuration_error.is_some() {
            return;
        }
        let roots = self.selected_roots.iter().cloned().collect::<Vec<_>>();
        let selected = self.selected_paths.clone();
        let confirmation = self.confirmation.clone();
        let scanner = Arc::clone(&self.scanner);
        let executor = Arc::clone(&self.cleanup_executor);
        let platform = Arc::clone(&self.platform);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = catch_unwind(AssertUnwindSafe(|| {
                let snapshot = platform.snapshot().map_err(|error| error.to_string())?;
                if !snapshot.elevated {
                    return Err(
                        "Quarantining invalid shortcuts requires administrator rights.".to_owned(),
                    );
                }
                let cancellation = CancellationToken::default();
                let current = scanner.scan(&roots, &cancellation);
                let candidates = prepare_invalid_shortcut_quarantine(
                    &preview,
                    &current,
                    &selected,
                    &confirmation,
                )?;
                executor
                    .quarantine(&candidates, &OperationId::new().to_string(), false)
                    .map_err(|error| error.to_string())
            }))
            .unwrap_or_else(|_| {
                Err("The invalid-shortcut quarantine worker exited unexpectedly.".to_owned())
            });
            let _ = sender.send(WorkerMessage::Quarantine(result));
        });
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Quarantine);
        self.confirmation.clear();
        self.quarantine_result = None;
        self.error = None;
    }

    fn start_reveal(&mut self, path: String) {
        if self.is_busy() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = Command::new("explorer.exe")
                .arg(format!("/select,{path}"))
                .spawn()
                .map(|_| ())
                .map_err(|error| format!("Could not open the shortcut location: {error}"));
            let _ = sender.send(WorkerMessage::Reveal(result));
        });
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Reveal);
        self.error = None;
    }
}
