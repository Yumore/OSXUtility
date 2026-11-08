use app_core::cancellation::CancellationToken;
use app_core::kudu_empty_folders::{
    EmptyFolderDeleteMode, KuduEmptyFolderDeleteResult, KuduEmptyFolderProgress,
    KuduEmptyFolderProvider, KuduEmptyFolderScanResult, KUDU_EMPTY_FOLDER_MAX_SELECTION,
};
use crate::responsive_layout;
use eframe::egui::{self, TextEdit};
use std::collections::BTreeSet;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

const PAGE_SIZE: usize = 50;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Operation {
    Scan,
    Delete,
    Reveal,
}

enum WorkerMessage {
    Scan(Result<KuduEmptyFolderScanResult, String>),
    Delete(Result<KuduEmptyFolderDeleteResult, String>),
    Reveal(Result<(), String>),
}

/// Kudu empty-folder scanning, preview, and cleanup UI.
pub struct KuduEmptyFoldersPanel {
    provider: Arc<dyn KuduEmptyFolderProvider>,
    directory: String,
    depth: usize,
    exclusions: Vec<String>,
    exclusion_input: String,
    result: Option<KuduEmptyFolderScanResult>,
    progress: Arc<Mutex<Option<KuduEmptyFolderProgress>>>,
    cancellation: CancellationToken,
    selected: BTreeSet<String>,
    shown: usize,
    mode: EmptyFolderDeleteMode,
    confirmation: String,
    confirmed: bool,
    delete_result: Option<KuduEmptyFolderDeleteResult>,
    error: Option<String>,
    operation: Option<Operation>,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    log_messages: Vec<String>,
    entry_scan_pending: bool,
    entry_local_drive_roots: Vec<String>,
}

impl KuduEmptyFoldersPanel {
    pub fn new(provider: Arc<dyn KuduEmptyFolderProvider>) -> Self {
        Self {
            provider,
            directory: String::new(),
            depth: 20,
            exclusions: [
                "node_modules",
                "$Recycle.Bin",
                "System Volume Information",
                "Chrome",
                "Firefox",
                "Edge",
                "BraveSoftware",
                "Opera",
                "Vivaldi",
                "Cache",
                "Code Cache",
                "GPUCache",
                "ShaderCache",
                "GrShaderCache",
                "DawnCache",
                "CacheStorage",
                "Service Worker",
                "IndexedDB",
                "Crashpad",
                "BrowserMetrics",
                "Safe Browsing",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            exclusion_input: String::new(),
            result: None,
            progress: Arc::new(Mutex::new(None)),
            cancellation: CancellationToken::default(),
            selected: BTreeSet::new(),
            shown: PAGE_SIZE,
            mode: EmptyFolderDeleteMode::Recycle,
            confirmation: String::new(),
            confirmed: false,
            delete_result: None,
            error: None,
            operation: None,
            receiver: None,
            log_messages: Vec::new(),
            entry_scan_pending: false,
            entry_local_drive_roots: Vec::new(),
        }
    }

    pub fn is_busy(&self) -> bool {
        self.operation.is_some()
    }

    pub(crate) fn current_task_progress(&self) -> Option<crate::background_task_center::PanelTaskProgress> {
        if self.operation != Some(Operation::Scan) {
            return None;
        }
        let progress = self.progress.lock().ok()?.clone()?;
        Some(crate::background_task_center::PanelTaskProgress::new(
            "扫描空目录",
            None,
            None,
            format!(
                "已扫描 {} 个目录，发现 {} 个空目录；当前路径：{}。",
                progress.folders_scanned, progress.empty_found, progress.current_path
            ),
        ))
    }

    /// Returns activity-log entries generated since the previous drain.
    pub fn take_log_messages(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log_messages)
    }

    pub fn refresh_on_entry(&mut self, local_drive_roots: &[String]) {
        self.entry_local_drive_roots = local_drive_roots.to_vec();
        self.entry_scan_pending = true;
        self.try_start_entry_scan(false);
    }

    pub fn clear_entry_scan_pending(&mut self) {
        self.entry_scan_pending = false;
    }

    /// Renders this directly-addressable feature and polls its worker once per frame.
    pub fn show(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        self.poll(ui.ctx());
        self.show_contents(ui, host_busy);
    }

