use crate::material_card as app_material_card;
use app_core::cancellation::CancellationToken;
use app_core::ccleaner_softlink::{
    CcleanerSoftlinkAnalysis, CcleanerSoftlinkHistoryRecord, CcleanerSoftlinkMode,
    CcleanerSoftlinkOperationResult, CcleanerSoftlinkProgress, CcleanerSoftlinkProvider,
    CcleanerSoftlinkRecommendation, CcleanerSoftlinkRecommendationProgress,
    CcleanerSoftlinkRecommendationScan, CCLEANER_SOFTLINK_MOVE_CONFIRMATION,
    CCLEANER_SOFTLINK_UNDO_CONFIRMATION,
};
use app_material::{self, ThemeMode};
use eframe::egui::{self, TextEdit};
use std::collections::BTreeSet;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Operation {
    Analysis,
    Recommendation,
    Migration,
    History,
    Undo,
}

enum WorkerMessage {
    Analysis(Result<CcleanerSoftlinkAnalysis, String>),
    Recommendation(Result<CcleanerSoftlinkRecommendationScan, String>),
    Migration(Result<CcleanerSoftlinkOperationResult, String>),
    History(Result<Vec<CcleanerSoftlinkHistoryRecord>, String>),
    Undo(Result<CcleanerSoftlinkOperationResult, String>),
}

#[derive(Clone)]
enum ProgressSnapshot {
    Operation(CcleanerSoftlinkProgress),
    Recommendation(CcleanerSoftlinkRecommendationProgress),
}

/// Standalone C Cleaner Plus soft-link workflow. The host can mount this panel without routing
/// the action to WindowsClear: its provider owns analysis, journaled migration, link creation,
/// and resume/undo behavior.
pub(super) struct CcleanerSoftlinkPanel {
    provider: Arc<dyn CcleanerSoftlinkProvider>,
    source: String,
    destination_root: String,
    mode: CcleanerSoftlinkMode,
    drive_roots: Vec<String>,
    selected_roots: BTreeSet<String>,
    recommendations: Vec<CcleanerSoftlinkRecommendation>,
    selected_recommendation: Option<usize>,
    recommendation_summary: Option<String>,
    analysis: Option<CcleanerSoftlinkAnalysis>,
    analysis_confirmed: bool,
    analysis_confirmation: String,
    history: Vec<CcleanerSoftlinkHistoryRecord>,
    selected_history: Option<usize>,
    undo_confirmed: bool,
    undo_confirmation: String,
    operation: Option<Operation>,
    cancellation: CancellationToken,
    progress: Arc<Mutex<Option<ProgressSnapshot>>>,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    error: Option<String>,
    result: Option<CcleanerSoftlinkOperationResult>,
    history_events: Vec<(String, String, String)>,
    entry_analysis_pending: bool,
    entry_history_pending: bool,
}

impl CcleanerSoftlinkPanel {
    pub(super) fn new(provider: Arc<dyn CcleanerSoftlinkProvider>) -> Self {
        let drive_roots = provider.available_drive_roots().unwrap_or_default();
        let system_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
        let selected_roots = drive_roots
            .iter()
            .filter(|root| {
                root.trim_end_matches(['\\', '/'])
                    .eq_ignore_ascii_case(&system_drive)
            })
            .cloned()
            .collect();
        let panel = Self {
            provider,
            source: String::new(),
            destination_root: String::new(),
            mode: CcleanerSoftlinkMode::Junction,
            drive_roots,
            selected_roots,
            recommendations: Vec::new(),
            selected_recommendation: None,
            recommendation_summary: None,
            analysis: None,
            analysis_confirmed: false,
            analysis_confirmation: String::new(),
            history: Vec::new(),
            selected_history: None,
            undo_confirmed: false,
            undo_confirmation: String::new(),
            operation: None,
            cancellation: CancellationToken::default(),
            progress: Arc::new(Mutex::new(None)),
            receiver: None,
            error: None,
            result: None,
            history_events: Vec::new(),
            entry_analysis_pending: false,
            entry_history_pending: false,
        };
        panel
    }

    pub(super) fn is_busy(&self) -> bool {
        self.operation.is_some()
    }

