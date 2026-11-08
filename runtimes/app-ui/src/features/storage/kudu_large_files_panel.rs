use app_core::cancellation::CancellationToken;
use app_core::kudu_large_files::{
    KuduLargeFileDeleteResult, KuduLargeFileEntry, KuduLargeFileProgress, KuduLargeFileProvider,
    KuduLargeFileScanResult, LargeFileDeleteMode, KUDU_LARGE_FILE_MAX_SELECTION,
};
use crate::responsive_layout;
use eframe::egui::{self, TextEdit};
use std::collections::BTreeSet;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

type ScanResult = Result<KuduLargeFileScanResult, String>;
type DeleteResult = Result<KuduLargeFileDeleteResult, String>;
type RevealResult = Result<(), String>;

pub struct KuduLargeFilesPanel {
    provider: Arc<dyn KuduLargeFileProvider>,
    directory: String,
    minimum_mb: u32,
    depth: usize,
    exclusions: Vec<String>,
    exclusion_input: String,
    result: Option<KuduLargeFileScanResult>,
    progress: Arc<Mutex<Option<KuduLargeFileProgress>>>,
    scan_receiver: Option<mpsc::Receiver<ScanResult>>,
    scan_cancellation: CancellationToken,
    scan_running: bool,
    selected: BTreeSet<String>,
    shown: usize,
    mode: LargeFileDeleteMode,
    confirmation: String,
    confirmed: bool,
    delete_receiver: Option<mpsc::Receiver<DeleteResult>>,
    delete_running: bool,
    reveal_receiver: Option<mpsc::Receiver<RevealResult>>,
    reveal_running: bool,
    delete_result: Option<KuduLargeFileDeleteResult>,
    error: Option<String>,
    log_messages: Vec<String>,
    entry_scan_pending: bool,
    entry_local_drive_roots: Vec<String>,
}

impl KuduLargeFilesPanel {
    pub fn new(provider: Arc<dyn KuduLargeFileProvider>) -> Self {
        Self {
            provider,
            directory: String::new(),
            minimum_mb: 100,
            depth: 20,
            exclusions: ["node_modules", ".git", "$Recycle.Bin"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
            exclusion_input: String::new(),
            result: None,
            progress: Arc::new(Mutex::new(None)),
            scan_receiver: None,
            scan_cancellation: CancellationToken::default(),
            scan_running: false,
            selected: BTreeSet::new(),
            shown: 50,
            mode: LargeFileDeleteMode::Recycle,
            confirmation: String::new(),
            confirmed: false,
            delete_receiver: None,
            delete_running: false,
            reveal_receiver: None,
            reveal_running: false,
            delete_result: None,
            error: None,
            log_messages: Vec::new(),
            entry_scan_pending: false,
            entry_local_drive_roots: Vec::new(),
        }
    }

    pub fn is_busy(&self) -> bool {
        self.scan_running || self.delete_running || self.reveal_running
    }

    pub(crate) fn current_task_progress(&self) -> Option<crate::background_task_center::PanelTaskProgress> {
        if !self.scan_running {
            return None;
        }
        let progress = self.progress.lock().ok()?.clone()?;
        Some(crate::background_task_center::PanelTaskProgress::new(
            "扫描大文件",
            None,
            None,
            format!(
                "已扫描 {} 个文件，发现 {} 个大文件；当前路径：{}。",
                progress.files_scanned, progress.large_files_found, progress.current_path
            ),
        ))
    }

    pub fn take_log_messages(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log_messages)
    }

    pub fn poll(&mut self, context: &egui::Context) {
        self.poll_scan(context);
        self.poll_delete(context);
        self.poll_reveal(context);
    }

    pub fn refresh_on_entry(&mut self, local_drive_roots: &[String]) {
        self.entry_local_drive_roots = local_drive_roots.to_vec();
        self.entry_scan_pending = true;
        self.try_start_entry_scan(false);
    }

