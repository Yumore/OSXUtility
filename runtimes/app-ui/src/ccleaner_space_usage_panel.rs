use app_core::cancellation::CancellationToken;
use app_core::ccleaner_space_usage::{
    CCleanerSpaceUsageProvider, SpaceCandidate, SpaceDeleteMode, SpaceDeleteProgress,
    SpaceDeleteResult, SpaceItemKind, SpaceScanOptions, SpaceScanProgress, SpaceScanResult,
    CCLEANER_SPACE_MAX_SELECTION,
};
use crate::responsive_layout;
use eframe::egui::{self, Color32, RichText, TextEdit};
use std::collections::BTreeSet;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

const MIB: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ActiveOperation {
    Scan,
    Delete,
    Reveal,
}

enum WorkerMessage {
    Scan(Result<SpaceScanResult, String>),
    Delete(Result<SpaceDeleteResult, String>),
    Reveal(Result<(), String>),
}

enum RowAction {
    None,
    Reveal(String),
}

/// Material panel for C Cleaner Plus top-level disk-usage analysis.
/// The result list is a read-only preview; actions require selection, a second review,
/// a mode-specific phrase, and backend identity/path/safety checks.
pub struct CCleanerSpaceUsagePanel {
    provider: Arc<dyn CCleanerSpaceUsageProvider>,
    available_roots: Vec<String>,
    selected_roots: BTreeSet<String>,
    custom_root: String,
    min_size_mib: u32,
    result: Option<SpaceScanResult>,
    selected: BTreeSet<String>,
    mode: SpaceDeleteMode,
    pending_confirmation: bool,
    confirmation: String,
    scan_progress: Arc<Mutex<Option<SpaceScanProgress>>>,
    delete_progress: Arc<Mutex<Option<SpaceDeleteProgress>>>,
    cancellation: CancellationToken,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    active_operation: Option<ActiveOperation>,
    entry_scan_pending: bool,
    delete_result: Option<SpaceDeleteResult>,
    delete_report: Vec<String>,
    error: Option<String>,
    notice: Option<String>,
}

impl CCleanerSpaceUsagePanel {
    pub fn new(provider: Arc<dyn CCleanerSpaceUsageProvider>) -> Self {
        let available_roots = provider.available_roots();
        let selected_roots = available_roots
            .iter()
            .find(|root| root.starts_with("C:"))
            .or_else(|| available_roots.first())
            .cloned()
            .into_iter()
            .collect();
        Self {
            provider,
            available_roots,
            selected_roots,
            custom_root: String::new(),
            min_size_mib: 100,
            result: None,
            selected: BTreeSet::new(),
            mode: SpaceDeleteMode::Recycle,
            pending_confirmation: false,
            confirmation: String::new(),
            scan_progress: Arc::new(Mutex::new(None)),
            delete_progress: Arc::new(Mutex::new(None)),
            cancellation: CancellationToken::default(),
            receiver: None,
            active_operation: None,
            entry_scan_pending: false,
            delete_result: None,
            delete_report: Vec::new(),
            error: None,
            notice: None,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.active_operation.is_some()
    }

    pub(crate) fn current_task_progress(&self) -> Option<crate::background_task_center::PanelTaskProgress> {
        match self.active_operation? {
            ActiveOperation::Scan => {
                let progress = self.scan_progress.lock().ok()?.clone()?;
                let message = if self.cancellation.is_cancelled() {
                    format!(
                        "已请求停止；当前目录：{}；已扫描 {} 项，发现 {} 项。",
                        progress.current_root, progress.scanned_entries, progress.candidates_found
                    )
                } else {
                    format!(
                        "当前目录：{}；已扫描 {} 项，发现 {} 项。",
                        progress.current_root, progress.scanned_entries, progress.candidates_found
                    )
                };
                Some(crate::background_task_center::PanelTaskProgress::new(
                    "分析清理规则空间",
                    None,
                    None,
                    message,
                ))
            }
            ActiveOperation::Delete => {
                let progress = self.delete_progress.lock().ok()?.clone()?;
                let message = if self.cancellation.is_cancelled() {
                    format!(
                        "已请求停止；当前文件操作可能先完成。当前项：{}",
                        progress.current_path
                    )
                } else {
                    progress.current_path
                };
                Some(crate::background_task_center::PanelTaskProgress::new(
                    "处置清理规则项目",
                    Some(progress.completed as u64),
                    Some(progress.total as u64),
                    message,
                ))
            }
            ActiveOperation::Reveal => None,
        }
    }

    pub fn refresh_on_entry(&mut self) {
        self.entry_scan_pending = true;
        if !self.has_local_entry_target() {
            self.error = Some(
                "分类自动分析只接受本机普通目录；UNC、远程盘和经过目录联接的路径不会自动扫描。"
                    .to_owned(),
            );
            return;
        }
        self.try_start_entry_scan(false);
    }

    pub fn clear_entry_scan_pending(&mut self) {
        self.entry_scan_pending = false;
    }

    pub fn poll(&mut self, context: &egui::Context) {
        self.poll_worker();
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(120));
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        self.poll(ui.ctx());
        self.show_contents(ui, host_busy);
    }