    pub(super) fn analyze_existing_paths_on_entry(&mut self) {
        self.entry_analysis_pending = true;
        if !self.has_local_analysis_targets() {
            self.entry_analysis_pending = false;
            self.error = Some(
                "分类自动分析只接受本机普通路径；缺少路径、UNC/远程盘、目录联接或含 .. 的路径不会自动分析。请检查路径，或手动操作。"
                    .to_owned(),
            );
            return;
        }
        self.try_start_entry_analysis(false);
    }

    pub(super) fn refresh_history_on_entry(&mut self) {
        self.entry_history_pending = true;
        if !self.is_busy() {
            self.try_start_entry_history();
        }
    }

    pub(super) fn clear_entry_analysis_pending(&mut self) {
        self.entry_analysis_pending = false;
        self.entry_history_pending = false;
    }

    /// Populate the manual soft-link form from a cache-migration candidate.
    /// This only changes form state; it does not scan, move, or link any files.
    pub(super) fn prepare_from_cache_candidate(
        &mut self,
        source_path: String,
        destination_parent: Option<String>,
        is_directory: bool,
    ) {
        if self.is_busy() {
            return;
        }
        self.source = source_path;
        self.destination_root = destination_parent.unwrap_or_default();
        self.mode = if is_directory {
            CcleanerSoftlinkMode::Junction
        } else {
            CcleanerSoftlinkMode::Symlink
        };
        self.analysis = None;
        self.analysis_confirmed = false;
        self.analysis_confirmation.clear();
        self.selected_history = None;
        self.undo_confirmed = false;
        self.undo_confirmation.clear();
        self.result = None;
        self.error = None;
    }

    fn can_cancel(&self) -> bool {
        matches!(
            self.operation,
            Some(
                Operation::Analysis
                    | Operation::Recommendation
                    | Operation::Migration
                    | Operation::Undo
            )
        )
    }

    pub(super) fn take_history_events(&mut self) -> Vec<(String, String, String)> {
        std::mem::take(&mut self.history_events)
    }

