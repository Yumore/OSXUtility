use app_core::cancellation::CancellationToken;
use app_core::ccleaner_download_organizer::{
    sort_download_candidates, CCleanerDownloadOrganizerProvider, DownloadCandidate,
    DownloadCategory, DownloadDeleteMode, DownloadDeleteProgress, DownloadDeleteResult,
    DownloadScanOptions, DownloadScanProgress, DownloadScanResult, DownloadSortOrder,
    CCLEANER_DOWNLOAD_MAX_SELECTION,
};
use crate::responsive_layout;
use eframe::egui::{self, Color32, RichText, TextEdit};
use std::collections::BTreeSet;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

const PAGE_SIZE: usize = 50;
const MIB: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ActiveOperation {
    Scan,
    Delete,
    Reveal,
}

enum WorkerMessage {
    Scan(Result<DownloadScanResult, String>),
    Delete(Result<DownloadDeleteResult, String>),
    Reveal(Result<(), String>),
}

enum RowAction {
    None,
    Reveal(String),
}

/// Material panel for the frozen C Cleaner Plus download scan and clean flow.
/// The result list is a read-only preview; cleanup requires a second review area,
/// a mode-specific phrase, and a backend scan-session/file-identity recheck.
pub struct CCleanerDownloadOrganizerPanel {
    provider: Arc<dyn CCleanerDownloadOrganizerProvider>,
    root: String,
    min_size_mib: u32,
    min_age_days: u32,
    include_directories: bool,
    query: String,
    category_filter: Option<DownloadCategory>,
    sort_order: DownloadSortOrder,
    shown: usize,
    result: Option<DownloadScanResult>,
    selected: BTreeSet<String>,
    mode: DownloadDeleteMode,
    pending_confirmation: bool,
    confirmation: String,
    scan_progress: Arc<Mutex<Option<DownloadScanProgress>>>,
    delete_progress: Arc<Mutex<Option<DownloadDeleteProgress>>>,
    cancellation: CancellationToken,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    active_operation: Option<ActiveOperation>,
    entry_scan_pending: bool,
    entry_local_drive_roots: Vec<String>,
    delete_result: Option<DownloadDeleteResult>,
    delete_report: Vec<String>,
    error: Option<String>,
    notice: Option<String>,
    log_messages: Vec<String>,
}

impl CCleanerDownloadOrganizerPanel {
    pub fn new(provider: Arc<dyn CCleanerDownloadOrganizerProvider>) -> Self {
        let root = provider
            .default_roots()
            .into_iter()
            .next()
            .unwrap_or_default();
        Self {
            provider,
            root,
            min_size_mib: 20,
            min_age_days: 0,
            include_directories: true,
            query: String::new(),
            category_filter: None,
            sort_order: DownloadSortOrder::Recommended,
            shown: PAGE_SIZE,
            result: None,
            selected: BTreeSet::new(),
            mode: DownloadDeleteMode::Recycle,
            pending_confirmation: false,
            confirmation: String::new(),
            scan_progress: Arc::new(Mutex::new(None)),
            delete_progress: Arc::new(Mutex::new(None)),
            cancellation: CancellationToken::default(),
            receiver: None,
            active_operation: None,
            entry_scan_pending: false,
            entry_local_drive_roots: Vec::new(),
            delete_result: None,
            delete_report: Vec::new(),
            error: None,
            notice: None,
            log_messages: Vec::new(),
        }
    }

    pub fn is_busy(&self) -> bool {
        self.active_operation.is_some()
    }

    pub(crate) fn current_task_progress(&self) -> Option<crate::background_task_center::PanelTaskProgress> {
        match self.active_operation? {
            ActiveOperation::Scan => {
                let progress = self.scan_progress.lock().ok()?.clone()?;
                Some(crate::background_task_center::PanelTaskProgress::new(
                    "扫描下载目录",
                    None,
                    None,
                    format!(
                        "当前目录：{}；已扫描 {} 项，发现 {} 项。",
                        progress.current_root, progress.scanned_entries, progress.candidates_found
                    ),
                ))
            }
            ActiveOperation::Delete => {
                let progress = self.delete_progress.lock().ok()?.clone()?;
                Some(crate::background_task_center::PanelTaskProgress::new(
                    "整理下载项目",
                    Some(progress.completed as u64),
                    Some(progress.total as u64),
                    progress.current_path,
                ))
            }
            ActiveOperation::Reveal => None,
        }
    }

