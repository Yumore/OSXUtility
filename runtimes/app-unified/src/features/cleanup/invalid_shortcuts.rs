use crate::activity_task_handle::ActivityTaskHandle;
use crate::activity_task_reporter::ActivityTaskReporter;
use app_core::cancellation::CancellationToken;
use app_core::cleanup_operation::{CleanupExecutor, CleanupOperationResult};
use app_core::invalid_shortcut_scan::{
    prepare_invalid_shortcut_quarantine, InvalidShortcutScanAudit, InvalidShortcutScanner,
    INVALID_SHORTCUT_CLEAN_CONFIRMATION,
};
use app_core::operation_id::OperationId;
use app_core::platform::PlatformInfo;
use app_core::status::OperationStatus;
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
    Quarantine(Result<CleanupOperationResult, QuarantineFailure>),
    Reveal(Result<(), String>),
}

enum QuarantineFailure {
    Rejected(String),
    OutcomeUnknown(String),
}

pub(super) struct KuduInvalidShortcutsPanel {
    activity_task_handle: ActivityTaskHandle,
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
    activity: Option<ActivityTaskReporter>,
    history_events: Vec<(String, String, String)>,
    entry_scan_started: bool,
}

impl KuduInvalidShortcutsPanel {
    pub(super) fn new(activity_task_handle: ActivityTaskHandle) -> Self {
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
            activity_task_handle,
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
            activity: None,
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

    pub(super) fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
        let received = self.receiver.as_ref().map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(WorkerMessage::Scan { generation, audit })) => {
                self.receiver = None;
                self.operation = None;
                if generation != self.scan_generation || audit.cancelled {
                    self.finish_activity(
                        OperationStatus::Cancelled,
                        crate::language::text(language, "invalid_shortcuts_history_cancelled")
                            .to_owned(),
                    );
                    self.audit = None;
                    self.selected_paths.clear();
                    self.confirmation.clear();
                    self.record_history(
                        language,
                        "invalid_shortcuts_action",
                        "invalid_shortcuts_target_scan",
                        crate::language::text(language, "invalid_shortcuts_history_cancelled")
                            .to_owned(),
                    );
                } else {
                    let candidate_count = audit.candidates.len();
                    let configuration_failed = audit.configuration_error.is_some();
                    let error_count =
                        audit.scan_errors.len() + usize::from(audit.configuration_error.is_some());
                    self.log_scan_details(&audit, language);
                    self.error = None;
                    self.audit = Some(audit);
                    self.selected_paths.clear();
                    self.confirmation.clear();
                    self.quarantine_result = None;
                    let detail = invalid_shortcuts_text(
                        language,
                        "invalid_shortcuts_history_scan_complete",
                        &[
                            ("candidates", candidate_count.to_string()),
                            ("errors", error_count.to_string()),
                        ],
                    );
                    self.finish_activity(
                        if configuration_failed {
                            OperationStatus::Failure
                        } else if error_count > 0 {
                            OperationStatus::Partial
                        } else {
                            OperationStatus::Success
                        },
                        detail.clone(),
                    );
                    self.record_history(
                        language,
                        "invalid_shortcuts_action",
                        "invalid_shortcuts_target_scan",
                        detail,
                    );
                }
            }
            Some(Ok(WorkerMessage::Quarantine(Ok(result)))) => {
                self.receiver = None;
                self.operation = None;
                let failed = result.files.len().saturating_sub(result.moved_file_count);
                self.log_quarantine_details(&result, language);
                let detail = invalid_shortcuts_text(
                    language,
                    "invalid_shortcuts_history_quarantine_complete",
                    &[
                        ("moved", result.moved_file_count.to_string()),
                        ("failed", failed.to_string()),
                    ],
                );
                self.finish_activity(
                    if failed == 0 {
                        OperationStatus::Success
                    } else if result.moved_file_count > 0 {
                        OperationStatus::Partial
                    } else {
                        OperationStatus::Failure
                    },
                    detail.clone(),
                );
                self.record_history(
                    language,
                    "invalid_shortcuts_action",
                    "invalid_shortcuts_target_quarantine",
                    detail,
                );
                self.quarantine_result = Some(result);
                self.audit = None;
                self.selected_paths.clear();
                self.confirmation.clear();
                self.error = None;
            }
            Some(Ok(WorkerMessage::Quarantine(Err(failure)))) => {
                self.receiver = None;
                self.operation = None;
                let (status, summary_key, error) = match failure {
                    QuarantineFailure::Rejected(error) => (
                        OperationStatus::Failure,
                        "invalid_shortcuts_history_quarantine_failed",
                        error,
                    ),
                    QuarantineFailure::OutcomeUnknown(error) => (
                        OperationStatus::Unknown,
                        "invalid_shortcuts_history_quarantine_unknown",
                        error,
                    ),
                };
                if let Some(activity) = self.activity.as_ref() {
                    activity.log(crate::activity_task_reporter::bounded_activity_detail(
                        &error,
                    ));
                }
                self.finish_activity(
                    status,
                    crate::language::text(language, summary_key).to_owned(),
                );
                self.error = Some(error);
                self.record_history(
                    language,
                    "invalid_shortcuts_action",
                    "invalid_shortcuts_target_quarantine",
                    crate::language::text(language, summary_key).to_owned(),
                );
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
                let operation = self.operation;
                let message = match operation {
                    Some(Operation::Scan) => {
                        self.finish_activity(
                            OperationStatus::Failure,
                            crate::language::text(
                                language,
                                "invalid_shortcuts_history_scan_failed",
                            )
                            .to_owned(),
                        );
                        "Shortcut scan exited unexpectedly."
                    }
                    Some(Operation::Quarantine) => {
                        self.finish_activity(
                            OperationStatus::Unknown,
                            crate::language::text(
                                language,
                                "invalid_shortcuts_history_quarantine_unknown",
                            )
                            .to_owned(),
                        );
                        "Shortcut quarantine exited unexpectedly."
                    }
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

    pub(super) fn render(
        &mut self,
        ui: &mut egui::Ui,
        language: crate::language::Language,
        other_operations_busy: bool,
    ) {
        if !self.entry_scan_started && !other_operations_busy {
            self.entry_scan_started = true;
            self.start_scan(language);
        }
        let controls_busy = other_operations_busy || self.is_busy();
        ui.heading(crate::language::text(language, "invalid_shortcuts_tab"));
        ui.label(crate::language::text(
            language,
            "invalid_shortcuts_description",
        ));
        if self.roots.is_empty() {
            ui.colored_label(
                app_material::warning(),
                crate::language::text(language, "invalid_shortcuts_no_drives"),
            );
        }

        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !controls_busy,
                    egui::Button::new(crate::language::text(
                        language,
                        "invalid_shortcuts_refresh_drives",
                    )),
                )
                .clicked()
            {
                self.refresh_roots();
            }
            if ui
                .add_enabled(
                    !controls_busy && !self.selected_roots.is_empty(),
                    egui::Button::new(crate::language::text(
                        language,
                        "invalid_shortcuts_scan_selected",
                    )),
                )
                .clicked()
            {
                self.start_scan(language);
            }
            if ui
                .add_enabled(
                    self.operation == Some(Operation::Scan)
                        && !self.scan_cancellation.is_cancelled(),
                    egui::Button::new(crate::language::text(
                        language,
                        "invalid_shortcuts_stop_scan",
                    )),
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
            ui.colored_label(
                app_material::error(),
                localized_invalid_shortcuts_message(language, error),
            );
        }
        match self.operation {
            Some(Operation::Scan) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::language::text(
                        language,
                        "invalid_shortcuts_progress_scan",
                    ));
                });
            }
            Some(Operation::Quarantine) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::language::text(
                        language,
                        "invalid_shortcuts_progress_quarantine",
                    ));
                });
            }
            Some(Operation::Reveal) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::language::text(
                        language,
                        "invalid_shortcuts_progress_reveal",
                    ));
                });
            }
            None => {}
        }

        if let Some(audit) = self.audit.clone() {
            self.render_audit(ui, &audit, language, controls_busy);
        }
        if let Some(result) = &self.quarantine_result {
            ui.label(invalid_shortcuts_text(
                language,
                "invalid_shortcuts_quarantine_result",
                &[
                    ("count", result.moved_file_count.to_string()),
                    ("manifest", result.manifest_path.clone()),
                ],
            ));
            for file in result
                .files
                .iter()
                .filter(|file| file.quarantine_path.is_none())
            {
                ui.colored_label(
                    app_material::error(),
                    invalid_shortcuts_text(
                        language,
                        "invalid_shortcuts_not_quarantined",
                        &[
                            ("path", file.source_path.clone()),
                            ("reason", file.message.clone()),
                        ],
                    ),
                );
            }
        }
    }

    fn render_audit(
        &mut self,
        ui: &mut egui::Ui,
        audit: &InvalidShortcutScanAudit,
        language: crate::language::Language,
        controls_busy: bool,
    ) {
        if let Some(error) = &audit.configuration_error {
            ui.colored_label(
                app_material::error(),
                localized_invalid_shortcuts_message(language, error),
            );
        }
        for error in &audit.scan_errors {
            ui.label(invalid_shortcuts_text(
                language,
                "invalid_shortcuts_scan_warning",
                &[("error", error.clone())],
            ));
        }
        ui.label(invalid_shortcuts_text(
            language,
            "invalid_shortcuts_scan_summary",
            &[
                ("candidates", audit.candidates.len().to_string()),
                ("selected", self.selected_paths.len().to_string()),
            ],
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
                    let reason = localized_invalid_shortcut_reason(language, &candidate.reason);
                    let label = if candidate.target.is_empty() {
                        invalid_shortcuts_text(
                            language,
                            "invalid_shortcuts_candidate_without_target",
                            &[("reason", reason), ("path", path.clone())],
                        )
                    } else {
                        invalid_shortcuts_text(
                            language,
                            "invalid_shortcuts_candidate_with_target",
                            &[
                                ("reason", reason),
                                ("path", path.clone()),
                                ("target", candidate.target.clone()),
                            ],
                        )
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
                            .add_enabled(
                                !controls_busy,
                                egui::Button::new(crate::language::text(
                                    language,
                                    "invalid_shortcuts_show_in_explorer",
                                )),
                            )
                            .clicked()
                        {
                            self.start_reveal(path.clone());
                        }
                    });
                }
            });

        if audit.configuration_error.is_none() && !audit.cancelled {
            ui.horizontal_wrapped(|ui| {
                ui.label(invalid_shortcuts_text(
                    language,
                    "invalid_shortcuts_type_confirmation",
                    &[("phrase", INVALID_SHORTCUT_CLEAN_CONFIRMATION.to_owned())],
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
                        egui::Button::new(crate::language::text(
                            language,
                            "invalid_shortcuts_quarantine_selected",
                        )),
                    )
                    .clicked()
                {
                    self.start_quarantine(language);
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

    fn start_scan(&mut self, language: crate::language::Language) {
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
        self.activity = Some(self.activity_task_handle.begin_cancellable(
            format!(
                "{} · {}",
                crate::language::text(language, "invalid_shortcuts_action"),
                crate::language::text(language, "invalid_shortcuts_target_scan")
            ),
            crate::language::text(language, "nav_cleanup"),
            cancellation.clone(),
        ));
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

    fn start_quarantine(&mut self, language: crate::language::Language) {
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
        self.activity = Some(self.activity_task_handle.begin(
            format!(
                "{} · {}",
                crate::language::text(language, "invalid_shortcuts_action"),
                crate::language::text(language, "invalid_shortcuts_target_quarantine")
            ),
            crate::language::text(language, "nav_cleanup"),
        ));
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = catch_unwind(AssertUnwindSafe(|| {
                let snapshot = platform
                    .snapshot()
                    .map_err(|error| QuarantineFailure::Rejected(error.to_string()))?;
                if !snapshot.elevated {
                    return Err(QuarantineFailure::Rejected(
                        "Quarantining invalid shortcuts requires administrator rights.".to_owned(),
                    ));
                }
                let cancellation = CancellationToken::default();
                let current = scanner.scan(&roots, &cancellation);
                let candidates = prepare_invalid_shortcut_quarantine(
                    &preview,
                    &current,
                    &selected,
                    &confirmation,
                )
                .map_err(|error| QuarantineFailure::Rejected(error.to_string()))?;
                executor
                    .quarantine(&candidates, &OperationId::new().to_string(), false)
                    .map_err(|error| QuarantineFailure::Rejected(error.to_string()))
            }))
            .unwrap_or_else(|_| {
                Err(QuarantineFailure::OutcomeUnknown(
                    "The invalid-shortcut quarantine worker exited unexpectedly.".to_owned(),
                ))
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

    fn finish_activity(&mut self, status: OperationStatus, summary: String) {
        if let Some(mut activity) = self.activity.take() {
            activity.finish(status, summary);
        }
    }

    fn log_scan_details(
        &mut self,
        audit: &InvalidShortcutScanAudit,
        language: crate::language::Language,
    ) {
        const MAX_DETAILS: usize = 40;
        let Some(activity) = self.activity.as_mut() else {
            return;
        };
        if let Some(error) = &audit.configuration_error {
            activity.log(crate::activity_task_reporter::bounded_activity_detail(
                error,
            ));
        }
        for error in audit.scan_errors.iter().take(MAX_DETAILS) {
            activity.log(crate::activity_task_reporter::bounded_activity_detail(
                error,
            ));
        }
        let omitted = audit.scan_errors.len().saturating_sub(MAX_DETAILS);
        if omitted > 0 {
            activity.log(
                crate::activity_task_reporter::activity_output_truncated_notice(language, omitted),
            );
        }
    }

    fn log_quarantine_details(
        &mut self,
        result: &CleanupOperationResult,
        language: crate::language::Language,
    ) {
        const MAX_DETAILS: usize = 40;
        let Some(activity) = self.activity.as_mut() else {
            return;
        };
        for file in result.files.iter().take(MAX_DETAILS) {
            activity.log(crate::activity_task_reporter::bounded_activity_detail(
                &format!("{}: {}", file.source_path, file.message),
            ));
        }
        let omitted = result.files.len().saturating_sub(MAX_DETAILS);
        if omitted > 0 {
            activity.log(
                crate::activity_task_reporter::activity_output_truncated_notice(language, omitted),
            );
        }
    }

    fn record_history(
        &mut self,
        language: crate::language::Language,
        action_key: &str,
        target_key: &str,
        detail: String,
    ) {
        self.history_events.push((
            crate::language::text(language, action_key).to_owned(),
            crate::language::text(language, target_key).to_owned(),
            detail,
        ));
    }
}

fn localized_invalid_shortcuts_message(
    language: crate::language::Language,
    message: &str,
) -> String {
    let key = match message {
        "No fixed or removable local drives are available to scan." => {
            "invalid_shortcuts_no_drives"
        }
        "Select at least one local drive to scan." => "invalid_shortcuts_select_drive_error",
        "The invalid-shortcut scanner exited unexpectedly." => {
            "invalid_shortcuts_scanner_worker_error"
        }
        "Shortcut scan exited unexpectedly." => "invalid_shortcuts_scan_worker_error",
        "Shortcut quarantine exited unexpectedly." => "invalid_shortcuts_quarantine_worker_error",
        "Reveal-location action exited unexpectedly." => "invalid_shortcuts_reveal_worker_error",
        "Quarantining invalid shortcuts requires administrator rights." => {
            "invalid_shortcuts_admin_required"
        }
        "无效快捷方式扫描目前仅支持 Windows。" => "invalid_shortcuts_windows_only",
        "请至少选择一个扫描磁盘。" => "invalid_shortcuts_select_drive_error",
        "快捷方式扫描根目录必须是本地盘符根目录。" => {
            "invalid_shortcuts_invalid_root"
        }
        "快捷方式扫描根目录不可用。" => "invalid_shortcuts_unavailable_root",
        "扫描根目录包含重解析路径。" => "invalid_shortcuts_reparse_root",
        "初始化 Windows 快捷方式解析失败。" => "invalid_shortcuts_com_init_error",
        "无效快捷方式隔离确认短语不匹配。" => {
            "invalid_shortcuts_confirmation_mismatch"
        }
        "快捷方式扫描或复核未完整完成；未执行隔离。" => {
            "invalid_shortcuts_incomplete_scan_refusal"
        }
        "请至少选择一个无效快捷方式。" => "invalid_shortcuts_select_candidate_error",
        "所选快捷方式不属于扫描预览候选。" => {
            "invalid_shortcuts_candidate_not_in_preview"
        }
        "所选快捷方式在复扫中已不存在或已恢复有效。" => {
            "invalid_shortcuts_candidate_no_longer_invalid"
        }
        "The invalid-shortcut quarantine worker exited unexpectedly." => {
            "invalid_shortcuts_quarantine_worker_error"
        }
        _ => {
            if let Some(error) = message.strip_prefix("Could not open the shortcut location: ") {
                return invalid_shortcuts_text(
                    language,
                    "invalid_shortcuts_reveal_error",
                    &[("error", error.to_owned())],
                );
            }
            if let Some(path) = message.strip_prefix("快捷方式在预览后发生变化，拒绝隔离：")
            {
                return invalid_shortcuts_text(
                    language,
                    "invalid_shortcuts_candidate_changed",
                    &[("path", path.to_owned())],
                );
            }
            return message.to_owned();
        }
    };
    crate::language::text(language, key).to_owned()
}

fn localized_invalid_shortcut_reason(language: crate::language::Language, reason: &str) -> String {
    let key = match reason {
        "快捷方式文件已损坏" => "invalid_shortcuts_reason_corrupt",
        "指向缺失的文件或目录" => "invalid_shortcuts_reason_missing_target",
        _ => return reason.to_owned(),
    };
    crate::language::text(language, key).to_owned()
}

fn invalid_shortcuts_text(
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