    pub(super) fn poll(&mut self, context: &egui::Context) {
        loop {
            let received = match self.receiver.as_ref() {
                Some(receiver) => receiver.try_recv(),
                None => break,
            };
            match received {
                Ok(message) => {
                    self.receiver = None;
                    self.clear_progress();
                    match message {
                        WorkerMessage::Analysis(result) => {
                            self.operation = None;
                            self.analysis_confirmed = false;
                            self.analysis_confirmation.clear();
                            match result {
                                Ok(analysis) => {
                                    self.push_history(
                                        "Analyze Softlink Plan",
                                        &format!(
                                            "result=ready kind={} bytes={}",
                                            analysis.source_kind.label(),
                                            analysis.source_size
                                        ),
                                    );
                                    self.analysis = Some(analysis);
                                    self.error = None;
                                }
                                Err(error) => {
                                    self.analysis = None;
                                    self.error = Some(error);
                                    self.push_history("Analyze Softlink Plan", "result=failed");
                                }
                            }
                        }
                        WorkerMessage::Recommendation(result) => {
                            self.operation = None;
                            match result {
                                Ok(scan) => {
                                    let count = scan.recommendations.len();
                                    let error_count = scan.errors.len();
                                    self.recommendation_summary =
                                        Some(recommendation_summary(&scan));
                                    self.recommendations = scan.recommendations;
                                    self.selected_recommendation =
                                        (!self.recommendations.is_empty()).then_some(0);
                                    self.push_history(
                                        "Scan Softlink Recommendations",
                                        &format!(
                                            "result={} candidates={} errors={}",
                                            if scan.cancelled {
                                                "cancelled"
                                            } else {
                                                "complete"
                                            },
                                            count,
                                            error_count
                                        ),
                                    );
                                    if !scan.errors.is_empty() {
                                        self.error = Some(format!(
                                            "部分推荐路径无法扫描：{}",
                                            scan.errors.join("；")
                                        ));
                                    }
                                }
                                Err(error) => {
                                    self.recommendations.clear();
                                    self.recommendation_summary = Some(error.clone());
                                    self.error = Some(error);
                                    self.push_history(
                                        "Scan Softlink Recommendations",
                                        "result=failed",
                                    );
                                }
                            }
                        }
                        WorkerMessage::Migration(result) => {
                            self.operation = None;
                            self.analysis_confirmed = false;
                            self.analysis_confirmation.clear();
                            let mode = self.mode.label();
                            self.analysis = None;
                            match result {
                                Ok(result) => {
                                    self.push_history(
                                        "Migrate C Cleaner Cache",
                                        &format!(
                                            "mode={mode} result={} cancelled={}",
                                            if result.succeeded {
                                                "succeeded"
                                            } else {
                                                "incomplete"
                                            },
                                            result.cancelled
                                        ),
                                    );
                                    if !result.succeeded {
                                        self.error = Some(result.message.clone());
                                    }
                                    self.result = Some(result);
                                }
                                Err(error) => {
                                    self.error = Some(error);
                                    self.push_history(
                                        "Migrate C Cleaner Cache",
                                        &format!("mode={mode} result=failed"),
                                    );
                                }
                            }
                            self.start_history_refresh();
                        }
                        WorkerMessage::History(result) => {
                            self.operation = None;
                            match result {
                                Ok(history) => {
                                    let count = history.len();
                                    self.history = history;
                                    self.selected_history = self.history.len().checked_sub(1);
                                    self.push_history(
                                        "Load Softlink History",
                                        &format!("result=loaded records={count}"),
                                    );
                                }
                                Err(error) => {
                                    self.error = Some(error);
                                    self.push_history("Load Softlink History", "result=failed");
                                }
                            }
                        }
                        WorkerMessage::Undo(result) => {
                            self.operation = None;
                            self.undo_confirmed = false;
                            self.undo_confirmation.clear();
                            match result {
                                Ok(result) => {
                                    self.push_history(
                                        "Restore C Cleaner Softlink",
                                        &format!(
                                            "result={} cancelled={}",
                                            if result.succeeded {
                                                "succeeded"
                                            } else {
                                                "incomplete"
                                            },
                                            result.cancelled
                                        ),
                                    );
                                    if !result.succeeded {
                                        self.error = Some(result.message.clone());
                                    }
                                    self.result = Some(result);
                                }
                                Err(error) => {
                                    self.error = Some(error);
                                    self.push_history(
                                        "Restore C Cleaner Softlink",
                                        "result=failed",
                                    );
                                }
                            }
                            self.start_history_refresh();
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.receiver = None;
                    self.clear_progress();
                    if let Some(operation) = self.operation.take() {
                        self.error = Some("软链接后台任务异常退出。".to_owned());
                        let action = match operation {
                            Operation::Analysis => {
                                self.analysis = None;
                                self.analysis_confirmed = false;
                                self.analysis_confirmation.clear();
                                "Analyze Softlink Plan"
                            }
                            Operation::Recommendation => {
                                self.recommendations.clear();
                                self.selected_recommendation = None;
                                "Scan Softlink Recommendations"
                            }
                            Operation::Migration => {
                                self.analysis = None;
                                self.analysis_confirmed = false;
                                self.analysis_confirmation.clear();
                                "Migrate C Cleaner Cache"
                            }
                            Operation::History => "Load Softlink History",
                            Operation::Undo => {
                                self.undo_confirmed = false;
                                self.undo_confirmation.clear();
                                "Restore C Cleaner Softlink"
                            }
                        };
                        self.push_history(action, "result=worker-disconnected");
                        if matches!(operation, Operation::Migration | Operation::Undo) {
                            self.start_history_refresh();
                        }
                    }
                    break;
                }
            }
        }
        if self.entry_history_pending && !self.is_busy() {
            self.try_start_entry_history();
        }
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn push_history(&mut self, action: &str, detail: &str) {
        self.history_events.push((
            action.to_owned(),
            "C Cleaner Plus Softlink".to_owned(),
            detail.to_owned(),
        ));
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, theme: ThemeMode, host_busy: bool) {
        self.poll(ui.ctx());
        self.show_contents(ui, theme, host_busy);
    }

    pub(super) fn cancel(&mut self) {
        if self.can_cancel() {
            self.cancellation.cancel();
        }
    }

    fn show_contents(&mut self, ui: &mut egui::Ui, theme: ThemeMode, host_busy: bool) {
        let busy = self.is_busy() || host_busy;
        ui.label("把原路径迁移到目标存储目录，并在原位置创建目录联接或符号链接。目录会逐项移动；取消或异常后保留目标内容、半成品和断点，下次可继续。迁移不会覆盖不匹配的已有内容。");
        ui.add_space(4.0);

        match self.operation {
            Some(Operation::Analysis) => crate::loading(ui, "正在分析源目录、目标空间和迁移断点…"),
            Some(Operation::Recommendation) => crate::loading(ui, "正在扫描本机磁盘推荐目录…"),
            Some(Operation::Migration) => crate::loading(ui, "正在迁移内容并创建链接…"),
            Some(Operation::History) => crate::loading(ui, "正在读取迁移历史…"),
            Some(Operation::Undo) => crate::loading(ui, "正在恢复迁移内容…"),
            None => {}
        }
        if let Some(progress) = self.progress.lock().ok().and_then(|value| value.clone()) {
            match progress {
                ProgressSnapshot::Operation(progress) => {
                    ui.small(format!(
                        "{} · {}/{} · {}",
                        progress.message,
                        progress.completed_items,
                        progress.total_items,
                        progress.current_path
                    ));
                }
                ProgressSnapshot::Recommendation(progress) => {
                    ui.small(format!(
                        "{} · {}/{} · {}",
                        progress.message,
                        progress.completed_roots,
                        progress.total_roots,
                        progress.current_path
                    ));
                }
            }
        }

        self.show_recommendation_card(ui, busy, theme);
        ui.add_space(4.0);
        self.show_manual_card(ui, busy, theme);
        ui.add_space(4.0);
        self.show_analysis_card(ui, busy, theme);
        ui.add_space(4.0);
        self.show_history_card(ui, busy, theme);

        if let Some(error) = &self.error {
            ui.add_space(6.0);
            ui.colored_label(app_material::error(), error);
        }
        if let Some(result) = &self.result {
            ui.add_space(4.0);
            let color = if result.succeeded {
                app_material::success()
            } else {
                app_material::error()
            };
            ui.colored_label(
                color,
                format!(
                    "{}：{}",
                    if result.succeeded {
                        "完成"
                    } else if result.cancelled {
                        "已取消"
                    } else {
                        "未完成"
                    },
                    result.message
                ),
            );
        }
    }

    fn show_recommendation_card(&mut self, ui: &mut egui::Ui, busy: bool, theme: ThemeMode) {
        material_card(ui, theme, |ui| {
            ui.strong("系统推荐");
            ui.label("扫描所选固定磁盘的一级目录，推荐体积至少 256 MiB 的目录；结果按大小排序，最多显示 24 项。双击或点击“使用所选项”可填入源路径。");
            ui.horizontal_wrapped(|ui| {
                for root in &self.drive_roots {
                    let mut selected = self.selected_roots.contains(root);
                    if ui
                        .add_enabled(!busy, egui::Checkbox::new(&mut selected, root))
                        .changed()
                    {
                        if selected {
                            self.selected_roots.insert(root.clone());
                        } else {
                            self.selected_roots.remove(root);
                        }
                    }
                }
                if self.drive_roots.is_empty() {
                    ui.colored_label(
                        app_material::error(),
                        "没有可用固定磁盘；请检查磁盘枚举权限。",
                    );
                }
                if ui
                    .add_enabled(
                        !busy && !self.selected_roots.is_empty(),
                        egui::Button::new("刷新推荐目录"),
                    )
                    .clicked()
                {
                    self.start_recommendation_scan();
                }
            });
            if let Some(summary) = &self.recommendation_summary {
                ui.small(summary);
            }
            if self.recommendations.is_empty() {
                ui.label("尚无推荐结果。");
                return;
            }
            egui::ScrollArea::vertical()
                .max_height(170.0)
                .show(ui, |ui| {
                    let mut apply_after_render = false;
                    for (index, item) in self.recommendations.clone().iter().enumerate() {
                        let selected = self.selected_recommendation == Some(index);
                        let label = format!(
                            "{}  ·  {}  ·  {}",
                            item.name,
                            format_size(item.size_bytes),
                            item.path
                        );
                        let response = ui.selectable_label(selected, label);
                        if response.clicked() {
                            self.selected_recommendation = Some(index);
                        }
                        if response.double_clicked() {
                            apply_after_render = true;
                        }
                        if selected {
                            ui.small(&item.reason);
                        }
                    }
                    if apply_after_render {
                        self.apply_selected_recommendation();
                    }
                });
            ui.horizontal(|ui| {
                let has_selection = self.selected_recommendation.is_some();
                if ui
                    .add_enabled(!busy && has_selection, egui::Button::new("使用所选项"))
                    .clicked()
                {
                    self.apply_selected_recommendation();
                }
                if ui
                    .add_enabled(
                        self.operation == Some(Operation::Recommendation),
                        egui::Button::new("取消扫描"),
                    )
                    .clicked()
                {
                    self.cancel();
                }
            });
        });
    }

    fn show_manual_card(&mut self, ui: &mut egui::Ui, busy: bool, theme: ThemeMode) {
        material_card(ui, theme, |ui| {
            ui.strong("手动配置迁移");
            let mut path_changed = false;
            let mut submit_analysis = false;
            ui.horizontal_wrapped(|ui| {
                ui.label("源路径");
                let source = ui.add_enabled(
                    !busy,
                    TextEdit::singleline(&mut self.source)
                        .hint_text("输入路径后按 Enter；或选择文件/目录")
                        .desired_width(320.0),
                );
                path_changed |= source.changed();
                submit_analysis |=
                    source.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                if ui.add_enabled(!busy, egui::Button::new("选文件")).clicked() {
                    if let Some(path) = rfd::FileDialog::new().pick_file() {
                        self.source = path.to_string_lossy().into_owned();
                        path_changed = true;
                        submit_analysis = true;
                    }
                }
                if ui.add_enabled(!busy, egui::Button::new("选目录")).clicked() {
                    if let Some(path) = rfd::FileDialog::new().pick_folder() {
                        self.source = path.to_string_lossy().into_owned();
                        path_changed = true;
                        submit_analysis = true;
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("目标目录");
                let destination = ui.add_enabled(
                    !busy,
                    TextEdit::singleline(&mut self.destination_root)
                        .hint_text("输入目标目录后按 Enter，或选择目录")
                        .desired_width(320.0),
                );
                path_changed |= destination.changed();
                submit_analysis |= destination.lost_focus()
                    && ui.input(|input| input.key_pressed(egui::Key::Enter));
                if ui
                    .add_enabled(!busy, egui::Button::new("选择目录"))
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new().pick_folder() {
                        self.destination_root = path.to_string_lossy().into_owned();
                        path_changed = true;
                        submit_analysis = true;
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("链接模式");
                ui.add_enabled_ui(!busy, |ui| {
                    egui::ComboBox::from_id_salt("ccleaner_softlink_mode")
                        .selected_text(self.mode.label())
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_value(
                                    &mut self.mode,
                                    CcleanerSoftlinkMode::Junction,
                                    "目录联接（推荐）",
                                )
                                .changed()
                            {
                                path_changed = true;
                                submit_analysis = true;
                            }
                            if ui
                                .selectable_value(
                                    &mut self.mode,
                                    CcleanerSoftlinkMode::Symlink,
                                    "符号链接",
                                )
                                .changed()
                            {
                                path_changed = true;
                                submit_analysis = true;
                            }
                        });
                });
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !busy
                            && !self.source.trim().is_empty()
                            && !self.destination_root.trim().is_empty(),
                        egui::Button::new(if self.analysis.is_some() {
                            "重新分析"
                        } else {
                            "分析迁移方案"
                        }),
                    )
                    .clicked()
                {
                    submit_analysis = true;
                }
                if ui
                    .add_enabled(self.can_cancel(), egui::Button::new("停止"))
                    .clicked()
                {
                    self.cancel();
                }
            });
            if path_changed {
                self.analysis = None;
                self.analysis_confirmed = false;
                self.analysis_confirmation.clear();
                self.result = None;
                self.error = None;
            }
            if submit_analysis {
                let has_paths =
                    !self.source.trim().is_empty() && !self.destination_root.trim().is_empty();
                if has_paths && !busy {
                    self.start_analysis(false);
                } else if !has_paths {
                    self.error = Some(
                        "请填写有效的现有源路径和目标目录；页面进入不会猜测迁移位置。".to_owned(),
                    );
                }
            }
            self.try_start_entry_analysis(busy);
            if !self.source.trim().is_empty() && !self.destination_root.trim().is_empty() {
                ui.small(format!(
                    "目标预览：{}\\{} · {}",
                    self.destination_root.trim().trim_end_matches(['\\', '/']),
                    source_name(&self.source),
                    self.mode.label()
                ));
            }
        });
    }

    fn show_analysis_card(&mut self, ui: &mut egui::Ui, busy: bool, theme: ThemeMode) {
        material_card(ui, theme, |ui| {
            ui.strong("执行前分析与确认");
            ui.label("分析会检查源路径类型、目标路径、空间估算、目标盘剩余空间、链接权限和可续迁断点。只有读取完整且确认项与路径匹配时才能开始迁移。");
            let Some(analysis) = self.analysis.clone() else {
                ui.label("请先执行迁移前分析。");
                return;
            };
            egui::Grid::new("ccleaner_softlink_analysis_grid")
                .num_columns(2)
                .spacing([14.0, 6.0])
                .show(ui, |ui| {
                    ui.label("源类型");
                    ui.label(analysis.source_kind.label());
                    ui.end_row();
                    ui.label("预计大小");
                    ui.label(format_size(analysis.source_size));
                    ui.end_row();
                    ui.label("目标路径");
                    ui.label(&analysis.target);
                    ui.end_row();
                    ui.label("目标剩余空间");
                    ui.label(
                        analysis
                            .target_free_bytes
                            .map(format_size)
                            .unwrap_or_else(|| "未知".to_owned()),
                    );
                    ui.end_row();
                    ui.label("链接权限");
                    ui.label(&analysis.permission_text);
                    ui.end_row();
                    ui.label("迁移策略");
                    ui.label(if analysis.resume_link_only {
                        "内容已迁移：只补建链接"
                    } else if analysis.resume_in_progress {
                        "发现匹配断点：逐项续迁"
                    } else if analysis.same_volume {
                        "优先同卷重命名"
                    } else {
                        "跨卷逐项迁移"
                    });
                    ui.end_row();
                });
            if !analysis.warnings.is_empty() {
                ui.colored_label(app_material::warning(), "风险提示");
                for warning in &analysis.warnings {
                    ui.colored_label(app_material::warning(), format!("• {warning}"));
                }
            }
            ui.colored_label(app_material::error(), "确认后会移动所选源文件或目录；跨卷取消时会保留已迁移项目和可续传半成品。目录联接仅支持目录。请确保目标盘有足够空间并关闭正在使用该目录的软件。");
            ui.add_enabled_ui(!busy, |ui| {
                ui.checkbox(
                    &mut self.analysis_confirmed,
                    "我已核对源路径、目标路径、估算空间和迁移风险",
                );
                ui.horizontal(|ui| {
                    ui.label(format!("输入 {CCLEANER_SOFTLINK_MOVE_CONFIRMATION}"));
                    ui.add(
                        TextEdit::singleline(&mut self.analysis_confirmation).desired_width(250.0),
                    );
                    let authorized = self.analysis_confirmed
                        && self.analysis_confirmation == CCLEANER_SOFTLINK_MOVE_CONFIRMATION;
                    if ui
                        .add_enabled(authorized, egui::Button::new("开始 / 继续迁移并创建链接"))
                        .clicked()
                    {
                        self.start_migration();
                    }
                });
            });
        });
    }

    fn show_history_card(&mut self, ui: &mut egui::Ui, busy: bool, theme: ThemeMode) {
        material_card(ui, theme, |ui| {
            ui.horizontal(|ui| {
                ui.strong("迁移历史");
                if ui.add_enabled(!busy, egui::Button::new("刷新")).clicked() {
                    self.start_history_refresh();
                }
            });
            if self.history.is_empty() {
                ui.label("暂无迁移记录。");
                return;
            }
            egui::ScrollArea::vertical()
                .max_height(150.0)
                .show(ui, |ui| {
                    for (index, record) in self.history.clone().iter().enumerate().rev() {
                        let selected = self.selected_history == Some(index);
                        let label = format!(
                            "{}  ·  {}  ·  {}  →  {}",
                            record.time,
                            record.mode.label(),
                            record.source,
                            record.target
                        );
                        if ui.selectable_label(selected, label).clicked() {
                            self.selected_history = Some(index);
                            self.undo_confirmed = false;
                            self.undo_confirmation.clear();
                        }
                    }
                });
            if let Some(record) = self
                .selected_history
                .and_then(|index| self.history.get(index))
                .cloned()
            {
                ui.add_enabled_ui(!busy, |ui| {
                        ui.colored_label(app_material::warning(), "撤销会移除原位置链接，并将目标内容逐项移回原路径；目标或原路径发生变化时操作会停止。");
                        ui.checkbox(&mut self.undo_confirmed, "我确认要将此记录中的迁移内容恢复到原路径");
                        ui.horizontal(|ui| {
                            ui.label(format!("输入 {CCLEANER_SOFTLINK_UNDO_CONFIRMATION}"));
                            ui.add(TextEdit::singleline(&mut self.undo_confirmation).desired_width(250.0));
                            let authorized = self.undo_confirmed && self.undo_confirmation == CCLEANER_SOFTLINK_UNDO_CONFIRMATION;
                            if ui.add_enabled(authorized, egui::Button::new("撤销选中迁移")).clicked() {
                                self.start_undo(record.clone());
                            }
                        });
                    });
            }
        });
    }

    fn apply_selected_recommendation(&mut self) {
        let Some(index) = self.selected_recommendation else {
            return;
        };
        let Some(path) = self
            .recommendations
            .get(index)
            .map(|item| item.path.clone())
        else {
            return;
        };
        self.source = path.clone();
        self.analysis = None;
        self.analysis_confirmed = false;
        self.analysis_confirmation.clear();
        self.result = None;
    }

    fn start_analysis(&mut self, automatic_entry: bool) {
        if self.is_busy()
            || self.source.trim().is_empty()
            || self.destination_root.trim().is_empty()
        {
            return;
        }
        self.entry_analysis_pending = false;
        self.begin_operation(Operation::Analysis);
        self.analysis = None;
        self.result = None;
        self.error = None;
        self.analysis_confirmed = false;
        self.analysis_confirmation.clear();
        let provider = Arc::clone(&self.provider);
        let cancellation = self.cancellation.clone();
        let source = self.source.clone();
        let destination = self.destination_root.clone();
        let drive_roots = self.drive_roots.clone();
        let mode = self.mode;
        let progress = Arc::clone(&self.progress);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        thread::spawn(move || {
            let report = |value| set_progress(&progress, ProgressSnapshot::Operation(value));
            let targets_are_still_local = !automatic_entry
                || (drive_roots
                    .iter()
                    .any(|root| path_is_under_local_drive(&source, root))
                    && drive_roots
                        .iter()
                        .any(|root| path_is_under_local_drive(&destination, root)));
            let result = if targets_are_still_local {
                provider.analyze(&source, &destination, mode, &cancellation, &report)
            } else {
                Err("自动分析目标在任务启动前已变化或不再是本机普通路径。".to_owned())
            };
            let _ = sender.send(WorkerMessage::Analysis(result));
        });
    }

    fn start_recommendation_scan(&mut self) {
        if self.is_busy() || self.selected_roots.is_empty() {
            return;
        }
        self.begin_operation(Operation::Recommendation);
        self.recommendation_summary = None;
        self.recommendations.clear();
        self.error = None;
        let provider = Arc::clone(&self.provider);
        let roots = self.selected_roots.iter().cloned().collect::<Vec<_>>();
        let cancellation = self.cancellation.clone();
        let progress = Arc::clone(&self.progress);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        thread::spawn(move || {
            let report = |value| set_progress(&progress, ProgressSnapshot::Recommendation(value));
            let result = provider.recommend(&roots, &cancellation, &report);
            let _ = sender.send(WorkerMessage::Recommendation(result));
        });
    }

    fn start_migration(&mut self) {
        let Some(analysis) = self.analysis.clone() else {
            return;
        };
        if self.is_busy()
            || !self.analysis_confirmed
            || self.analysis_confirmation != CCLEANER_SOFTLINK_MOVE_CONFIRMATION
        {
            return;
        }
        self.begin_operation(Operation::Migration);
        self.result = None;
        self.error = None;
        let provider = Arc::clone(&self.provider);
        let cancellation = self.cancellation.clone();
        let confirmation = self.analysis_confirmation.clone();
        let confirmed = self.analysis_confirmed;
        let progress = Arc::clone(&self.progress);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        thread::spawn(move || {
            let report = |value| set_progress(&progress, ProgressSnapshot::Operation(value));
            let result =
                provider.migrate(&analysis, confirmed, &confirmation, &cancellation, &report);
            let _ = sender.send(WorkerMessage::Migration(result));
        });
    }

    fn start_history_refresh(&mut self) {
        if self.is_busy() {
            return;
        }
        self.begin_operation(Operation::History);
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        thread::spawn(move || {
            let _ = sender.send(WorkerMessage::History(provider.history()));
        });
    }

    fn try_start_entry_analysis(&mut self, host_busy: bool) {
        if self.entry_analysis_pending
            && !host_busy
            && !self.is_busy()
            && self.has_local_analysis_targets()
        {
            self.start_analysis(true);
        }
    }

    fn try_start_entry_history(&mut self) {
        if self.entry_history_pending && !self.is_busy() {
            self.entry_history_pending = false;
            self.start_history_refresh();
        }
    }

    fn has_local_analysis_targets(&self) -> bool {
        !self.source.trim().is_empty()
            && !self.destination_root.trim().is_empty()
            && self
                .drive_roots
                .iter()
                .any(|root| path_is_under_local_drive(&self.source, root))
            && self
                .drive_roots
                .iter()
                .any(|root| path_is_under_local_drive(&self.destination_root, root))
    }

    fn start_undo(&mut self, record: CcleanerSoftlinkHistoryRecord) {
        if self.is_busy()
            || !self.undo_confirmed
            || self.undo_confirmation != CCLEANER_SOFTLINK_UNDO_CONFIRMATION
        {
            return;
        }
        self.begin_operation(Operation::Undo);
        self.error = None;
        self.result = None;
        let provider = Arc::clone(&self.provider);
        let cancellation = self.cancellation.clone();
        let confirmed = self.undo_confirmed;
        let confirmation = self.undo_confirmation.clone();
        let progress = Arc::clone(&self.progress);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        thread::spawn(move || {
            let report = |value| set_progress(&progress, ProgressSnapshot::Operation(value));
            let result = provider.undo(&record, confirmed, &confirmation, &cancellation, &report);
            let _ = sender.send(WorkerMessage::Undo(result));
        });
    }

    fn begin_operation(&mut self, operation: Operation) {
        self.operation = Some(operation);
        self.cancellation = CancellationToken::default();
        self.clear_progress();
    }

    fn clear_progress(&mut self) {
        if let Ok(mut progress) = self.progress.lock() {
            *progress = None;
        }
    }
}

fn material_card(ui: &mut egui::Ui, theme: ThemeMode, contents: impl FnOnce(&mut egui::Ui)) {
    app_material_card(ui, theme, contents);
}

fn set_progress(progress: &Mutex<Option<ProgressSnapshot>>, value: ProgressSnapshot) {
    if let Ok(mut current) = progress.lock() {
        *current = Some(value);
    }
}

fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

fn source_name(source: &str) -> String {
    source
        .trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or("-")
        .to_owned()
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
    if root.len() != 2 || !root.eq_ignore_ascii_case(&path[..2]) {
        return false;
    }
    !path[3..]
        .split(['\\', '/'])
        .any(|component| component == "..")
}

fn recommendation_summary(scan: &CcleanerSoftlinkRecommendationScan) -> String {
    if scan.cancelled {
        format!("推荐扫描已取消；已列出 {} 项。", scan.recommendations.len())
    } else if scan.recommendations.is_empty() {
        "未找到合适的推荐目录。".to_owned()
    } else {
        format!("已找到 {} 个推荐目录。", scan.recommendations.len())
    }
}