    pub fn take_log_messages(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log_messages)
    }

    pub fn poll(&mut self, context: &egui::Context) {
        self.poll_worker();
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(120));
        }
    }

    pub fn refresh_on_entry(&mut self, local_drive_roots: &[String], host_busy: bool) {
        self.entry_local_drive_roots = local_drive_roots.to_vec();
        self.entry_scan_pending = true;
        if !self.has_local_entry_target() {
            self.error = Some(
                "分类自动扫描只接受已存在的本机普通下载目录；缺失目录、UNC/远程盘和经过目录联接的路径不会自动扫描。"
                    .to_owned(),
            );
            return;
        }
        self.try_start_entry_scan(host_busy);
    }

    pub fn clear_entry_scan_pending(&mut self) {
        self.entry_scan_pending = false;
    }

    pub fn show(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        self.poll(ui.ctx());
        self.show_contents(ui, host_busy);
    }

    fn show_contents(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.label("扫描所选下载目录的顶层项目，按分类、大小和修改天数提供候选清理建议。");
        ui.label("扫描不会修改文件。默认选择首个可用的 Downloads、下载或 OneDrive 对应目录；默认最小大小 20 MiB，包含文件夹，最多显示 500 项。");
        ui.add_space(8.0);

        let editing_enabled = !host_busy && !self.is_busy() && !self.pending_confirmation;
        let mut scan_options_changed = false;
        let mut scan_requested = false;
        responsive_layout::field_row(ui, |ui| {
            responsive_layout::field_group(ui, "下载目录", 240.0, |ui, width| {
                ui.horizontal(|ui| {
                    let root = ui.add_enabled(
                        editing_enabled,
                        TextEdit::singleline(&mut self.root)
                            .desired_width((width - 92.0).clamp(100.0, 360.0))
                            .hint_text("输入目录后按 Enter 扫描"),
                    );
                    scan_options_changed |= root.changed();
                    scan_requested |= root.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    if ui
                        .add_enabled(editing_enabled, egui::Button::new("选择目录…"))
                        .clicked()
                    {
                        if let Some(path) = rfd::FileDialog::new().pick_folder() {
                            self.root = path.to_string_lossy().into_owned();
                            scan_options_changed = true;
                            scan_requested = true;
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
            responsive_layout::field_group(ui, "最少天数", 70.0, |ui, _| {
                scan_options_changed |= ui
                    .add_enabled(
                        editing_enabled,
                        egui::DragValue::new(&mut self.min_age_days).clamp_range(0..=3_650),
                    )
                    .changed();
            });
        });
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(editing_enabled, |ui| {
                scan_options_changed |= ui
                    .checkbox(&mut self.include_directories, "包含文件夹")
                    .changed();
            });
            if ui
                .add_enabled(!host_busy && !self.is_busy(), egui::Button::new("重新扫描"))
                .clicked()
            {
                scan_requested = true;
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
                self.log_messages.push("已请求停止下载目录操作；当前项目可能先完成。".to_owned());
            }
        });
        if scan_options_changed {
            self.invalidate_preview();
        }
        self.try_start_entry_scan(host_busy);
        if scan_requested {
            self.start_scan(host_busy);
        }

        if let Some(error) = &self.error {
            ui.colored_label(crate::material::error(), error);
        }
        if let Some(notice) = &self.notice {
            ui.colored_label(crate::material::primary(), notice);
        }
        if !self.delete_report.is_empty() {
            ui.group(|ui| {
                ui.label(RichText::new("上次清理结果").strong());
                for line in self.delete_report.iter().take(20) {
                    ui.label(line);
                }
            });
        }
        if let Some(result) = self.result.clone() {
            self.render_scan_result(ui, result, host_busy);
        } else if self.active_operation != Some(ActiveOperation::Scan) {
            ui.label("当前目录尚无扫描结果；选择或确认目录后自动分析。清理操作仍需逐项勾选并复核。");
        }
        if self.pending_confirmation {
            self.render_confirmation(ui, host_busy);
        }
    }

    fn render_scan_result(
        &mut self,
        ui: &mut egui::Ui,
        result: DownloadScanResult,
        host_busy: bool,
    ) {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(format!(
                "{} · 扫描 {} 项 · 跳过 {} 项 · 候选 {} 项 · 合计 {}",
                result.message,
                result.scanned_entries,
                result.skipped_entries,
                result.candidates.len(),
                format_size(result.total_bytes)
            ));
            if result.limited {
                ui.colored_label(Color32::from_rgb(168, 105, 0), "已达到结果数量上限");
            }
            if result.cancelled {
                ui.colored_label(Color32::from_rgb(168, 105, 0), "扫描结果为部分结果");
            }
        });
        for issue in result.errors.iter().take(8) {
            ui.colored_label(
                Color32::from_rgb(168, 105, 0),
                format!("跳过：{} · {}", issue.path, issue.message),
            );
        }
        if result.errors_truncated > 0 {
            ui.label(format!(
                "另有 {} 个扫描问题未展开。",
                result.errors_truncated
            ));
        }

        let operation_blocked = host_busy || self.is_busy() || self.pending_confirmation;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!operation_blocked, egui::Button::new("全选筛选结果"))
                .clicked()
            {
                let selection = result
                    .candidates
                    .iter()
                    .filter(|candidate| self.matches_filter(candidate))
                    .take(CCLEANER_DOWNLOAD_MAX_SELECTION)
                    .map(|candidate| candidate.id.clone())
                    .collect();
                self.selected = selection;
                self.confirmation.clear();
            }
            if ui
                .add_enabled(!operation_blocked, egui::Button::new("清除选择"))
                .clicked()
            {
                self.selected.clear();
                self.confirmation.clear();
            }
            ui.label(format!(
                "已选 {} / {} 项",
                self.selected.len(),
                CCLEANER_DOWNLOAD_MAX_SELECTION
            ));

        });
        responsive_layout::field_row(ui, |ui| {
            responsive_layout::field_group(ui, "分类筛选", 100.0, |ui, width| {
                egui::ComboBox::from_id_source("ccleaner_download_category_filter")
                    .width(width.min(150.0))
                    .selected_text(
                        self.category_filter
                            .map(DownloadCategory::label)
                            .unwrap_or("全部"),
                    )
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.category_filter, None, "全部");
                        for category in all_categories() {
                            ui.selectable_value(
                                &mut self.category_filter,
                                Some(category),
                                category.label(),
                            );
                        }
                    });
            });
            responsive_layout::field_group(ui, "排序", 100.0, |ui, width| {
                egui::ComboBox::from_id_source("ccleaner_download_sort")
                    .width(width.min(150.0))
                    .selected_text(sort_label(self.sort_order))
                    .show_ui(ui, |ui| {
                        for sort in [
                            DownloadSortOrder::Recommended,
                            DownloadSortOrder::Category,
                            DownloadSortOrder::Size,
                            DownloadSortOrder::Age,
                        ] {
                            ui.selectable_value(&mut self.sort_order, sort, sort_label(sort));
                        }
                    });
            });
            responsive_layout::field_group(ui, "搜索", 170.0, |ui, width| {
                ui.add(
                    TextEdit::singleline(&mut self.query)
                        .desired_width(width.min(220.0))
                        .hint_text("搜索名称或路径"),
                );
            });
        });

        let mut visible = result
            .candidates
            .iter()
            .filter(|candidate| self.matches_filter(candidate))
            .cloned()
            .collect::<Vec<_>>();
        sort_download_candidates(&mut visible, self.sort_order);
        ui.label(format!(
            "当前显示 {} / {} 项",
            visible.len().min(self.shown),
            visible.len()
        ));
        egui::ScrollArea::vertical()
            .max_height(360.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.strong("选择");
                    ui.strong("分类 / 项目");
                    ui.strong("大小");
                    ui.strong("修改时间");
                    ui.strong("天数");
                    ui.strong("操作");
                });
                for candidate in visible.iter().take(self.shown) {
                    if let RowAction::Reveal(id) =
                        self.render_candidate_row(ui, candidate, operation_blocked)
                    {
                        self.start_reveal(result.scan_id.clone(), id);
                    }
                }
            });
        if self.shown < visible.len() && ui.button("显示后续 50 项").clicked() {
            self.shown = self.shown.saturating_add(PAGE_SIZE);
        }
        ui.horizontal(|ui| {
            ui.label("清理模式");
            let previous_mode = self.mode;
            egui::ComboBox::from_id_source("ccleaner_download_delete_mode")
                .selected_text(delete_mode_label(self.mode))
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.mode,
                        DownloadDeleteMode::Recycle,
                        "移入回收站（可还原）",
                    );
                    ui.selectable_value(&mut self.mode, DownloadDeleteMode::Permanent, "永久删除");
                });
            if previous_mode != self.mode {
                self.confirmation.clear();
                self.pending_confirmation = false;
            }
            if ui
                .add_enabled(
                    !operation_blocked && !self.selected.is_empty(),
                    egui::Button::new("复核并清理已选项目"),
                )
                .clicked()
            {
                self.pending_confirmation = true;
                self.confirmation.clear();
                self.error = None;
                self.notice = None;
            }
        });
    }

    fn render_candidate_row(
        &mut self,
        ui: &mut egui::Ui,
        candidate: &DownloadCandidate,
        blocked: bool,
    ) -> RowAction {
        let mut reveal = false;
        ui.group(|ui| {
            ui.horizontal_wrapped(|ui| {
                let mut checked = self.selected.contains(&candidate.id);
                if ui
                    .add_enabled(!blocked, egui::Checkbox::new(&mut checked, ""))
                    .changed()
                {
                    if checked {
                        if self.selected.len() < CCLEANER_DOWNLOAD_MAX_SELECTION {
                            self.selected.insert(candidate.id.clone());
                        } else {
                            self.notice = Some(format!(
                                "一次最多选择 {} 项。",
                                CCLEANER_DOWNLOAD_MAX_SELECTION
                            ));
                        }
                    } else {
                        self.selected.remove(&candidate.id);
                    }
                    self.confirmation.clear();
                }
                ui.colored_label(crate::material::primary(), candidate.category.label());
                ui.label(RichText::new(&candidate.name).strong());
                ui.label(format_size(candidate.size_bytes));
                ui.label(if candidate.modified_text.is_empty() {
                    "-"
                } else {
                    &candidate.modified_text
                });
                ui.label(format!("{} 天", candidate.age_days));
                if ui
                    .add_enabled(!blocked, egui::Button::new("定位"))
                    .clicked()
                {
                    reveal = true;
                }
            });
            ui.label(format!("路径：{}", candidate.path));
            ui.label(RichText::new(&candidate.suggestion).color(Color32::from_rgb(112, 92, 48)));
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
            let title = if self.mode == DownloadDeleteMode::Permanent {
                "永久删除复核"
            } else {
                "移入回收站复核"
            };
            ui.heading(RichText::new(title).strong().color(if self.mode == DownloadDeleteMode::Permanent {
                crate::material::error()
            } else {
                crate::material::primary()
            }));
            ui.label(format!("将处理 {} 项，约 {}。请核对下面每一个完整路径。", selected.len(), format_size(total)));
            if self.mode == DownloadDeleteMode::Permanent {
                ui.colored_label(crate::material::error(), "永久删除无法从回收站还原；文件夹会递归清理。操作前会再次检查扫描会话和文件身份。");
            } else {
                ui.label("选中项目将通过 Windows 回收站处理；失败项目会保留并显示错误，成功项目不会回滚。");
            }
            egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                for candidate in &selected {
                    ui.label(format!("{} · {} · {}", candidate.category.label(), candidate.name, candidate.path));
                }
            });
            ui.horizontal(|ui| {
                ui.label(format!("输入确认短语：{}", self.mode.confirmation()));
                ui.add_enabled(
                    !self.is_busy() && !host_busy,
                    TextEdit::singleline(&mut self.confirmation).desired_width(280.0),
                );
            });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.is_busy() && !host_busy && self.confirmation == self.mode.confirmation(),
                        egui::Button::new(if self.mode == DownloadDeleteMode::Permanent {
                            "确认并永久删除"
                        } else {
                            "确认并移入回收站"
                        }),
                    )
                    .clicked()
                {
                    self.execute_delete(host_busy);
                }
                if ui
                    .add_enabled(!self.is_busy(), egui::Button::new("取消"))
                    .clicked()
                {
                    self.pending_confirmation = false;
                    self.confirmation.clear();
                }
            });
        });
    }

    fn matches_filter(&self, candidate: &DownloadCandidate) -> bool {
        if self
            .category_filter
            .is_some_and(|category| candidate.category != category)
        {
            return false;
        }
        let query = self.query.trim().to_lowercase();
        query.is_empty()
            || candidate.name.to_lowercase().contains(&query)
            || candidate.path.to_lowercase().contains(&query)
    }

    fn selected_candidates(&self) -> Vec<DownloadCandidate> {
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
        self.error = None;
        self.notice = Some("扫描设置已变化；请重新扫描后再选择清理项目。".to_owned());
    }

    fn start_scan(&mut self, host_busy: bool) {
        if self.is_busy() || host_busy {
            return;
        }
        let automatic_entry = self.entry_scan_pending;
        self.entry_scan_pending = false;
        if self.root.trim().is_empty() {
            self.error = Some("请先选择有效的下载目录；不会扩大到其他路径。".to_owned());
            return;
        }
        let provider = Arc::clone(&self.provider);
        let root = self.root.trim().to_owned();
        let roots = if root.is_empty() {
            Vec::new()
        } else {
            vec![root.clone()]
        };
        let local_drive_roots = self.entry_local_drive_roots.clone();
        let options = DownloadScanOptions {
            min_size_bytes: u64::from(self.min_size_mib).saturating_mul(MIB),
            min_age_days: self.min_age_days,
            include_directories: self.include_directories,
            ..DownloadScanOptions::default()
        };
        let cancellation = CancellationToken::default();
        self.cancellation = cancellation.clone();
        let progress = Arc::clone(&self.scan_progress);
        if let Ok(mut slot) = progress.lock() {
            *slot = None;
        }
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let target_is_still_local = !automatic_entry
                || (roots.len() == 1
                    && local_drive_roots
                        .iter()
                        .any(|local_root| {
                            crate::local_path_safety::existing_directory_is_under_local_drive(
                                &root,
                                local_root,
                            )
                        }));
            let result = if target_is_still_local {
                provider.scan(&roots, &options, &cancellation, &|update| {
                    if let Ok(mut slot) = progress.lock() {
                        *slot = Some(update);
                    }
                })
            } else {
                Err("自动扫描目标在任务启动前已变化或不再是本机普通目录。".to_owned())
            };
            let _ = sender.send(WorkerMessage::Scan(result));
        });
        self.receiver = Some(receiver);
        self.active_operation = Some(ActiveOperation::Scan);
        self.shown = PAGE_SIZE;
        self.result = None;
        self.selected.clear();
        self.pending_confirmation = false;
        self.confirmation.clear();
        self.error = None;
        self.notice = None;
        self.log_messages
            .push("开始扫描 C Cleaner Plus 下载整理候选。".to_owned());
    }

    fn try_start_entry_scan(&mut self, host_busy: bool) {
        if self.entry_scan_pending
            && !host_busy
            && !self.is_busy()
            && self.has_local_entry_target()
        {
            self.start_scan(host_busy);
        }
    }

    fn has_local_entry_target(&self) -> bool {
        !self.root.trim().is_empty()
            && self
                .entry_local_drive_roots
                .iter()
                .any(|root| {
                    crate::local_path_safety::existing_directory_is_under_local_drive(
                        &self.root,
                        root,
                    )
                })
    }

    fn execute_delete(&mut self, host_busy: bool) {
        if host_busy || self.is_busy() || !self.pending_confirmation {
            return;
        }
        let Some(scan) = self.result.as_ref() else {
            self.error = Some("下载扫描已过期，请重新扫描。".to_owned());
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
        self.log_messages.push(format!(
            "用户确认 {} 项下载整理清理，模式：{}。",
            self.selected.len(),
            delete_mode_label(mode)
        ));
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
                self.error = Some("下载整理后台操作意外结束。".to_owned());
                return;
            }
        };
        self.receiver = None;
        let previous_operation = self.active_operation.take();
        match message {
            WorkerMessage::Scan(Ok(result)) => {
                self.notice = Some(result.message.clone());
                self.log_messages.push(result.message.clone());
                self.result = Some(result);
                self.selected.clear();
                self.shown = PAGE_SIZE;
            }
            WorkerMessage::Scan(Err(error)) => {
                self.error = Some(error.clone());
                self.notice = None;
                self.log_messages.push(format!("下载整理扫描失败：{error}"));
            }
            WorkerMessage::Delete(Ok(result)) => {
                self.prepare_delete_report(&result);
                self.delete_result = Some(result);
                self.selected.clear();
                self.confirmation.clear();
                self.pending_confirmation = false;
                self.notice = Some("清理完成。".to_owned());
                self.start_scan(false);
            }
            WorkerMessage::Delete(Err(error)) => {
                self.error = Some(error.clone());
                self.notice = None;
                self.pending_confirmation = true;
                self.log_messages.push(format!("下载整理清理失败：{error}"));
            }
            WorkerMessage::Reveal(Ok(())) => {
                self.notice = Some("已打开所选项目的位置。".to_owned());
            }
            WorkerMessage::Reveal(Err(error)) => {
                self.error = Some(error.clone());
                self.log_messages.push(format!("定位下载项目失败：{error}"));
            }
        }
        if previous_operation == Some(ActiveOperation::Delete) {
            if let Some(result) = &self.delete_result {
                self.log_messages.push(format!(
                    "清理结果：回收站 {} 项、永久删除 {} 项、失败 {} 项、取消 {}。",
                    result.recycled_ids.len(),
                    result.permanently_deleted_ids.len(),
                    result.failed.len(),
                    result.cancelled
                ));
            }
        }
    }

    fn prepare_delete_report(&mut self, result: &DownloadDeleteResult) {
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
            self.delete_report.push(format!(
                "失败：{} · {}",
                names
                    .get(id.as_str())
                    .map(|item| item.path.as_str())
                    .unwrap_or(id),
                error
            ));
        }
        if result.cancelled {
            self.delete_report
                .push("操作已取消，以上成功项不会回滚。".to_owned());
        }
    }
}

fn all_categories() -> [DownloadCategory; 9] {
    [
        DownloadCategory::Installer,
        DownloadCategory::Archive,
        DownloadCategory::Document,
        DownloadCategory::Image,
        DownloadCategory::Video,
        DownloadCategory::Audio,
        DownloadCategory::Temporary,
        DownloadCategory::Folder,
        DownloadCategory::Other,
    ]
}

fn sort_label(sort: DownloadSortOrder) -> &'static str {
    match sort {
        DownloadSortOrder::Recommended => "推荐顺序",
        DownloadSortOrder::Category => "按分类",
        DownloadSortOrder::Size => "按大小",
        DownloadSortOrder::Age => "按天数",
    }
}

fn delete_mode_label(mode: DownloadDeleteMode) -> &'static str {
    match mode {
        DownloadDeleteMode::Recycle => "移入回收站",
        DownloadDeleteMode::Permanent => "永久删除",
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

