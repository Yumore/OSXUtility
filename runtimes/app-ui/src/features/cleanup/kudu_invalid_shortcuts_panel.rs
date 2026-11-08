use app_core::cancellation::CancellationToken;
use app_core::cleanup_operation::{CleanupExecutor, CleanupOperationResult};
use app_core::invalid_shortcut_scan::{
    prepare_invalid_shortcut_quarantine, InvalidShortcutScanAudit, InvalidShortcutScanner,
    INVALID_SHORTCUT_CLEAN_CONFIRMATION,
};
use app_core::operation_id::OperationId;
use app_core::platform::PlatformInfo;
use eframe::egui::{self, TextEdit};
use std::collections::BTreeSet;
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

/// Invalid shortcut scan results and identity-checked quarantine interactions.
pub struct KuduInvalidShortcutsPanel {
    scanner: Arc<dyn InvalidShortcutScanner>,
    cleanup_executor: Arc<dyn CleanupExecutor>,
    platform: Arc<dyn PlatformInfo>,
    drive_roots: Vec<String>,
    scan_generation: u64,
    audit: Option<InvalidShortcutScanAudit>,
    scan_cancellation: CancellationToken,
    selected_paths: BTreeSet<String>,
    confirmation: String,
    quarantine_result: Option<CleanupOperationResult>,
    error: Option<String>,
    operation: Option<Operation>,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    log_messages: Vec<String>,
    scan_on_entry_pending: bool,
}

impl KuduInvalidShortcutsPanel {
    pub fn new(
        scanner: Arc<dyn InvalidShortcutScanner>,
        cleanup_executor: Arc<dyn CleanupExecutor>,
        platform: Arc<dyn PlatformInfo>,
    ) -> Self {
        Self {
            scanner,
            cleanup_executor,
            platform,
            drive_roots: Vec::new(),
            scan_generation: 0,
            audit: None,
            scan_cancellation: CancellationToken::default(),
            selected_paths: BTreeSet::new(),
            confirmation: String::new(),
            quarantine_result: None,
            error: None,
            operation: None,
            receiver: None,
            log_messages: Vec::new(),
            scan_on_entry_pending: false,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.operation.is_some() || self.scan_on_entry_pending
    }

    pub fn request_scan_on_entry(&mut self) {
        if self.drive_roots.is_empty() {
            self.error = Some("尚无有效的本地磁盘范围；请先选择扫描磁盘。".to_owned());
            self.scan_on_entry_pending = false;
        } else {
            self.scan_on_entry_pending = true;
        }
    }

    pub fn clear_entry_scan_pending(&mut self) {
        self.scan_on_entry_pending = false;
    }

    /// The old panel scans the drives selected by its host cleanup page.
    /// Updating that selection invalidates any preview tied to the previous roots.
    pub fn set_drive_roots(&mut self, drive_roots: Vec<String>) {
        if self.drive_roots == drive_roots {
            return;
        }
        if self.operation == Some(Operation::Scan) {
            self.scan_cancellation.cancel();
            self.scan_generation = self.scan_generation.wrapping_add(1);
        }
        self.drive_roots = drive_roots;
        self.audit = None;
        self.selected_paths.clear();
        self.confirmation.clear();
        self.quarantine_result = None;
        self.error = None;
    }

    /// Returns activity-log entries generated since the previous drain.
    pub fn take_log_messages(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log_messages)
    }

    /// Renders the former invalid-shortcut section and polls its worker once per frame.
    pub fn show(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        self.poll(ui.ctx());
        self.show_contents(ui, host_busy);
    }