    fn show_contents(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.label("统计所选磁盘或指定目录下的一级文件和目录；目录大小递归计算。默认最小 100 MiB，最多显示 200 项。");
        ui.label("扫描只读，候选默认全部未勾选。仅扫描完整、无重解析点/不支持类型且身份可复核的普通文件或目录可处置；目录将逐项按身份句柄处理。硬链接、只读项目或受保护路径会失败关闭。");
        ui.colored_label(
            Color32::from_rgb(135, 92, 30),
            "回收站操作调用 Windows Shell 路径 API；执行前复核目录树和 FileIdentity，但仍有极窄的路径/目录树替换竞态。永久删除逐项按复核后的文件或目录句柄处理；任何节点失败都会停止并报告部分变化，随后重新扫描。",
        );
        ui.add_space(8.0);

        let editing_enabled = !host_busy && !self.is_busy() && !self.pending_confirmation;
        let mut scan_options_changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("磁盘");
            for root in self.available_roots.clone() {
                let mut checked = self.selected_roots.contains(&root);
                if ui
                    .add_enabled(
                        editing_enabled && self.custom_root.trim().is_empty(),
                        egui::Checkbox::new(&mut checked, &root),
                    )
                    .changed()
                {
                    if checked {
                        self.selected_roots.insert(root.clone());
                    } else {
                        self.selected_roots.remove(&root);
                    }
                    scan_options_changed = true;
                }
            }
        });
        responsive_layout::field_row(ui, |ui| {
            responsive_layout::field_group(ui, "指定目录", 240.0, |ui, width| {
                ui.horizontal(|ui| {
                    scan_options_changed |= ui
                        .add_enabled(
                            editing_enabled,
                            TextEdit::singleline(&mut self.custom_root)
                                .desired_width((width - 92.0).clamp(100.0, 340.0))
                                .hint_text("填写或选择目录；指定目录优先于磁盘选择"),
                        )
                        .changed();
                    if ui
                        .add_enabled(editing_enabled, egui::Button::new("选择目录…"))
                        .clicked()
                    {
                        if let Some(path) = rfd::FileDialog::new().pick_folder() {
                            self.custom_root = path.to_string_lossy().into_owned();
                            scan_options_changed = true;
                        }
                    }
                });
            });
        });
        responsive_layout::field_row(ui, |ui| {
            responsive_layout::field_group(ui, "最小大小 MiB", 76.0, |ui, _| {
                scan_options_changed |= ui
                    .add_enabled(
                        editing_enabled,
                        egui::DragValue::new(&mut self.min_size_mib).clamp_range(0..=102_400),
                    )
                    .changed();
            });
        });
        if scan_options_changed {
            self.invalidate_preview();
        }
        self.try_start_entry_scan(host_busy);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !host_busy && !self.is_busy(),
                    egui::Button::new("重新分析"),
                )
                .clicked()
            {
                self.start_scan(host_busy);
            }
            if ui
                .add_enabled(
                    self.active_operation == Some(ActiveOperation::Scan)
                        || self.active_operation == Some(ActiveOperation::Delete),
                    egui::Button::new("停止"),
                )
                .clicked()
            {
                self.cancellation.cancel();
                self.notice = None;
            }
        });
        if let Some(error) = &self.error {
            ui.colored_label(crate::material::error(), error);
        }
        if let Some(notice) = &self.notice {
            ui.colored_label(crate::material::primary(), notice);
        }
        if !self.delete_report.is_empty() {
            ui.group(|ui| {
                ui.label(RichText::new("上次清理结果").strong());
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for line in &self.delete_report {
                            ui.label(line);
                        }
                    });
            });
        }
        if let Some(result) = self.result.clone() {
            self.render_scan_result(ui, result, host_busy);
        } else if self.active_operation != Some(ActiveOperation::Scan) {
            ui.label("进入页面时自动扫描；清理需要逐项勾选并再次确认。");
        }
        if self.pending_confirmation {
            self.render_confirmation(ui, host_busy);
        }
    }

    fn render_scan_result(&mut self, ui: &mut egui::Ui, result: SpaceScanResult, host_busy: bool) {
        ui.group(|ui| {
            ui.label(format!(
                "{} · 已扫描 {} 项 · 跳过 {} 项{}",
                result.message,
                result.scanned_entries,
                result.skipped_entries,
                if result.limited {
                    " · 已触及扫描上限"
                } else {
                    ""
                }
            ));
            if result.cancelled {
                ui.colored_label(
                    Color32::from_rgb(135, 92, 30),
                    "扫描已取消，结果可能不完整。",
                );
            }
            for issue in result.errors.iter().take(8) {
                ui.colored_label(
                    Color32::from_rgb(135, 92, 30),
                    format!("部分扫描失败：{} · {}", issue.path, issue.message),
                );
            }
            if result.errors_truncated > 0 {
                ui.label(format!(
                    "另有 {} 条扫描错误未显示。",
                    result.errors_truncated
                ));
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !host_busy && !self.is_busy(),
                        egui::Button::new("全选可处置项"),
                    )
                    .clicked()
                {
                    self.selected = result
                        .candidates
                        .iter()
                        .filter(|candidate| candidate.actionable)
                        .take(CCLEANER_SPACE_MAX_SELECTION)
                        .map(|candidate| candidate.id.clone())
                        .collect();
                }
                if ui
                    .add_enabled(!host_busy && !self.is_busy(), egui::Button::new("清除选择"))
                    .clicked()
                {
                    self.selected.clear();
                    self.confirmation.clear();
                }
                ui.label(format!("已选 {} 项", self.selected.len()));
            });
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.strong("选择");
                        ui.strong("类型 / 名称");
                        ui.strong("大小");
                        ui.strong("占根目录");
                        ui.strong("操作");
                    });
                    for candidate in &result.candidates {
                        if let RowAction::Reveal(id) =
                            self.render_candidate_row(ui, candidate, host_busy)
                        {
                            self.start_reveal(result.scan_id.clone(), id);
                        }
                    }
                });
            ui.horizontal(|ui| {
                ui.label("处置模式");
                let previous = self.mode;
                egui::ComboBox::from_id_source("ccleaner_space_delete_mode")
                    .selected_text(delete_mode_label(self.mode))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.mode,
                            SpaceDeleteMode::Recycle,
                            "移入回收站（可还原）",
                        );
                        ui.selectable_value(&mut self.mode, SpaceDeleteMode::Permanent, "永久删除");
                    });
                if previous != self.mode {
                    self.confirmation.clear();
                    self.pending_confirmation = false;
                }
                if ui
                    .add_enabled(
                        !host_busy && !self.is_busy() && !self.selected.is_empty(),
                        egui::Button::new("复核并清理已选项"),
                    )
                    .clicked()
                {
                    self.pending_confirmation = true;
                    self.confirmation.clear();
                    self.error = None;
                    self.notice = None;
                }
            });
        });
    }

    fn render_candidate_row(
        &mut self,
        ui: &mut egui::Ui,
        candidate: &SpaceCandidate,
        host_busy: bool,
    ) -> RowAction {
        let mut reveal = false;
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                let mut checked = self.selected.contains(&candidate.id);
                if ui
                    .add_enabled(
                        !host_busy && !self.is_busy() && candidate.actionable,
                        egui::Checkbox::new(&mut checked, ""),
                    )
                    .changed()
                {
                    if checked && self.selected.len() < CCLEANER_SPACE_MAX_SELECTION {
                        self.selected.insert(candidate.id.clone());
                    } else if checked {
                        self.notice = Some(format!(
                            "一次最多选择 {} 项。",
                            CCLEANER_SPACE_MAX_SELECTION
                        ));
                    } else {
                        self.selected.remove(&candidate.id);
                    }
                    self.confirmation.clear();
                }
                ui.colored_label(crate::material::primary(), kind_label(candidate.kind));
                ui.label(RichText::new(&candidate.name).strong());
                ui.label(format_size(candidate.size_bytes));
                ui.label(format!("{:.1}%", candidate.percent_of_root));
                if ui
                    .add_enabled(!host_busy && !self.is_busy(), egui::Button::new("定位"))
                    .clicked()
                {
                    reveal = true;
                }
            });
            ui.label(format!("路径：{}", candidate.path));
            if !candidate.actionable {
                ui.colored_label(
                    Color32::from_rgb(135, 92, 30),
                    &candidate.action_block_reason,
                );
            } else if candidate.kind == SpaceItemKind::Directory {
                ui.colored_label(
                    Color32::from_rgb(135, 92, 30),
                    "目录树完整且身份可复核；永久删除按节点句柄逐项执行，回收站仍有 Shell 路径竞态。",
                );
            }
        });
        if reveal {
            RowAction::Reveal(candidate.id.clone())
        } else {
            RowAction::None
        }
    }

    fn render_confirmation(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        let selected = self.selected_candidates();
        let total = selected
            .iter()
            .map(|candidate| candidate.size_bytes)
            .fold(0u64, u64::saturating_add);
        ui.group(|ui| {
            ui.heading(RichText::new(if self.mode == SpaceDeleteMode::Permanent { "永久删除复核" } else { "移入回收站复核" }).strong());
            ui.label(format!("将处理 {} 项文件或目录，约 {}。请核对每一个完整路径。", selected.len(), format_size(total)));
            if self.mode == SpaceDeleteMode::Permanent {
                ui.colored_label(crate::material::error(), "永久删除无法从回收站还原；文件与目录节点均按身份句柄逐项处置，不使用路径递归。节点失败或取消可能留下部分变化，结果会逐项显示并重新扫描。");
            } else {
                ui.colored_label(Color32::from_rgb(135, 92, 30), "回收站使用 Windows Shell 路径 API；提交前立即复核身份，但仍有极窄的路径替换窗口。");
            }
            egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                for candidate in &selected {
                    ui.label(format!("{} · {} · {}", kind_label(candidate.kind), candidate.name, candidate.path));
                }
            });
            ui.horizontal(|ui| {
                ui.label(format!("输入确认短语：{}", self.mode.confirmation()));
                ui.add_enabled(!self.is_busy() && !host_busy, TextEdit::singleline(&mut self.confirmation).desired_width(300.0));
            });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.is_busy() && !host_busy && self.confirmation == self.mode.confirmation() && !selected.is_empty(),
                        egui::Button::new(if self.mode == SpaceDeleteMode::Permanent { "确认并永久删除" } else { "确认并移入回收站" }),
                    )
                    .clicked()
                {
                    self.execute_delete(host_busy);
                }
                if ui.add_enabled(!self.is_busy(), egui::Button::new("取消")).clicked() {
                    self.pending_confirmation = false;
                    self.confirmation.clear();
                }
            });
        });
    }

    fn selected_candidates(&self) -> Vec<SpaceCandidate> {
        self.result
            .as_ref()
            .into_iter()
            .flat_map(|result| result.candidates.iter())
            .filter(|candidate| self.selected.contains(&candidate.id))
            .cloned()
            .collect()
    }

    fn invalidate_preview(&mut self) {
        self.result = None;
        self.selected.clear();
        self.pending_confirmation = false;
        self.confirmation.clear();
        self.delete_result = None;
        self.delete_report.clear();
        self.error = None;
        self.notice = Some("扫描设置已变化；请重新分析后再选择处置项目。".to_owned());
    }

    fn start_scan(&mut self, host_busy: bool) {
        if self.is_busy() || host_busy {
            return;
        }
        let automatic_entry = self.entry_scan_pending;
        self.entry_scan_pending = false;
        let roots = if self.custom_root.trim().is_empty() {
            self.selected_roots.iter().cloned().collect::<Vec<_>>()
        } else {
            vec![self.custom_root.trim().to_owned()]
        };
        if roots.is_empty() {
            self.error = Some("请选择一个磁盘或目录。".to_owned());
            return;
        }
        let provider = Arc::clone(&self.provider);
        let local_drive_roots = self.available_roots.clone();
        let options = SpaceScanOptions {
            min_size_bytes: u64::from(self.min_size_mib).saturating_mul(MIB),
            ..SpaceScanOptions::default()
        };
        let cancellation = CancellationToken::default();
        self.cancellation = cancellation.clone();
        let progress = Arc::clone(&self.scan_progress);
        if let Ok(mut slot) = progress.lock() {
            *slot = None;
        }
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let targets_are_still_local = !automatic_entry
                || roots.iter().all(|path| {
                    local_drive_roots
                        .iter()
                        .any(|root| {
                            crate::local_path_safety::existing_directory_is_under_local_drive(
                                path, root,
                            )
                        })
                });
            let result = if targets_are_still_local {
                provider.scan(&roots, &options, &cancellation, &|update| {
                    if let Ok(mut slot) = progress.lock() {
                        *slot = Some(update);
                    }
                })
            } else {
                Err("自动分析目标在任务启动前已变化或不再是本机普通目录。".to_owned())
            };
            let _ = sender.send(WorkerMessage::Scan(result));
        });
        self.receiver = Some(receiver);
        self.active_operation = Some(ActiveOperation::Scan);
        self.result = None;
        self.selected.clear();
        self.pending_confirmation = false;
        self.confirmation.clear();
        self.error = None;
        self.notice = None;
    }

    fn try_start_entry_scan(&mut self, host_busy: bool) {
        if self.entry_scan_pending && !self.is_busy() && !host_busy && self.has_local_entry_target() {
            self.start_scan(host_busy);
        }
    }

    fn has_local_entry_target(&self) -> bool {
        if self.custom_root.trim().is_empty() {
            self.selected_roots.iter().any(|selected| {
                self.available_roots
                    .iter()
                    .any(|root| same_local_drive(selected, root))
            })
        } else {
            self.available_roots
                .iter()
                .any(|root| {
                    crate::local_path_safety::existing_directory_is_under_local_drive(
                        &self.custom_root,
                        root,
                    )
                })
        }
    }

    fn execute_delete(&mut self, host_busy: bool) {
        if host_busy || self.is_busy() || !self.pending_confirmation {
            return;
        }
        let Some(scan) = self.result.as_ref() else {
            self.error = Some("空间占用扫描已过期，请重新分析。".to_owned());
            return;
        };
        let ids = self.selected.iter().cloned().collect::<Vec<_>>();
        let scan_id = scan.scan_id.clone();
        let confirmation = self.confirmation.clone();
        let mode = self.mode;
        let provider = Arc::clone(&self.provider);
        let cancellation = CancellationToken::default();
        self.cancellation = cancellation.clone();
        let progress = Arc::clone(&self.delete_progress);
        if let Ok(mut slot) = progress.lock() {
            *slot = None;
        }
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = provider.delete_selected(
                &scan_id,
                &ids,
                mode,
                &confirmation,
                &cancellation,
                &|update| {
                    if let Ok(mut slot) = progress.lock() {
                        *slot = Some(update);
                    }
                },
            );
            let _ = sender.send(WorkerMessage::Delete(result));
        });
        self.receiver = Some(receiver);
        self.active_operation = Some(ActiveOperation::Delete);
        self.pending_confirmation = false;
        self.error = None;
        self.notice = None;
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
        self.active_operation = Some(ActiveOperation::Reveal);
        self.error = None;
    }

    fn poll_worker(&mut self) {
        let Some(receiver) = self.receiver.as_ref() else {
            return;
        };
        let message = match receiver.try_recv() {
            Ok(message) => message,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.receiver = None;
                self.active_operation = None;
                self.error = Some("空间占用后台操作意外结束。".to_owned());
                return;
            }
        };
        self.receiver = None;
        self.active_operation = None;
        match message {
            WorkerMessage::Scan(Ok(result)) => {
                self.notice = Some(result.message.clone());
                self.result = Some(result);
                self.selected.clear();
            }
            WorkerMessage::Scan(Err(error)) => {
                self.error = Some(error);
                self.notice = None;
            }
            WorkerMessage::Delete(Ok(result)) => {
                self.prepare_delete_report(&result);
                let has_success = !result.recycled_ids.is_empty()
                    || !result.permanently_deleted_ids.is_empty()
                    || !result.partially_changed_ids.is_empty();
                self.delete_result = Some(result);
                self.selected.clear();
                self.confirmation.clear();
                self.pending_confirmation = false;
                if has_success {
                    self.notice = Some("所选项目已处置或发生部分变化。".to_owned());
                    self.start_scan(false);
                } else {
                    self.notice = Some("没有项目被处置；失败原因已逐项列出。".to_owned());
                }
            }
            WorkerMessage::Delete(Err(error)) => {
                self.error = Some(error);
                self.notice = None;
            }
            WorkerMessage::Reveal(Ok(())) => {
                self.notice = Some("已打开所选项目的位置。".to_owned())
            }
            WorkerMessage::Reveal(Err(error)) => self.error = Some(error),
        }
    }

    fn prepare_delete_report(&mut self, result: &SpaceDeleteResult) {
        let names = self
            .result
            .as_ref()
            .map(|scan| {
                scan.candidates
                    .iter()
                    .map(|candidate| (candidate.id.as_str(), candidate))
                    .collect::<std::collections::HashMap<_, _>>()
            })
            .unwrap_or_default();
        self.delete_report.clear();
        for id in &result.recycled_ids {
            self.delete_report.push(format!(
                "已移入回收站：{}",
                names
                    .get(id.as_str())
                    .map(|item| item.path.as_str())
                    .unwrap_or(id)
            ));
        }
        for id in &result.permanently_deleted_ids {
            self.delete_report.push(format!(
                "已永久删除：{}",
                names
                    .get(id.as_str())
                    .map(|item| item.path.as_str())
                    .unwrap_or(id)
            ));
        }
        for (id, error) in &result.failed {
            let status = if result.partially_changed_ids.contains(id) {
                "部分处置后失败"
            } else {
                "失败"
            };
            self.delete_report.push(format!(
                "{}：{} · {}",
                status,
                names
                    .get(id.as_str())
                    .map(|item| item.path.as_str())
                    .unwrap_or(id),
                error
            ));
        }
        if result.cancelled {
            self.delete_report
                .push("操作已取消，以上成功项或部分变化不会回滚。".to_owned());
        }
    }
}

fn same_local_drive(left: &str, right: &str) -> bool {
    let left = left.trim().trim_end_matches(['\\', '/']);
    let right = right.trim().trim_end_matches(['\\', '/']);
    left.len() == 2 && right.len() == 2 && left.eq_ignore_ascii_case(right)
}

fn kind_label(kind: SpaceItemKind) -> &'static str {
    match kind {
        SpaceItemKind::File => "文件",
        SpaceItemKind::Directory => "目录",
    }
}

fn delete_mode_label(mode: SpaceDeleteMode) -> &'static str {
    match mode {
        SpaceDeleteMode::Recycle => "移入回收站",
        SpaceDeleteMode::Permanent => "永久删除",
    }
}

fn format_size(bytes: u64) -> String {
    let mut size = bytes as f64;
    for unit in ["B", "KB", "MB", "GB", "TB"] {
        if size < 1024.0 || unit == "TB" {
            return format!("{size:.2} {unit}");
        }
        size /= 1024.0;
    }
    format!("{bytes} B")
}