    /// Hosts may poll this while the panel is hidden to keep operation state current.
    pub fn poll(&mut self, context: &egui::Context) {
        self.poll_worker();
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn show_contents(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.label("选择目录递归扫描空文件夹；默认深度 20 并自动选中结果。系统/应用保护路径、隐藏目录、重解析点和排除项不会作为清理目标。回收站是默认模式；永久删除需要单独确认。");
        let controls_busy = host_busy || self.is_busy();

        let mut start_scan = false;
        responsive_layout::field_row(ui, |ui| {
            responsive_layout::field_group(ui, "扫描目录", 250.0, |ui, width| {
                ui.horizontal(|ui| {
                    let directory = ui.add_enabled(
                        !controls_busy,
                        TextEdit::singleline(&mut self.directory)
                            .desired_width((width - 100.0).clamp(100.0, 320.0))
                            .hint_text("输入目录后按 Enter 分析"),
                    );
                    let directory_changed = directory.changed();
                    let submit_directory = directory.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    if directory_changed {
                        self.invalidate_preview();
                    }
                    if ui
                        .add_enabled(!controls_busy, egui::Button::new("选择目录…"))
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
                    !controls_busy && !self.directory.trim().is_empty(),
                    egui::Button::new("重新扫描"),
                )
                .clicked()
            {
                start_scan = true;
            }
            if ui
                .add_enabled(
                    self.operation == Some(Operation::Scan)
                        && !self.cancellation.is_cancelled(),
                    egui::Button::new("取消扫描"),
                )
                .clicked()
            {
                self.cancellation.cancel();
            }
        });
        self.try_start_entry_scan(host_busy);
        if start_scan {
            self.start_scan();
        }

        responsive_layout::field_row(ui, |ui| {
            responsive_layout::field_group(ui, "最大深度", 70.0, |ui, _| {
                if ui
                    .add_enabled(
                        !controls_busy,
                        egui::DragValue::new(&mut self.depth).clamp_range(1..=50),
                    )
                    .changed()
                {
                    self.invalidate_preview();
                }
            });
            responsive_layout::field_group(ui, "名称排除", 230.0, |ui, width| {
                ui.horizontal(|ui| {
                    ui.add_enabled(
                        !controls_busy,
                        TextEdit::singleline(&mut self.exclusion_input)
                            .desired_width(width.min(160.0))
                            .hint_text("例如 node_modules"),
                    );
                    if ui
                        .add_enabled(
                            !controls_busy && !self.exclusion_input.trim().is_empty(),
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

        let mut remove_exclusion = None;
        ui.horizontal_wrapped(|ui| {
            for (index, pattern) in self.exclusions.iter().enumerate() {
                ui.label(pattern);
                if ui
                    .add_enabled(!controls_busy, egui::Button::new("×"))
                    .clicked()
                {
                    remove_exclusion = Some(index);
                }
            }
        });
        if let Some(index) = remove_exclusion {
            self.exclusions.remove(index);
            self.invalidate_preview();
        }

        if let Some(error) = &self.error {
            ui.colored_label(crate::material::error(), error);
        }
        if let Some(result) = self.result.clone() {
            self.render_scan_result(ui, &result, controls_busy);
        }
        if let Some(result) = &self.delete_result {
            self.render_delete_result(ui, result);
        }
    }

    fn render_scan_result(
        &mut self,
        ui: &mut egui::Ui,
        result: &KuduEmptyFolderScanResult,
        controls_busy: bool,
    ) {
        ui.label(format!(
            "目录：{} · 扫描 {} 个目录 · {} ms · 发现 {} 个空文件夹",
            result.directory,
            result.total_folders_scanned,
            result.duration_ms,
            result.folders.len()
        ));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!controls_busy, egui::Button::new("全选"))
                .clicked()
            {
                self.selected = result
                    .folders
                    .iter()
                    .take(KUDU_EMPTY_FOLDER_MAX_SELECTION)
                    .map(|folder| folder.id.clone())
                    .collect();
                self.invalidate_confirmation();
            }
            if ui
                .add_enabled(!controls_busy, egui::Button::new("取消全选"))
                .clicked()
            {
                self.selected.clear();
                self.invalidate_confirmation();
            }
            ui.label(format!("已选 {} 项", self.selected.len()));
            ui.label("删除方式");
            let previous_mode = self.mode;
            ui.add_enabled_ui(!controls_busy, |ui| {
                egui::ComboBox::from_id_source("kudu_empty_folders_panel_delete_mode")
                    .selected_text(match self.mode {
                        EmptyFolderDeleteMode::Recycle => "移入回收站（可还原）",
                        EmptyFolderDeleteMode::Permanent => "永久删除",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.mode,
                            EmptyFolderDeleteMode::Recycle,
                            "移入回收站（可还原）",
                        );
                        ui.selectable_value(
                            &mut self.mode,
                            EmptyFolderDeleteMode::Permanent,
                            "永久删除",
                        );
                    });
            });
            if previous_mode != self.mode {
                self.invalidate_confirmation();
            }
        });

        if result.folders.len() > KUDU_EMPTY_FOLDER_MAX_SELECTION {
            ui.colored_label(
                crate::material::warning(),
                format!("单次最多处理 {KUDU_EMPTY_FOLDER_MAX_SELECTION} 项；当前结果超出上限。"),
            );
        }

        egui::ScrollArea::vertical()
            .max_height(240.0)
            .show(ui, |ui| {
                for folder in result.folders.iter().take(self.shown) {
                    let mut selected = self.selected.contains(&folder.id);
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !controls_busy,
                                egui::Checkbox::new(&mut selected, &folder.path),
                            )
                            .changed()
                        {
                            if selected && self.selected.len() < KUDU_EMPTY_FOLDER_MAX_SELECTION {
                                self.selected.insert(folder.id.clone());
                            } else if selected {
                                self.error = Some(format!(
                                    "单次最多选择 {KUDU_EMPTY_FOLDER_MAX_SELECTION} 个目录。"
                                ));
                            } else {
                                self.selected.remove(&folder.id);
                            }
                            self.invalidate_confirmation();
                        }
                        ui.label(format!("深度 {}", folder.depth));
                        if ui
                            .add_enabled(!controls_busy, egui::Button::new("打开位置"))
                            .clicked()
                        {
                            self.start_reveal(result.scan_id.clone(), folder.id.clone());
                        }
                    });
                }
            });

        if self.shown < result.folders.len() && ui.button("显示后续 50 个目录").clicked() {
            self.shown = self.shown.saturating_add(PAGE_SIZE);
        }

        self.render_confirmation(ui, controls_busy);
    }

    fn render_confirmation(&mut self, ui: &mut egui::Ui, controls_busy: bool) {
        if self.selected.is_empty() {
            return;
        }
        let phrase = self.mode.confirmation();
        ui.colored_label(
            if self.mode == EmptyFolderDeleteMode::Permanent {
                crate::material::error()
            } else {
                crate::material::warning()
            },
            if self.mode == EmptyFolderDeleteMode::Permanent {
                "永久删除不可恢复；每个目录删除前都会再次核对身份、保护范围和空状态。"
            } else {
                "所选空文件夹将移入 Windows 回收站。"
            },
        );
        ui.add_enabled_ui(!controls_busy, |ui| {
            ui.checkbox(&mut self.confirmed, "我确认处理所选空文件夹");
        });
        ui.horizontal(|ui| {
            ui.label(format!("输入 {phrase}"));
            ui.add_enabled(
                !controls_busy,
                TextEdit::singleline(&mut self.confirmation).desired_width(240.0),
            );
            if ui
                .add_enabled(
                    !controls_busy
                        && self.confirmed
                        && self.confirmation == phrase
                        && self.selected.len() <= KUDU_EMPTY_FOLDER_MAX_SELECTION,
                    egui::Button::new("处理所选目录"),
                )
                .clicked()
            {
                self.start_delete();
            }
        });
    }

    fn render_delete_result(&self, ui: &mut egui::Ui, result: &KuduEmptyFolderDeleteResult) {
        ui.label(format!(
            "处理完成：{} 项成功，{} 项失败。",
            result.deleted_ids.len(),
            result.failed.len()
        ));
        for (id, error) in &result.failed {
            let path = self
                .result
                .as_ref()
                .and_then(|scan| scan.folders.iter().find(|folder| &folder.id == id))
                .map(|folder| folder.path.as_str())
                .unwrap_or(id);
            ui.colored_label(crate::material::error(), format!("{path}：{error}"));
        }
    }

    fn start_scan(&mut self) {
        if self.is_busy() || self.directory.trim().is_empty() {
            return;
        }
        self.entry_scan_pending = false;
        let provider = Arc::clone(&self.provider);
        let directory = self.directory.clone();
        let depth = self.depth.clamp(1, 50);
        let exclusions = self.exclusions.clone();
        let cancellation = CancellationToken::default();
        self.cancellation = cancellation.clone();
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
            let result = provider.scan(&directory, depth, &exclusions, &cancellation, &report);
            let _ = sender.send(WorkerMessage::Scan(result));
        });
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Scan);
        self.result = None;
        self.selected.clear();
        self.confirmation.clear();
        self.confirmed = false;
        self.delete_result = None;
        self.error = None;
        self.log_messages
            .push("开始扫描 Kudu 空文件夹候选。".to_owned());
    }

    fn start_delete(&mut self) {
        if self.is_busy()
            || !self.confirmed
            || self.confirmation != self.mode.confirmation()
            || self.selected.is_empty()
            || self.selected.len() > KUDU_EMPTY_FOLDER_MAX_SELECTION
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
            let _ = sender.send(WorkerMessage::Delete(provider.delete_selected(
                &scan_id,
                &ids,
                mode,
                &confirmation,
            )));
        });
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Delete);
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
            self.start_scan();
        }
    }

    fn start_reveal(&mut self, scan_id: String, id: String) {
        if self.is_busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(WorkerMessage::Reveal(provider.reveal(&scan_id, &id)));
        });
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Reveal);
        self.error = None;
    }

    fn invalidate_preview(&mut self) {
        self.result = None;
        self.selected.clear();
        self.invalidate_confirmation();
        self.delete_result = None;
        self.error = None;
    }

    fn invalidate_confirmation(&mut self) {
        self.confirmation.clear();
        self.confirmed = false;
    }

    fn poll_worker(&mut self) {
        let received = self.receiver.as_ref().map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(WorkerMessage::Scan(Ok(result)))) => {
                self.receiver = None;
                self.operation = None;
                self.selected = result
                    .folders
                    .iter()
                    .take(KUDU_EMPTY_FOLDER_MAX_SELECTION)
                    .map(|folder| folder.id.clone())
                    .collect();
                self.shown = PAGE_SIZE;
                self.log_messages.push(format!(
                    "Kudu 空文件夹扫描完成：发现 {} 项，扫描 {} 个目录。",
                    result.folders.len(),
                    result.total_folders_scanned
                ));
                self.result = Some(result);
            }
            Some(Ok(WorkerMessage::Scan(Err(error)))) => {
                self.receiver = None;
                self.operation = None;
                if !error.contains("扫描已取消") {
                    self.error = Some(error.clone());
                    self.log_messages
                        .push(format!("Kudu 空文件夹扫描失败：{error}"));
                } else {
                    self.log_messages.push(error);
                }
            }
            Some(Ok(WorkerMessage::Delete(Ok(result)))) => {
                self.receiver = None;
                self.operation = None;
                if let Some(scan) = self.result.as_mut() {
                    let deleted = result.deleted_ids.iter().collect::<BTreeSet<_>>();
                    scan.folders.retain(|folder| !deleted.contains(&folder.id));
                }
                self.selected.clear();
                self.invalidate_confirmation();
                self.log_messages.push(format!(
                    "Kudu 空文件夹处理完成：移除 {} 项，失败 {} 项。",
                    result.deleted_ids.len(),
                    result.failed.len()
                ));
                self.delete_result = Some(result);
            }
            Some(Ok(WorkerMessage::Delete(Err(error)))) => {
                self.receiver = None;
                self.operation = None;
                self.error = Some(error.clone());
                self.log_messages
                    .push(format!("Kudu 空文件夹处理失败：{error}"));
            }
            Some(Ok(WorkerMessage::Reveal(Ok(())))) => {
                self.receiver = None;
                self.operation = None;
            }
            Some(Ok(WorkerMessage::Reveal(Err(error)))) => {
                self.receiver = None;
                self.operation = None;
                self.error = Some(error.clone());
                self.log_messages
                    .push(format!("打开空文件夹位置失败：{error}"));
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                let message = match self.operation {
                    Some(Operation::Scan) => "空文件夹扫描任务意外退出。",
                    Some(Operation::Delete) => "空文件夹删除任务意外退出。",
                    Some(Operation::Reveal) => "打开空文件夹位置任务意外退出。",
                    None => return,
                };
                self.receiver = None;
                self.operation = None;
                self.error = Some(message.to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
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