    pub fn clear_entry_scan_pending(&mut self) {
        self.entry_scan_pending = false;
    }

    pub fn show(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        self.poll(ui.ctx());
        self.show_contents(ui, host_busy);
    }

    fn show_contents(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.label("选择目录扫描大文件，默认阈值 100 MiB、深度 20，结果按文件大小降序最多显示 500 项。结果默认不选中；删除前会复核扫描会话与文件身份。回收站为默认模式，永久删除需要单独确认。");
        let mut start_scan = false;
        responsive_layout::field_row(ui, |ui| {
            responsive_layout::field_group(ui, "扫描目录", 250.0, |ui, width| {
                ui.horizontal(|ui| {
                    let directory = ui.add_enabled(
                        !self.operation_blocked(host_busy),
                        TextEdit::singleline(&mut self.directory)
                            .desired_width((width - 100.0).clamp(100.0, 320.0))
                            .hint_text("输入目录后按 Enter 分析"),
                    );
                    if directory.changed() {
                        self.invalidate_preview();
                    }
                    let submit_directory = directory.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    if ui
                        .add_enabled(
                            !self.operation_blocked(host_busy),
                            egui::Button::new("选择目录…"),
                        )
                        .clicked()
                    {
                        if let Some(path) = rfd::FileDialog::new().pick_folder() {
                            self.directory = path.to_string_lossy().into_owned();
                            self.invalidate_preview();
                            start_scan = true;
                        }
                    }
                    start_scan |= submit_directory;
                });
            });
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !self.operation_blocked(host_busy) && !self.directory.trim().is_empty(),
                    egui::Button::new("重新扫描"),
                )
                .clicked()
            {
                start_scan = true;
            }
            if ui
                .add_enabled(self.scan_running, egui::Button::new("取消扫描"))
                .clicked()
            {
                self.cancel_scan();
            }
        });
        self.try_start_entry_scan(host_busy);
        if start_scan {
            self.start_scan(host_busy);
        }

        responsive_layout::field_row(ui, |ui| {
            responsive_layout::field_group(ui, "最小大小 MiB", 80.0, |ui, _| {
                if ui
                    .add_enabled(
                        !self.operation_blocked(host_busy),
                        egui::DragValue::new(&mut self.minimum_mb).clamp_range(1..=10_485_760),
                    )
                    .changed()
                {
                    self.invalidate_preview();
                }
            });
            responsive_layout::field_group(ui, "最大深度", 70.0, |ui, _| {
                if ui
                    .add_enabled(
                        !self.operation_blocked(host_busy),
                        egui::DragValue::new(&mut self.depth).clamp_range(1..=50),
                    )
                    .changed()
                {
                    self.invalidate_preview();
                }
            });
            responsive_layout::field_group(ui, "排除目录名称", 230.0, |ui, width| {
                ui.horizontal(|ui| {
                    ui.add_enabled(
                        !self.operation_blocked(host_busy),
                        TextEdit::singleline(&mut self.exclusion_input)
                            .desired_width(width.min(160.0))
                            .hint_text("例如 node_modules"),
                    );
                    if ui
                        .add_enabled(
                            !self.operation_blocked(host_busy)
                                && !self.exclusion_input.trim().is_empty(),
                            egui::Button::new("添加"),
                        )
                        .clicked()
                    {
                        let pattern = self.exclusion_input.trim().to_owned();
                        if !self
                            .exclusions
                            .iter()
                            .any(|item| item.eq_ignore_ascii_case(&pattern))
                        {
                            self.exclusions.push(pattern);
                            self.invalidate_preview();
                        }
                        self.exclusion_input.clear();
                    }
                });
            });
        });
        ui.add_enabled_ui(!self.operation_blocked(host_busy), |ui| {
            ui.horizontal_wrapped(|ui| {
                for (index, pattern) in self.exclusions.clone().iter().enumerate() {
                    ui.label(pattern);
                    if ui.small_button("×").clicked() {
                        self.exclusions.remove(index);
                        self.invalidate_preview();
                    }
                }
            });
        });

