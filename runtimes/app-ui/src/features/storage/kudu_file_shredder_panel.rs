use app_core::cancellation::CancellationToken;
use app_core::kudu_file_shredder::{
    KuduFileShredderProvider, KuduShredProgress, KuduShredResult, KuduShredScanResult,
    KUDU_FILE_SHREDDER_CONFIRMATION, KUDU_FILE_SHREDDER_MAX_SELECTIONS,
};
use eframe::egui::{self, TextEdit};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

type ScanResult = Result<KuduShredScanResult, String>;
type ShredResult = Result<KuduShredResult, String>;

pub struct KuduFileShredderPanel {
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
    log_messages: Vec<String>,
}

impl KuduFileShredderPanel {
    pub fn new(provider: Arc<dyn KuduFileShredderProvider>) -> Self {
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
            log_messages: Vec::new(),
        }
    }

    pub fn is_busy(&self) -> bool {
        self.scan_running || self.running
    }

    pub(crate) fn current_task_progress(&self) -> Option<crate::background_task_center::PanelTaskProgress> {
        if !self.running {
            return None;
        }
        let progress = self.progress.lock().ok()?.clone()?;
        Some(crate::background_task_center::PanelTaskProgress::new(
            "粉碎所选文件",
            Some(progress.files_completed as u64),
            Some(progress.total_files as u64),
            format!(
                "当前文件：{}；已覆写 {} / {} 字节。",
                progress.current_path, progress.bytes_completed, progress.total_bytes
            ),
        ))
    }

    pub fn take_log_messages(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log_messages)
    }

    pub fn poll(&mut self, context: &egui::Context) {
        let scan_result = self
            .scan_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match scan_result {
            Some(Ok(Ok(result))) => {
                self.scan_receiver = None;
                self.scan_running = false;
                self.scan = Some(result);
                self.log_messages
                    .push("Kudu 文件粉碎候选扫描完成；请逐项核对路径。".to_owned());
            }
            Some(Ok(Err(error))) => {
                self.scan_receiver = None;
                self.scan_running = false;
                self.error = Some(error.clone());
                self.log_messages
                    .push(format!("Kudu 文件粉碎扫描失败：{error}"));
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.scan_receiver = None;
                self.scan_running = false;
                self.error = Some("文件粉碎扫描任务意外退出。".to_owned());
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
                if result.shredded_files > 0 {
                    self.scan = None;
                }
                self.log_messages.push(format!(
                    "Kudu 文件粉碎结束：完成 {} 个文件，失败 {} 个，覆写 {} 字节。",
                    result.shredded_files, result.failed_files, result.bytes_overwritten
                ));
                self.result = Some(result);
            }
            Some(Ok(Err(error))) => {
                self.result_receiver = None;
                self.running = false;
                self.error = Some(error.clone());
                self.log_messages
                    .push(format!("Kudu 文件粉碎失败：{error}"));
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.result_receiver = None;
                self.running = false;
                self.error = Some("文件粉碎任务意外退出。".to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }

        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        self.show_contents(ui, host_busy);
    }

    fn show_contents(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        let busy = host_busy || self.is_busy();
        ui.colored_label(
            crate::material::warning(),
            "不可逆操作：对普通文件执行随机数据和零值两遍覆写，再删除文件；完成后只尝试移除已核验身份的空目录。取消时保留当前部分覆写文件。SSD、写时复制、快照、云同步或存储固件可能保留副本，因此不能保证取证级擦除。请勿用于需要保留的文件。\n",
        );
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!busy, egui::Button::new("选择文件…"))
                .clicked()
            {
                if let Some(paths) = rfd::FileDialog::new().pick_files() {
                    self.start_scan(paths, host_busy);
                }
            }
            if ui
                .add_enabled(!busy, egui::Button::new("选择目录…"))
                .clicked()
            {
                if let Some(paths) = rfd::FileDialog::new().pick_folders() {
                    self.start_scan(paths, host_busy);
                }
            }
            if ui
                .add_enabled(self.is_busy(), egui::Button::new("取消"))
                .clicked()
            {
                self.cancel();
            }
        });

        if let Some(error) = &self.error {
            ui.colored_label(crate::material::error(), error);
        }
        if let Some(scan) = self.scan.clone() {
            self.show_scan(ui, scan, host_busy);
        }
        if let Some(result) = &self.result {
            ui.label(format!(
                "结果：完成 {} 个文件，失败 {} 个，覆写 {} 字节{}。",
                result.shredded_files,
                result.failed_files,
                result.bytes_overwritten,
                if result.cancelled { "；已取消" } else { "" }
            ));
            for error in &result.errors {
                ui.colored_label(
                    crate::material::error(),
                    format!("{}：{}", error.path, error.reason),
                );
            }
        }
    }

    fn show_scan(&mut self, ui: &mut egui::Ui, scan: KuduShredScanResult, host_busy: bool) {
        let busy = host_busy || self.is_busy();
        ui.label(format!(
            "扫描到 {} 个选择项，{} 个普通文件{}。跳过 {} 项。",
            scan.entries.len(),
            scan.entries
                .iter()
                .map(|entry| entry.file_count)
                .sum::<usize>(),
            if scan.depth_limited {
                "（目录深度达到 50 层限制）"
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
                            "{} · {} · {} 个文件 · {:.2} MB",
                            entry.name,
                            if entry.is_directory {
                                "目录"
                            } else {
                                "文件"
                            },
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
            ui.small(&entry.path);
        }
        if !self.selected.is_empty() {
            ui.checkbox(
                &mut self.confirmed,
                "我已核对每条路径，并接受不可恢复及存储介质的限制",
            );
            let confirmation_label = format!("输入 {}", KUDU_FILE_SHREDDER_CONFIRMATION);
            crate::responsive_layout::field_row(ui, |ui| {
                crate::responsive_layout::field_group(
                    ui,
                    &confirmation_label,
                    260.0,
                    |ui, width| {
                        ui.add(
                            TextEdit::singleline(&mut self.confirmation)
                                .desired_width(width.min(260.0)),
                        );
                    },
                );
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !busy
                            && self.confirmed
                            && self.confirmation == KUDU_FILE_SHREDDER_CONFIRMATION,
                        egui::Button::new("粉碎所选文件"),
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
        self.log_messages
            .push("开始扫描 Kudu 文件粉碎候选。".to_owned());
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
        let selected_count = ids.len();
        let confirmation = self.confirmation.clone();
        let cancellation = CancellationToken::default();
        self.scan_cancellation = cancellation.clone();
        let progress = Arc::clone(&self.progress);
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
        self.log_messages
            .push(format!("开始粉碎 {} 个 Kudu 选择项。", selected_count));
    }

    fn cancel(&mut self) {
        if self.is_busy() {
            self.scan_cancellation.cancel();
            self.log_messages
                .push("已请求取消 Kudu 文件粉碎；当前文件完成情况会保留。".to_owned());
        }
    }
}
