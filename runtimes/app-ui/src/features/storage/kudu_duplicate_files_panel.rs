use app_core::cancellation::CancellationToken;
use app_core::kudu_duplicates::{
    KuduDuplicateDeleteMode, KuduDuplicateDeleteResult, KuduDuplicateFile, KuduDuplicateProvider,
    KuduDuplicateScanOptions, KuduDuplicateScanProgress, KuduDuplicateScanResult,
    KUDU_DUPLICATE_MAX_SELECTION,
};
use crate::responsive_layout;
use eframe::egui::{self, TextEdit};
use std::collections::BTreeSet;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Operation {
    Scan,
    Delete,
    Reveal,
}

enum WorkerMessage {
    Scan {
        generation: u64,
        config: DuplicateScanConfig,
        result: Result<KuduDuplicateScanResult, String>,
    },
    Delete(Result<KuduDuplicateDeleteResult, String>),
    Reveal(Result<(), String>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct DuplicateScanConfig {
    directory: String,
    minimum_kb: u32,
    maximum_mb: Option<u32>,
    depth: usize,
    exclusions: Vec<String>,
    extensions: Vec<String>,
}

impl DuplicateScanConfig {
    fn options(&self) -> KuduDuplicateScanOptions {
        KuduDuplicateScanOptions {
            min_file_size: u64::from(self.minimum_kb).saturating_mul(1024),
            max_file_size: self
                .maximum_mb
                .map(|value| u64::from(value).saturating_mul(1_048_576)),
            exclude_patterns: self.exclusions.clone(),
            extension_filter: self.extensions.clone(),
            max_depth: self.depth,
        }
    }

    fn summary(&self) -> String {
        let maximum = self
            .maximum_mb
            .map(|value| format!("{value} MB"))
            .unwrap_or_else(|| "无".to_owned());
        let extensions = if self.extensions.is_empty() {
            "全部".to_owned()
        } else {
            self.extensions.join(", ")
        };
        let exclusions = if self.exclusions.is_empty() {
            "无".to_owned()
        } else {
            self.exclusions.join(", ")
        };
        format!(
            "最小 {} KB · 最大 {} · 深度 {} · 扩展名 {} · 排除 {}",
            self.minimum_kb, maximum, self.depth, extensions, exclusions
        )
    }
}

/// Kudu duplicate-file scanning, grouping, selection, and safe cleanup UI.
pub struct KuduDuplicateFilesPanel {
    provider: Arc<dyn KuduDuplicateProvider>,
    directory: String,
    minimum_kb: u32,
    maximum_mb: u32,
    no_maximum: bool,
    depth: usize,
    exclusions: Vec<String>,
    exclusion_input: String,
    extensions: Vec<String>,
    scan_result: Option<KuduDuplicateScanResult>,
    result_config: Option<DuplicateScanConfig>,
    scan_generation: u64,
    progress: Arc<Mutex<Option<KuduDuplicateScanProgress>>>,
    cancellation: CancellationToken,
    scan_selected: BTreeSet<String>,
    expanded_groups: BTreeSet<String>,
    mode: KuduDuplicateDeleteMode,
    confirmation: String,
    confirmed: bool,
    delete_result: Option<KuduDuplicateDeleteResult>,
    error: Option<String>,
    operation: Option<Operation>,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    log_messages: Vec<String>,
    entry_scan_pending: bool,
    entry_local_drive_roots: Vec<String>,
}

impl KuduDuplicateFilesPanel {
    pub fn new(provider: Arc<dyn KuduDuplicateProvider>) -> Self {
        Self {
            provider,
            directory: String::new(),
            minimum_kb: 1024,
            maximum_mb: 0,
            no_maximum: true,
            depth: 20,
            exclusions: ["node_modules", ".git", "$Recycle.Bin"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
            exclusion_input: String::new(),
            extensions: Vec::new(),
            scan_result: None,
            result_config: None,
            scan_generation: 0,
            progress: Arc::new(Mutex::new(None)),
            cancellation: CancellationToken::default(),
            scan_selected: BTreeSet::new(),
            expanded_groups: BTreeSet::new(),
            mode: KuduDuplicateDeleteMode::Recycle,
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
            progress.phase,
            Some(progress.progress_percent as u64),
            Some(100),
            format!(
                "已扫描 {} 个文件，发现 {} 组重复文件；当前路径：{}。",
                progress.files_scanned, progress.duplicates_found, progress.current_path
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
        ui.label("按文件大小、前 4 KiB 部分哈希和完整 SHA-256 分组。每组保留一个副本；硬链接不会作为可删除副本，处置前还会复核文件身份及剩余副本。");
        let controls_busy = host_busy || self.is_busy();

        let mut directory_changed = false;
        let mut start_scan = false;
        responsive_layout::field_row(ui, |ui| {
            responsive_layout::field_group(ui, "扫描目录", 250.0, |ui, width| {
                ui.horizontal(|ui| {
                    let directory = ui.add_enabled(
                        !controls_busy,
                        TextEdit::singleline(&mut self.directory)
                            .desired_width((width - 100.0).clamp(100.0, 360.0))
                            .hint_text("输入目录，按 Enter 分析"),
                    );
                    directory_changed |= directory.changed();
                    let submit_directory = directory.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    if ui
                        .add_enabled(!controls_busy, egui::Button::new("选择目录…"))
                        .clicked()
                    {
                        if let Some(path) = rfd::FileDialog::new().pick_folder() {
                            self.directory = path.to_string_lossy().into_owned();
                            directory_changed = true;
                            start_scan = true;
                        }
                    }
                    start_scan |= submit_directory && !self.directory.trim().is_empty();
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
        if directory_changed {
            self.invalidate_preview();
        }
        self.try_start_entry_scan(host_busy);
        if start_scan {
            self.start_scan();
        }

        self.render_size_and_depth_filters(ui, controls_busy);
        self.render_extension_filters(ui, controls_busy);
        self.render_exclusions(ui, controls_busy);

        if let Some(error) = &self.error {
            ui.colored_label(crate::material::error(), error);
        }
        if let Some(scan) = self.scan_result.clone() {
            self.render_scan_result(ui, &scan, controls_busy);
        }
        if let Some(result) = &self.delete_result {
            self.render_delete_result(ui, result);
        }
    }

    fn render_size_and_depth_filters(&mut self, ui: &mut egui::Ui, controls_busy: bool) {
        let mut changed = false;
        responsive_layout::field_row(ui, |ui| {
            responsive_layout::field_group(ui, "最小大小 KB", 80.0, |ui, _| {
                changed |= ui
                    .add_enabled(
                        !controls_busy,
                        egui::DragValue::new(&mut self.minimum_kb).clamp_range(0..=10_485_760),
                    )
                    .changed();
            });
            responsive_layout::field_group(ui, "最大大小 MB", 160.0, |ui, _| {
                ui.horizontal(|ui| {
                    changed |= ui
                        .add_enabled_ui(!controls_busy, |ui| {
                            ui.checkbox(&mut self.no_maximum, "无上限")
                        })
                        .inner
                        .changed();
                    changed |= ui
                        .add_enabled(
                            !controls_busy && !self.no_maximum,
                            egui::DragValue::new(&mut self.maximum_mb).clamp_range(1..=10_485_760),
                        )
                        .changed();
                });
            });
            responsive_layout::field_group(ui, "深度", 70.0, |ui, _| {
                changed |= ui
                    .add_enabled(
                        !controls_busy,
                        egui::DragValue::new(&mut self.depth).clamp_range(1..=50),
                    )
                    .changed();
            });
        });

        ui.horizontal_wrapped(|ui| {
            ui.label("最小大小预设:");
            for (label, value) in [
                ("100 KB", 100),
                ("1 MB", 1024),
                ("10 MB", 10 * 1024),
                ("100 MB", 100 * 1024),
            ] {
                if ui
                    .add_enabled(
                        !controls_busy,
                        egui::SelectableLabel::new(self.minimum_kb == value, label),
                    )
                    .clicked()
                {
                    self.minimum_kb = value;
                    changed = true;
                }
            }
        });
        if changed {
            self.invalidate_preview();
        }
    }

    fn render_extension_filters(&mut self, ui: &mut egui::Ui, controls_busy: bool) {
        const PRESETS: [(&str, &[&str]); 5] = [
            ("全部", &[]),
            (
                "图片",
                &[
                    ".jpg", ".jpeg", ".png", ".gif", ".bmp", ".webp", ".svg", ".ico", ".tiff",
                ],
            ),
            (
                "视频",
                &[".mp4", ".mkv", ".avi", ".mov", ".wmv", ".flv", ".webm"],
            ),
            (
                "音频",
                &[".mp3", ".flac", ".wav", ".aac", ".ogg", ".wma", ".m4a"],
            ),
            (
                "文档",
                &[
                    ".pdf", ".doc", ".docx", ".xls", ".xlsx", ".ppt", ".pptx", ".txt", ".csv",
                ],
            ),
        ];
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("扩展名:");
            for (label, extensions) in PRESETS {
                let selected = self
                    .extensions
                    .iter()
                    .map(String::as_str)
                    .eq(extensions.iter().copied());
                if ui
                    .add_enabled(!controls_busy, egui::SelectableLabel::new(selected, label))
                    .clicked()
                {
                    self.extensions = extensions.iter().map(|value| (*value).to_owned()).collect();
                    changed = true;
                }
            }
        });
        if changed {
            self.invalidate_preview();
        }
    }

    fn render_exclusions(&mut self, ui: &mut egui::Ui, controls_busy: bool) {
        let mut remove = None;
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("排除目录名:");
            for pattern in &self.exclusions {
                if ui
                    .add_enabled(!controls_busy, egui::Button::new(format!("{pattern} ×")))
                    .clicked()
                {
                    remove = Some(pattern.clone());
                }
            }
            changed |= ui
                .add_enabled(
                    !controls_busy,
                    TextEdit::singleline(&mut self.exclusion_input)
                        .desired_width(130.0)
                        .hint_text("添加名称"),
                )
                .changed();
            if ui
                .add_enabled(
                    !controls_busy && !self.exclusion_input.trim().is_empty(),
                    egui::Button::new("添加"),
                )
                .clicked()
            {
                let pattern = self.exclusion_input.trim().to_owned();
                if !pattern.is_empty() && !self.exclusions.contains(&pattern) {
                    self.exclusions.push(pattern);
                    changed = true;
                }
                self.exclusion_input.clear();
            }
        });
        if let Some(pattern) = remove {
            self.exclusions.retain(|value| value != &pattern);
            changed = true;
        }
        if changed {
            self.invalidate_preview();
        }
    }

    fn render_scan_result(
        &mut self,
        ui: &mut egui::Ui,
        scan: &KuduDuplicateScanResult,
        controls_busy: bool,
    ) {
        if let Some(config) = self.result_config.as_ref() {
            ui.strong(format!("候选所属扫描目录：{}", config.directory));
            ui.label(format!("扫描条件：{}", config.summary()));
        }
        ui.label(format!(
            "扫描 {} 个文件，发现 {} 个重复副本，预计可回收 {:.2} MiB · 用时 {:.1} 秒",
            scan.total_files_scanned,
            scan.total_duplicates,
            scan.total_reclaimable_bytes as f64 / 1_048_576.0,
            scan.duration_ms as f64 / 1000.0
        ));

        for group in &scan.groups {
            let open = self.expanded_groups.contains(&group.id);
            let primary_path = group
                .files
                .first()
                .map(|file| file.path.as_str())
                .unwrap_or("");
            let response = egui::CollapsingHeader::new(format!(
                "{} 个副本 · {:.2} MiB · {}",
                group.files.len(),
                group.reclaimable_bytes as f64 / 1_048_576.0,
                primary_path
            ))
            .id_source(&group.id)
            .default_open(open)
            .show(ui, |ui| {
                for (index, file) in group.files.iter().enumerate() {
                    self.render_file_row(ui, scan, file, index == 0, controls_busy);
                }
            });
            if response.header_response.clicked() {
                if open {
                    self.expanded_groups.remove(&group.id);
                } else {
                    self.expanded_groups.insert(group.id.clone());
                }
            }
        }

        ui.label(format!(
            "已选择 {} / {} 项",
            self.scan_selected.len(),
            KUDU_DUPLICATE_MAX_SELECTION
        ));
        let previous_mode = self.mode;
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!controls_busy, |ui| {
                ui.radio_value(
                    &mut self.mode,
                    KuduDuplicateDeleteMode::Recycle,
                    "移入回收站",
                );
                ui.radio_value(
                    &mut self.mode,
                    KuduDuplicateDeleteMode::Permanent,
                    "永久删除",
                );
            });
        });
        if previous_mode != self.mode {
            self.invalidate_confirmation();
        }

        ui.add_enabled_ui(!controls_busy, |ui| {
            ui.checkbox(&mut self.confirmed, "我已检查保留副本与删除范围");
        });
        let confirmation_label = format!("输入确认短语：{}", self.mode.confirmation());
        responsive_layout::field_row(ui, |ui| {
            responsive_layout::field_group(ui, &confirmation_label, 240.0, |ui, width| {
                ui.add_enabled(
                    !controls_busy,
                    TextEdit::singleline(&mut self.confirmation)
                        .desired_width(width.min(240.0)),
                );
            });
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !controls_busy
                        && self.confirmed
                        && self.confirmation == self.mode.confirmation()
                        && !self.scan_selected.is_empty()
                        && self.scan_selected.len() <= KUDU_DUPLICATE_MAX_SELECTION,
                    egui::Button::new("处理所选副本"),
                )
                .clicked()
            {
                self.start_delete();
            }
        });
    }

    fn render_file_row(
        &mut self,
        ui: &mut egui::Ui,
        scan: &KuduDuplicateScanResult,
        file: &KuduDuplicateFile,
        retained: bool,
        controls_busy: bool,
    ) {
        let mut selected = self.scan_selected.contains(&file.id);
        ui.horizontal(|ui| {
            let enabled = !controls_busy
                && !retained
                && !file.hard_linked
                && (selected || self.scan_selected.len() < KUDU_DUPLICATE_MAX_SELECTION);
            if ui
                .add_enabled(enabled, egui::Checkbox::new(&mut selected, ""))
                .changed()
            {
                if selected {
                    self.scan_selected.insert(file.id.clone());
                } else {
                    self.scan_selected.remove(&file.id);
                }
                self.invalidate_confirmation();
            }
            if retained {
                ui.strong("保留副本");
            } else if file.hard_linked {
                ui.weak("硬链接，不能删除");
            }
            ui.label(format!(
                "{} · {:.2} MiB",
                file.path,
                file.size as f64 / 1_048_576.0
            ));
            if ui
                .add_enabled(!controls_busy, egui::Button::new("打开位置"))
                .clicked()
            {
                self.start_reveal(scan.scan_id.clone(), file.id.clone());
            }
        });
    }

    fn render_delete_result(&self, ui: &mut egui::Ui, result: &KuduDuplicateDeleteResult) {
        ui.label(format!(
            "处置完成：{} 项成功，{} 项失败，释放空间 {:.2} MiB。",
            result.deleted_ids.len(),
            result.failed.len(),
            result.bytes_recovered as f64 / 1_048_576.0
        ));
        for (id, error) in &result.failed {
            let path = self
                .scan_result
                .as_ref()
                .and_then(|scan| {
                    scan.groups
                        .iter()
                        .flat_map(|group| &group.files)
                        .find(|file| &file.id == id)
                })
                .map(|file| file.path.as_str())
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
        let config = self.current_scan_config();
        let directory = config.directory.clone();
        let options = config.options();
        self.scan_generation = self.scan_generation.wrapping_add(1);
        let generation = self.scan_generation;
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
            let result = provider.scan(&directory, &options, &cancellation, &report);
            let _ = sender.send(WorkerMessage::Scan {
                generation,
                config,
                result,
            });
        });
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Scan);
        self.scan_result = None;
        self.result_config = None;
        self.scan_selected.clear();
        self.confirmation.clear();
        self.confirmed = false;
        self.delete_result = None;
        self.error = None;
        self.log_messages
            .push("开始扫描 Kudu 重复文件。".to_owned());
    }

    fn current_scan_config(&self) -> DuplicateScanConfig {
        DuplicateScanConfig {
            directory: self.directory.clone(),
            minimum_kb: self.minimum_kb,
            maximum_mb: (!self.no_maximum).then_some(self.maximum_mb),
            depth: self.depth,
            exclusions: self.exclusions.clone(),
            extensions: self.extensions.clone(),
        }
    }

    fn start_delete(&mut self) {
        if self.is_busy()
            || !self.confirmed
            || self.confirmation != self.mode.confirmation()
            || self.scan_selected.is_empty()
            || self.scan_selected.len() > KUDU_DUPLICATE_MAX_SELECTION
        {
            return;
        }
        let Some(scan_id) = self.scan_result.as_ref().map(|scan| scan.scan_id.clone()) else {
            return;
        };
        if self.result_config.as_ref() != Some(&self.current_scan_config()) {
            self.invalidate_preview();
            self.error = Some("扫描条件已更改；旧候选已作废，请重新扫描。".to_owned());
            return;
        }
        let selected_ids_are_current = self.scan_result.as_ref().is_some_and(|scan| {
            let candidate_ids = scan
                .groups
                .iter()
                .flat_map(|group| &group.files)
                .map(|file| file.id.as_str())
                .collect::<BTreeSet<_>>();
            self.scan_selected
                .iter()
                .all(|id| candidate_ids.contains(id.as_str()))
        });
        if !selected_ids_are_current {
            self.invalidate_preview();
            self.error = Some("候选项与当前扫描结果不匹配；旧候选已作废，请重新扫描。".to_owned());
            return;
        }
        let provider = Arc::clone(&self.provider);
        let ids = self.scan_selected.iter().cloned().collect::<Vec<_>>();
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

    fn invalidate_confirmation(&mut self) {
        self.confirmation.clear();
        self.confirmed = false;
    }

    fn invalidate_preview(&mut self) {
        if self.operation == Some(Operation::Scan) {
            self.cancellation.cancel();
        }
        self.scan_generation = self.scan_generation.wrapping_add(1);
        self.scan_result = None;
        self.result_config = None;
        self.scan_selected.clear();
        self.invalidate_confirmation();
        self.delete_result = None;
        self.error = None;
    }

    fn poll_worker(&mut self) {
        let received = self.receiver.as_ref().map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(WorkerMessage::Scan {
                generation,
                config,
                result,
            })) => {
                self.receiver = None;
                self.operation = None;
                if generation != self.scan_generation || config != self.current_scan_config() {
                    self.scan_result = None;
                    self.result_config = None;
                    self.scan_selected.clear();
                    self.invalidate_confirmation();
                    self.log_messages
                        .push("扫描条件已变更，已丢弃旧扫描结果。".to_owned());
                    return;
                }
                match result {
                    Ok(result) => {
                        self.scan_selected = result
                            .groups
                            .iter()
                            .flat_map(|group| group.files.iter().skip(1))
                            .filter(|file| !file.hard_linked)
                            .map(|file| file.id.clone())
                            .take(KUDU_DUPLICATE_MAX_SELECTION)
                            .collect();
                        if result.cancelled {
                            self.error = Some("扫描已取消，结果已丢弃。".to_owned());
                        }
                        self.result_config = Some(config);
                        self.scan_result = Some(result);
                    }
                    Err(error) => {
                        self.result_config = None;
                        self.error = Some(error);
                    }
                }
            }
            Some(Ok(WorkerMessage::Delete(Ok(result)))) => {
                self.receiver = None;
                self.operation = None;
                let deleted = result.deleted_ids.iter().cloned().collect::<BTreeSet<_>>();
                self.scan_selected.retain(|id| !deleted.contains(id));
                if let Some(scan) = self.scan_result.as_mut() {
                    for group in &mut scan.groups {
                        group.files.retain(|file| !deleted.contains(&file.id));
                        group.reclaimable_bytes = group
                            .files
                            .iter()
                            .skip(1)
                            .filter(|file| !file.hard_linked)
                            .count() as u64
                            * group.file_size;
                    }
                    scan.groups.retain(|group| group.files.len() >= 2);
                    scan.total_duplicates =
                        scan.groups.iter().map(|group| group.files.len() - 1).sum();
                    scan.total_reclaimable_bytes = scan
                        .groups
                        .iter()
                        .map(|group| group.reclaimable_bytes)
                        .sum();
                }
                self.delete_result = Some(result);
                self.invalidate_confirmation();
            }
            Some(Ok(WorkerMessage::Delete(Err(error)))) => {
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
                    Some(Operation::Scan) => "重复文件扫描任务意外退出。",
                    Some(Operation::Delete) => "重复文件处置任务意外退出。",
                    Some(Operation::Reveal) => "打开文件位置任务意外退出。",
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