        if let Some(error) = &self.error {
            ui.colored_label(crate::material::error(), error);
        }
        if let Some(result) = self.result.clone() {
            self.show_scan_result(ui, result, host_busy);
        }
        if let Some(result) = &self.delete_result {
            self.show_delete_result(ui, result);
        }
    }

    fn show_scan_result(
        &mut self,
        ui: &mut egui::Ui,
        result: KuduLargeFileScanResult,
        host_busy: bool,
    ) {
        ui.label(format!(
            "目录：{} · 扫描 {} 个文件 · {} ms · 候选 {} 项",
            result.directory,
            result.total_files_scanned,
            result.duration_ms,
            result.files.len()
        ));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !self.operation_blocked(host_busy),
                    egui::Button::new("全选结果"),
                )
                .clicked()
            {
                let selected = result
                    .files
                    .iter()
                    .take(KUDU_LARGE_FILE_MAX_SELECTION)
                    .map(|file| file.id.clone())
                    .collect::<BTreeSet<_>>();
                if selected != self.selected {
                    self.selected = selected;
                    self.confirmation.clear();
                    self.confirmed = false;
                }
            }
            if ui
                .add_enabled(
                    !self.operation_blocked(host_busy),
                    egui::Button::new("清除选择"),
                )
                .clicked()
            {
                self.selected.clear();
                self.confirmation.clear();
                self.confirmed = false;
            }
            ui.label(format!("已选 {} 项", self.selected.len()));
            ui.label("处理方式");
            let previous_mode = self.mode;
            egui::ComboBox::from_id_source("kudu_large_file_delete_mode")
                .selected_text(match self.mode {
                    LargeFileDeleteMode::Recycle => "移入回收站（可还原）",
                    LargeFileDeleteMode::Permanent => "永久删除",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.mode,
                        LargeFileDeleteMode::Recycle,
                        "移入回收站（可还原）",
                    );
                    ui.selectable_value(&mut self.mode, LargeFileDeleteMode::Permanent, "永久删除");
                });
            if previous_mode != self.mode {
                self.confirmation.clear();
                self.confirmed = false;
            }
        });

        egui::ScrollArea::vertical()
            .max_height(260.0)
            .show(ui, |ui| {
                for file in result.files.iter().take(self.shown) {
                    self.show_file_row(ui, file, &result, host_busy);
                }
            });
        if self.shown < result.files.len() && ui.button("显示后续 50 项").clicked() {
            self.shown = self.shown.saturating_add(50);
        }

        if !self.selected.is_empty() {
            ui.colored_label(
                if self.mode == LargeFileDeleteMode::Permanent {
                    crate::material::error()
                } else {
                    crate::material::warning()
                },
                if self.mode == LargeFileDeleteMode::Permanent {
                    "永久删除不可恢复；候选文件会逐项复核身份。"
                } else {
                    "所选文件将移入 Windows 回收站。"
                },
            );
            ui.checkbox(&mut self.confirmed, "我确认处理所选大文件");
            ui.horizontal(|ui| {
                let phrase = self.mode.confirmation();
                ui.label(format!("输入 {phrase}"));
                ui.add(TextEdit::singleline(&mut self.confirmation).desired_width(250.0));
                if ui
                    .add_enabled(
                        !self.operation_blocked(host_busy)
                            && self.confirmed
                            && self.confirmation == phrase
                            && !self.selected.is_empty(),
                        egui::Button::new("处理所选文件"),
                    )
                    .clicked()
                {
                    self.start_delete(host_busy);
                }
            });
        }
    }

    fn show_file_row(
        &mut self,
        ui: &mut egui::Ui,
        file: &KuduLargeFileEntry,
        result: &KuduLargeFileScanResult,
        host_busy: bool,
    ) {
        ui.horizontal(|ui| {
            let mut selected = self.selected.contains(&file.id);
            if ui
                .add_enabled(
                    !self.operation_blocked(host_busy),
                    egui::Checkbox::new(
                        &mut selected,
                        format!(
                            "{:.2} MiB · {} · {}",
                            file.size as f64 / 1_048_576.0,
                            file.extension,
                            file.path
                        ),
                    ),
                )
                .changed()
            {
                if selected && self.selected.len() < KUDU_LARGE_FILE_MAX_SELECTION {
                    self.selected.insert(file.id.clone());
                } else if selected {
                    self.error = Some(format!(
                        "单次最多选择 {KUDU_LARGE_FILE_MAX_SELECTION} 个文件。"
                    ));
                } else {
                    self.selected.remove(&file.id);
                }
                self.confirmation.clear();
                self.confirmed = false;
            }
            if ui
                .add_enabled(
                    !self.operation_blocked(host_busy),
                    egui::Button::new("打开位置"),
                )
                .clicked()
            {
                self.start_reveal(result.scan_id.clone(), file.id.clone(), host_busy);
            }
        });
    }

    fn show_delete_result(&self, ui: &mut egui::Ui, result: &KuduLargeFileDeleteResult) {
        ui.label(format!(
            "处理完成：{} 项成功，{} 项失败，释放空间约 {:.2} MiB。",
            result.deleted_ids.len(),
            result.failed.len(),
            result.bytes_recovered as f64 / 1_048_576.0
        ));
        for (id, error) in &result.failed {
            let path = self
                .result
                .as_ref()
                .and_then(|scan| scan.files.iter().find(|file| &file.id == id))
                .map(|file| file.path.as_str())
                .unwrap_or(id);
            ui.colored_label(crate::material::error(), format!("{path}：{error}"));
        }
    }

    fn start_scan(&mut self, host_busy: bool) {
        if host_busy || self.is_busy() || self.directory.trim().is_empty() {
            return;
        }
        self.entry_scan_pending = false;
        let provider = Arc::clone(&self.provider);
        let directory = self.directory.clone();
        let min_size = u64::from(self.minimum_mb).saturating_mul(1_048_576);
        let depth = self.depth.clamp(1, 50);
        let exclusions = self.exclusions.clone();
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
            let result = provider.scan(
                &directory,
                min_size,
                depth,
                &exclusions,
                &cancellation,
                &report,
            );
            let _ = sender.send(result);
        });
        self.scan_receiver = Some(receiver);
        self.scan_running = true;
        self.result = None;
        self.selected.clear();
        self.confirmation.clear();
        self.confirmed = false;
        self.delete_result = None;
        self.error = None;
        self.log_messages
            .push("开始扫描 Kudu 大文件候选。".to_owned());
    }

    fn cancel_scan(&mut self) {
        if self.scan_running {
            self.scan_cancellation.cancel();
            self.log_messages.push("已请求停止大文件扫描。".to_owned());
        }
    }

    fn poll_scan(&mut self, context: &egui::Context) {
        let received = self
            .scan_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(Ok(result))) => {
                self.scan_receiver = None;
                self.scan_running = false;
                self.selected.clear();
                self.shown = 50;
                self.log_messages.push(format!(
                    "Kudu 大文件扫描完成：扫描 {} 个文件，发现 {} 项候选。",
                    result.total_files_scanned,
                    result.files.len()
                ));
                self.result = Some(result);
            }
            Some(Ok(Err(error))) => {
                self.scan_receiver = None;
                self.scan_running = false;
                if error.contains("扫描已取消") {
                    self.log_messages.push(error);
                } else {
                    self.error = Some(error.clone());
                    self.log_messages
                        .push(format!("Kudu 大文件扫描失败：{error}"));
                }
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.scan_receiver = None;
                self.scan_running = false;
                self.error = Some("大文件扫描任务意外退出。".to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.scan_running {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn start_delete(&mut self, host_busy: bool) {
        if host_busy
            || self.is_busy()
            || !self.confirmed
            || self.confirmation != self.mode.confirmation()
            || self.selected.is_empty()
            || self.selected.len() > KUDU_LARGE_FILE_MAX_SELECTION
        {
            return;
        }
        let Some(result) = self.result.as_ref() else {
            return;
        };
        let provider = Arc::clone(&self.provider);
        let scan_id = result.scan_id.clone();
        let ids = self.selected.iter().cloned().collect::<Vec<_>>();
        let mode = self.mode;
        let confirmation = self.confirmation.clone();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(provider.delete_selected(&scan_id, &ids, mode, &confirmation));
        });
        self.delete_receiver = Some(receiver);
        self.delete_running = true;
        self.error = None;
    }

    fn try_start_entry_scan(&mut self, host_busy: bool) {
        if self.entry_scan_pending
            && !host_busy
            && !self.is_busy()
            && self
                .entry_local_drive_roots
                .iter()
                .any(|root| path_is_under_local_drive(&self.directory, root))
        {
            self.start_scan(host_busy);
        }
    }

    fn poll_delete(&mut self, context: &egui::Context) {
        let received = self
            .delete_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(Ok(result))) => {
                self.delete_receiver = None;
                self.delete_running = false;
                if let Some(scan) = self.result.as_mut() {
                    let deleted = result.deleted_ids.iter().collect::<BTreeSet<_>>();
                    scan.files.retain(|file| !deleted.contains(&file.id));
                }
                self.selected.clear();
                self.confirmation.clear();
                self.confirmed = false;
                self.log_messages.push(format!(
                    "Kudu 大文件处理完成：{} 项成功，{} 项失败，释放空间约 {:.2} MB。",
                    result.deleted_ids.len(),
                    result.failed.len(),
                    result.bytes_recovered as f64 / 1_048_576.0
                ));
                self.delete_result = Some(result);
            }
            Some(Ok(Err(error))) => {
                self.delete_receiver = None;
                self.delete_running = false;
                self.error = Some(error.clone());
                self.log_messages
                    .push(format!("Kudu 大文件处理失败：{error}"));
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.delete_receiver = None;
                self.delete_running = false;
                self.error = Some("大文件删除任务意外退出。".to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.delete_running {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn start_reveal(&mut self, scan_id: String, id: String, host_busy: bool) {
        if host_busy || self.is_busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(provider.reveal(&scan_id, &id));
        });
        self.reveal_receiver = Some(receiver);
        self.reveal_running = true;
        self.error = None;
    }

    fn poll_reveal(&mut self, context: &egui::Context) {
        let received = self
            .reveal_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(Ok(()))) => {
                self.reveal_receiver = None;
                self.reveal_running = false;
            }
            Some(Ok(Err(error))) => {
                self.reveal_receiver = None;
                self.reveal_running = false;
                self.error = Some(error.clone());
                self.log_messages
                    .push(format!("打开大文件位置失败：{error}"));
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.reveal_receiver = None;
                self.reveal_running = false;
                self.error = Some("打开大文件位置任务意外退出。".to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.reveal_running {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn invalidate_preview(&mut self) {
        self.result = None;
        self.selected.clear();
        self.confirmation.clear();
        self.confirmed = false;
        self.delete_result = None;
        self.error = None;
    }

    fn operation_blocked(&self, host_busy: bool) -> bool {
        host_busy || self.is_busy()
    }
}

fn path_is_under_local_drive(path: &str, root: &str) -> bool {
    let path = path.trim();
    if path.starts_with("\\\\") || path.starts_with("//") {
        return false;
    }
    let bytes = path.as_bytes();
    if bytes.len() < 3
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || !matches!(bytes[2], b'\\' | b'/')
    {
        return false;
    }
    let root = root.trim().trim_end_matches(['\\', '/']);
    root.len() == 2 && root.eq_ignore_ascii_case(&path[..2])
}