    /// Hosts may poll this while the cleanup page is hidden.
    pub fn poll(&mut self, context: &egui::Context) {
        self.poll_worker();
        if self.scan_on_entry_pending && self.operation.is_none() {
            self.scan_on_entry_pending = false;
            if self.drive_roots.is_empty() {
                self.error = Some("尚无有效的本地磁盘范围；请先选择扫描磁盘。".to_owned());
            } else {
                self.start_scan();
            }
        }
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn show_contents(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.heading("无效快捷方式");
        ui.label("扫描所选磁盘中损坏或目标已缺失的 .lnk 文件；结果逐项选择后进入可还原隔离。受限目录会显示扫描错误；隔离前会逐项重新解析并核对完整文件指纹。");
        let controls_busy = host_busy || self.is_busy();

        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !controls_busy,
                    egui::Button::new("重新扫描"),
                )
                .clicked()
            {
                self.start_scan();
            }
            if ui
                .add_enabled(
                    self.operation == Some(Operation::Scan)
                        && !self.scan_cancellation.is_cancelled(),
                    egui::Button::new("停止扫描"),
                )
                .clicked()
            {
                self.scan_cancellation.cancel();
            }
        });

        if let Some(error) = &self.error {
            ui.colored_label(crate::material::error(), error);
        }
        if let Some(audit) = self.audit.clone() {
            self.render_audit(ui, &audit, controls_busy);
        }
        if let Some(result) = &self.quarantine_result {
            ui.label(format!(
                "快捷方式隔离结果：{} 项；清单：{}",
                result.moved_file_count, result.manifest_path
            ));
            for file in result
                .files
                .iter()
                .filter(|file| file.quarantine_path.is_none())
            {
                ui.colored_label(
                    crate::material::error(),
                    format!("未隔离：{} · {}", file.source_path, file.message),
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
            ui.colored_label(crate::material::error(), error);
        }
        for error in &audit.scan_errors {
            ui.label(format!("扫描错误：{error}"));
        }
        ui.label(format!(
            "发现 {} 项；已选择 {} 项。",
            audit.candidates.len(),
            self.selected_paths.len()
        ));

        egui::ScrollArea::vertical()
            .max_height(190.0)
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
                            .add_enabled(!controls_busy, egui::Button::new("打开位置"))
                            .clicked()
                        {
                            self.start_reveal(path.clone());
                        }
                    });
                }
            });

        if !audit.candidates.is_empty() && audit.configuration_error.is_none() && !audit.cancelled {
            let confirmation_label =
                format!("隔离确认短语：{INVALID_SHORTCUT_CLEAN_CONFIRMATION}");
            crate::responsive_layout::field_row(ui, |ui| {
                crate::responsive_layout::field_group(
                    ui,
                    &confirmation_label,
                    220.0,
                    |ui, width| {
                        ui.add_enabled(
                            !controls_busy,
                            TextEdit::singleline(&mut self.confirmation)
                                .desired_width(width.min(220.0)),
                        );
                    },
                );
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !controls_busy
                            && !self.selected_paths.is_empty()
                            && self.confirmation == INVALID_SHORTCUT_CLEAN_CONFIRMATION,
                        egui::Button::new(if self.operation == Some(Operation::Quarantine) {
                            "复扫并隔离…"
                        } else {
                            "隔离所选快捷方式"
                        }),
                    )
                    .clicked()
                {
                    self.start_quarantine();
                }
            });
        }
    }

    fn start_scan(&mut self) {
        if self.is_busy() {
            return;
        }
        let scanner = Arc::clone(&self.scanner);
        let drive_roots = self.drive_roots.clone();
        self.scan_generation = self.scan_generation.wrapping_add(1);
        let generation = self.scan_generation;
        let cancellation = CancellationToken::default();
        self.scan_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let audit = scanner.scan(&drive_roots, &cancellation);
            let _ = sender.send(WorkerMessage::Scan { generation, audit });
        });
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Scan);
        self.audit = None;
        self.selected_paths.clear();
        self.confirmation.clear();
        self.error = None;
        self.quarantine_result = None;
        self.log_messages
            .push("开始扫描所选磁盘的无效快捷方式。".to_owned());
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
        let selected = self.selected_paths.clone();
        let confirmation = self.confirmation.clone();
        let drive_roots = self.drive_roots.clone();
        let scanner = Arc::clone(&self.scanner);
        let executor = Arc::clone(&self.cleanup_executor);
        let platform = Arc::clone(&self.platform);
        let cancellation = CancellationToken::default();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = platform
                .snapshot()
                .map_err(|error| error.to_string())
                .and_then(|snapshot| {
                    if !snapshot.elevated {
                        return Err("隔离无效快捷方式需要管理员权限。".to_owned());
                    }
                    let current = scanner.scan(&drive_roots, &cancellation);
                    let candidates = prepare_invalid_shortcut_quarantine(
                        &preview,
                        &current,
                        &selected,
                        &confirmation,
                    )?;
                    executor
                        .quarantine(&candidates, &OperationId::new().to_string(), false)
                        .map_err(|error| error.to_string())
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
            let result = reveal_shortcut_location(&path);
            let _ = sender.send(WorkerMessage::Reveal(result));
        });
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Reveal);
        self.error = None;
    }

    fn poll_worker(&mut self) {
        let received = self.receiver.as_ref().map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(WorkerMessage::Scan { generation, audit })) => {
                self.receiver = None;
                self.operation = None;
                if generation != self.scan_generation || audit.cancelled {
                    self.audit = None;
                    self.selected_paths.clear();
                    self.confirmation.clear();
                    self.log_messages
                        .push("快捷方式扫描已取消，未保留部分结果。".to_owned());
                } else if let Some(error) = &audit.configuration_error {
                    self.error = Some(error.clone());
                    self.audit = Some(audit);
                } else {
                    self.log_messages.push(format!(
                        "无效快捷方式扫描完成：{} 项。",
                        audit.candidates.len()
                    ));
                    self.audit = Some(audit);
                }
            }
            Some(Ok(WorkerMessage::Quarantine(Ok(result)))) => {
                self.receiver = None;
                self.operation = None;
                self.log_messages.push(format!(
                    "无效快捷方式隔离完成：{} 项；清单 {}。",
                    result.moved_file_count, result.manifest_path
                ));
                self.quarantine_result = Some(result);
                self.audit = None;
                self.selected_paths.clear();
                self.confirmation.clear();
            }
            Some(Ok(WorkerMessage::Quarantine(Err(error)))) => {
                self.receiver = None;
                self.operation = None;
                self.error = Some(error);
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
                let error = match self.operation {
                    Some(Operation::Scan) => "快捷方式扫描任务意外退出。",
                    Some(Operation::Quarantine) => "快捷方式隔离任务意外退出。",
                    Some(Operation::Reveal) => "打开快捷方式位置任务意外退出。",
                    None => return,
                };
                self.receiver = None;
                self.operation = None;
                self.error = Some(error.to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
    }
}

fn reveal_shortcut_location(path: &str) -> Result<(), String> {
    Command::new("explorer.exe")
        .arg(format!("/select,{path}"))
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("打开快捷方式位置失败：{error}"))
}
