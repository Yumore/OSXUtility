use crate::activity_task_handle::ActivityTaskHandle;
use crate::activity_task_reporter::ActivityTaskReporter;
use crate::{language::Language, material_card as app_material_card};
use app_core::cancellation::CancellationToken;
use app_core::ccleaner_softlink::{
    CcleanerSoftlinkAnalysis, CcleanerSoftlinkHistoryRecord, CcleanerSoftlinkMode,
    CcleanerSoftlinkOperationResult, CcleanerSoftlinkProgress, CcleanerSoftlinkProgressStage,
    CcleanerSoftlinkProvider, CcleanerSoftlinkRecommendation,
    CcleanerSoftlinkRecommendationProgress, CcleanerSoftlinkRecommendationScan,
    CCLEANER_SOFTLINK_MOVE_CONFIRMATION, CCLEANER_SOFTLINK_UNDO_CONFIRMATION,
};
use app_core::status::OperationStatus;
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
    activity_tasks: ActivityTaskHandle,
    activity: Option<ActivityTaskReporter>,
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
    pub(super) fn new(
        activity_tasks: ActivityTaskHandle,
        provider: Arc<dyn CcleanerSoftlinkProvider>,
    ) -> Self {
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
            activity_tasks,
            activity: None,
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

    pub(super) fn analyze_existing_paths_on_entry(&mut self, language: Language) {
        self.entry_analysis_pending = true;
        if !self.has_local_analysis_targets() {
            self.entry_analysis_pending = false;
            self.error = Some(
                "分类自动分析只接受本机普通路径；缺少路径、UNC/远程盘、目录联接或含 .. 的路径不会自动分析。请检查路径，或手动操作。"
                    .to_owned(),
            );
            return;
        }
        self.try_start_entry_analysis(false, language);
    }

    pub(super) fn refresh_history_on_entry(&mut self, language: Language) {
        self.entry_history_pending = true;
        if !self.is_busy() {
            self.try_start_entry_history(language);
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

    pub(super) fn take_history_events(
        &mut self,
        language: Language,
    ) -> Vec<(String, String, String)> {
        std::mem::take(&mut self.history_events)
            .into_iter()
            .map(|(action, _target, detail)| {
                (
                    localize_softlink_history_action(language, &action),
                    crate::language::text(language, "softlink_history_target").to_owned(),
                    localize_softlink_history_detail(language, &detail),
                )
            })
            .collect()
    }

    pub(super) fn poll(&mut self, context: &egui::Context, language: Language) {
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
                                    self.finish_activity(
                                        OperationStatus::Success,
                                        crate::language::text(
                                            language,
                                            "softlink_activity_analysis_complete",
                                        )
                                        .to_owned(),
                                    );
                                }
                                Err(error) => {
                                    self.analysis = None;
                                    self.error = Some(error);
                                    self.push_history("Analyze Softlink Plan", "result=failed");
                                    let (status, summary_key) = if self.cancellation.is_cancelled()
                                    {
                                        (OperationStatus::Cancelled, "softlink_activity_cancelled")
                                    } else {
                                        (OperationStatus::Failure, "softlink_activity_failed")
                                    };
                                    self.finish_activity(
                                        status,
                                        crate::language::text(language, summary_key).to_owned(),
                                    );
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
                                    let status = if scan.cancelled {
                                        OperationStatus::Cancelled
                                    } else if error_count > 0 {
                                        OperationStatus::Partial
                                    } else {
                                        OperationStatus::Success
                                    };
                                    let candidate_count = count.to_string();
                                    let issue_count = error_count.to_string();
                                    self.finish_activity(
                                        status,
                                        render_softlink_template(
                                            crate::language::text(
                                                language,
                                                "softlink_activity_recommendation_summary",
                                            ),
                                            &[
                                                ("candidates", &candidate_count),
                                                ("issues", &issue_count),
                                            ],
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
                                    let (status, summary_key) = if self.cancellation.is_cancelled()
                                    {
                                        (OperationStatus::Cancelled, "softlink_activity_cancelled")
                                    } else {
                                        (OperationStatus::Failure, "softlink_activity_failed")
                                    };
                                    self.finish_activity(
                                        status,
                                        crate::language::text(language, summary_key).to_owned(),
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
                                    self.record_softlink_persistence_error(&result.message);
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
                                    let (status, summary_key) = if result.cancelled {
                                        (OperationStatus::Cancelled, "softlink_activity_cancelled")
                                    } else if result.succeeded {
                                        (
                                            OperationStatus::Success,
                                            "softlink_activity_migration_complete",
                                        )
                                    } else {
                                        (
                                            OperationStatus::Partial,
                                            "softlink_activity_migration_incomplete",
                                        )
                                    };
                                    self.finish_activity(
                                        status,
                                        crate::language::text(language, summary_key).to_owned(),
                                    );
                                    self.result = Some(result);
                                }
                                Err(error) => {
                                    self.record_softlink_persistence_error(&error);
                                    self.error = Some(error);
                                    self.push_history(
                                        "Migrate C Cleaner Cache",
                                        &format!("mode={mode} result=failed"),
                                    );
                                    let (status, summary_key) = if self.cancellation.is_cancelled()
                                    {
                                        (OperationStatus::Cancelled, "softlink_activity_cancelled")
                                    } else {
                                        (OperationStatus::Failure, "softlink_activity_failed")
                                    };
                                    self.finish_activity(
                                        status,
                                        crate::language::text(language, summary_key).to_owned(),
                                    );
                                }
                            }
                            self.start_history_refresh(language);
                        }
                        WorkerMessage::History(result) => {
                            self.operation = None;
                            match result {
                                Ok(history) => {
                                    let count = history.len();
                                    let record_count = count.to_string();
                                    self.history = history;
                                    self.selected_history = self.history.len().checked_sub(1);
                                    self.push_history(
                                        "Load Softlink History",
                                        &format!("result=loaded records={count}"),
                                    );
                                    self.finish_activity(
                                        OperationStatus::Success,
                                        render_softlink_template(
                                            crate::language::text(
                                                language,
                                                "softlink_activity_history_summary",
                                            ),
                                            &[("count", &record_count)],
                                        ),
                                    );
                                }
                                Err(error) => {
                                    self.activity_tasks.record_sampled_session_error(
                                        "Read Cleaner Plus soft-link history",
                                        error.clone(),
                                        2,
                                    );
                                    self.error = Some(error);
                                    self.push_history("Load Softlink History", "result=failed");
                                    self.finish_activity(
                                        OperationStatus::Failure,
                                        crate::language::text(language, "softlink_activity_failed")
                                            .to_owned(),
                                    );
                                }
                            }
                        }
                        WorkerMessage::Undo(result) => {
                            self.operation = None;
                            self.undo_confirmed = false;
                            self.undo_confirmation.clear();
                            match result {
                                Ok(result) => {
                                    self.record_softlink_persistence_error(&result.message);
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
                                    let (status, summary_key) = if result.cancelled {
                                        (OperationStatus::Cancelled, "softlink_activity_cancelled")
                                    } else if result.succeeded {
                                        (
                                            OperationStatus::Success,
                                            "softlink_activity_undo_complete",
                                        )
                                    } else {
                                        (
                                            OperationStatus::Partial,
                                            "softlink_activity_undo_incomplete",
                                        )
                                    };
                                    self.finish_activity(
                                        status,
                                        crate::language::text(language, summary_key).to_owned(),
                                    );
                                    self.result = Some(result);
                                }
                                Err(error) => {
                                    self.record_softlink_persistence_error(&error);
                                    self.error = Some(error);
                                    self.push_history(
                                        "Restore C Cleaner Softlink",
                                        "result=failed",
                                    );
                                    let (status, summary_key) = if self.cancellation.is_cancelled()
                                    {
                                        (OperationStatus::Cancelled, "softlink_activity_cancelled")
                                    } else {
                                        (OperationStatus::Failure, "softlink_activity_failed")
                                    };
                                    self.finish_activity(
                                        status,
                                        crate::language::text(language, summary_key).to_owned(),
                                    );
                                }
                            }
                            self.start_history_refresh(language);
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
                        self.finish_activity(
                            OperationStatus::Unknown,
                            crate::language::text(language, "softlink_activity_unknown").to_owned(),
                        );
                        if matches!(operation, Operation::Migration | Operation::Undo) {
                            self.start_history_refresh(language);
                        }
                    }
                    break;
                }
            }
        }
        self.report_activity_progress(language);
        if self.entry_history_pending && !self.is_busy() {
            self.try_start_entry_history(language);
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

    fn record_softlink_persistence_error(&self, message: &str) {
        let is_history_error = message.contains("保存历史失败") || message.contains("软链接历史");
        let is_checkpoint_error = [
            "解析迁移断点失败",
            "迁移断点版本不受支持",
            "读取配置文件失败",
            "配置文件缺少父目录",
            "配置文件超过",
            "配置临时文件",
            "创建配置目录失败",
            "原子发布配置文件",
            "序列化配置失败",
            "配置目录定位",
            "运行时配置目录",
            "无法定位 AntiDefender 程序目录",
        ]
        .iter()
        .any(|needle| message.contains(needle));
        if is_history_error || is_checkpoint_error {
            let context = if is_history_error {
                "Persist Cleaner Plus soft-link history"
            } else {
                "Persist Cleaner Plus soft-link migration state"
            };
            self.activity_tasks
                .record_sampled_session_error(context, message, 2);
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        host_busy: bool,
    ) {
        self.poll(ui.ctx(), language);
        self.show_contents(ui, theme, language, host_busy);
    }

    pub(super) fn cancel(&mut self) {
        if self.can_cancel() {
            self.cancellation.cancel();
        }
    }

    fn show_contents(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        host_busy: bool,
    ) {
        let text = |key| crate::language::text(language, key);
        let busy = self.is_busy() || host_busy;
        ui.label(text("softlink_intro"));
        ui.add_space(4.0);

        match self.operation {
            Some(Operation::Analysis) => crate::loading(ui, text("softlink_loading_analysis")),
            Some(Operation::Recommendation) => {
                crate::loading(ui, text("softlink_loading_recommendations"))
            }
            Some(Operation::Migration) => crate::loading(ui, text("softlink_loading_migration")),
            Some(Operation::History) => crate::loading(ui, text("softlink_loading_history")),
            Some(Operation::Undo) => crate::loading(ui, text("softlink_loading_undo")),
            None => {}
        }
        if let Some(progress) = self.progress.lock().ok().and_then(|value| value.clone()) {
            match progress {
                ProgressSnapshot::Operation(progress) => {
                    let message = localize_softlink_message(language, &progress.message);
                    let completed = progress.completed_items.to_string();
                    let total = progress.total_items.to_string();
                    ui.small(render_softlink_template(
                        text("softlink_progress_operation"),
                        &[
                            ("message", &message),
                            ("completed", &completed),
                            ("total", &total),
                            ("path", &progress.current_path),
                        ],
                    ));
                }
                ProgressSnapshot::Recommendation(progress) => {
                    let message = localize_softlink_message(language, &progress.message);
                    let completed = progress.completed_roots.to_string();
                    let total = progress.total_roots.to_string();
                    ui.small(render_softlink_template(
                        text("softlink_progress_recommendation"),
                        &[
                            ("message", &message),
                            ("completed", &completed),
                            ("total", &total),
                            ("path", &progress.current_path),
                        ],
                    ));
                }
            }
        }

        self.show_recommendation_card(ui, language, busy, theme);
        ui.add_space(4.0);
        self.show_manual_card(ui, language, busy, theme);
        ui.add_space(4.0);
        self.show_analysis_card(ui, language, busy, theme);
        ui.add_space(4.0);
        self.show_history_card(ui, language, busy, theme);

        if let Some(error) = &self.error {
            ui.add_space(6.0);
            ui.colored_label(
                app_material::error(),
                localize_softlink_message(language, error),
            );
        }
        if let Some(result) = &self.result {
            ui.add_space(4.0);
            let color = if result.succeeded {
                app_material::success()
            } else {
                app_material::error()
            };
            let status = text(if result.succeeded {
                "softlink_result_complete"
            } else if result.cancelled {
                "softlink_result_cancelled"
            } else {
                "softlink_result_incomplete"
            });
            let message = localize_softlink_message(language, &result.message);
            ui.colored_label(
                color,
                render_softlink_template(
                    text("softlink_result_summary"),
                    &[("status", status), ("message", &message)],
                ),
            );
        }
    }

    fn show_recommendation_card(
        &mut self,
        ui: &mut egui::Ui,
        language: Language,
        busy: bool,
        theme: ThemeMode,
    ) {
        let text = |key| crate::language::text(language, key);
        material_card(ui, theme, |ui| {
            ui.strong(text("softlink_recommendation_title"));
            ui.label(text("softlink_recommendation_description"));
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
                    ui.colored_label(app_material::error(), text("softlink_no_fixed_drives"));
                }
                if ui
                    .add_enabled(
                        !busy && !self.selected_roots.is_empty(),
                        egui::Button::new(text("softlink_refresh_recommendations")),
                    )
                    .clicked()
                {
                    self.start_recommendation_scan(language);
                }
            });
            if let Some(summary) = &self.recommendation_summary {
                ui.small(localize_softlink_message(language, summary));
            }
            if self.recommendations.is_empty() {
                ui.label(text("softlink_no_recommendations"));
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
                            ui.small(localize_softlink_message(language, &item.reason));
                        }
                    }
                    if apply_after_render {
                        self.apply_selected_recommendation();
                    }
                });
            ui.horizontal(|ui| {
                let has_selection = self.selected_recommendation.is_some();
                if ui
                    .add_enabled(
                        !busy && has_selection,
                        egui::Button::new(text("softlink_use_selected")),
                    )
                    .clicked()
                {
                    self.apply_selected_recommendation();
                }
                if ui
                    .add_enabled(
                        self.operation == Some(Operation::Recommendation),
                        egui::Button::new(text("softlink_cancel_scan")),
                    )
                    .clicked()
                {
                    self.cancel();
                }
            });
        });
    }

    fn show_manual_card(
        &mut self,
        ui: &mut egui::Ui,
        language: Language,
        busy: bool,
        theme: ThemeMode,
    ) {
        let text = |key| crate::language::text(language, key);
        material_card(ui, theme, |ui| {
            ui.strong(text("softlink_manual_title"));
            let mut path_changed = false;
            let mut submit_analysis = false;
            ui.horizontal_wrapped(|ui| {
                ui.label(text("softlink_source_path"));
                let source = ui.add_enabled(
                    !busy,
                    TextEdit::singleline(&mut self.source)
                        .hint_text(text("softlink_source_path_hint"))
                        .desired_width(320.0),
                );
                path_changed |= source.changed();
                submit_analysis |=
                    source.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                if ui
                    .add_enabled(!busy, egui::Button::new(text("softlink_choose_file")))
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new().pick_file() {
                        self.source = path.to_string_lossy().into_owned();
                        path_changed = true;
                        submit_analysis = true;
                    }
                }
                if ui
                    .add_enabled(!busy, egui::Button::new(text("softlink_choose_folder")))
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new().pick_folder() {
                        self.source = path.to_string_lossy().into_owned();
                        path_changed = true;
                        submit_analysis = true;
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(text("softlink_destination_root"));
                let destination = ui.add_enabled(
                    !busy,
                    TextEdit::singleline(&mut self.destination_root)
                        .hint_text(text("softlink_destination_hint"))
                        .desired_width(320.0),
                );
                path_changed |= destination.changed();
                submit_analysis |= destination.lost_focus()
                    && ui.input(|input| input.key_pressed(egui::Key::Enter));
                if ui
                    .add_enabled(!busy, egui::Button::new(text("softlink_choose_folder")))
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
                ui.label(text("softlink_link_mode"));
                ui.add_enabled_ui(!busy, |ui| {
                    egui::ComboBox::from_id_salt("ccleaner_softlink_mode")
                        .selected_text(softlink_mode_label(language, self.mode))
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_value(
                                    &mut self.mode,
                                    CcleanerSoftlinkMode::Junction,
                                    text("softlink_mode_junction_recommended"),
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
                                    text("softlink_mode_symlink"),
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
                            text("softlink_reanalyze")
                        } else {
                            text("softlink_analyze")
                        }),
                    )
                    .clicked()
                {
                    submit_analysis = true;
                }
                if ui
                    .add_enabled(self.can_cancel(), egui::Button::new(text("softlink_stop")))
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
                    self.start_analysis(false, language);
                } else if !has_paths {
                    self.error = Some(
                        "请填写有效的现有源路径和目标目录；页面进入不会猜测迁移位置。".to_owned(),
                    );
                }
            }
            self.try_start_entry_analysis(busy, language);
            if !self.source.trim().is_empty() && !self.destination_root.trim().is_empty() {
                let target = format!(
                    "{}\\{}",
                    self.destination_root.trim().trim_end_matches(['\\', '/']),
                    source_name(&self.source)
                );
                ui.small(render_softlink_template(
                    text("softlink_target_preview"),
                    &[
                        ("path", &target),
                        ("mode", softlink_mode_label(language, self.mode)),
                    ],
                ));
            }
        });
    }

    fn show_analysis_card(
        &mut self,
        ui: &mut egui::Ui,
        language: Language,
        busy: bool,
        theme: ThemeMode,
    ) {
        let text = |key| crate::language::text(language, key);
        material_card(ui, theme, |ui| {
            ui.strong(text("softlink_analysis_title"));
            ui.label(text("softlink_analysis_description"));
            let Some(analysis) = self.analysis.clone() else {
                ui.label(text("softlink_analysis_pending"));
                return;
            };
            egui::Grid::new("ccleaner_softlink_analysis_grid")
                .num_columns(2)
                .spacing([14.0, 6.0])
                .show(ui, |ui| {
                    ui.label(text("softlink_analysis_source_kind"));
                    ui.label(softlink_source_kind_label(language, analysis.source_kind));
                    ui.end_row();
                    ui.label(text("softlink_analysis_estimated_size"));
                    ui.label(format_size(analysis.source_size));
                    ui.end_row();
                    ui.label(text("softlink_analysis_target_path"));
                    ui.label(&analysis.target);
                    ui.end_row();
                    ui.label(text("softlink_analysis_free_space"));
                    ui.label(
                        analysis
                            .target_free_bytes
                            .map(format_size)
                            .unwrap_or_else(|| text("softlink_unknown").to_owned()),
                    );
                    ui.end_row();
                    ui.label(text("softlink_analysis_permission"));
                    ui.label(localize_softlink_message(
                        language,
                        &analysis.permission_text,
                    ));
                    ui.end_row();
                    ui.label(text("softlink_analysis_strategy"));
                    ui.label(if analysis.resume_link_only {
                        text("softlink_strategy_link_only")
                    } else if analysis.resume_in_progress {
                        text("softlink_strategy_resume")
                    } else if analysis.same_volume {
                        text("softlink_strategy_same_volume")
                    } else {
                        text("softlink_strategy_cross_volume")
                    });
                    ui.end_row();
                });
            if !analysis.warnings.is_empty() {
                ui.colored_label(app_material::warning(), text("softlink_risk_title"));
                for warning in &analysis.warnings {
                    ui.colored_label(
                        app_material::warning(),
                        format!("• {}", localize_softlink_message(language, warning)),
                    );
                }
            }
            ui.colored_label(app_material::error(), text("softlink_move_warning"));
            ui.add_enabled_ui(!busy, |ui| {
                ui.checkbox(
                    &mut self.analysis_confirmed,
                    text("softlink_move_confirm_checkbox"),
                );
                ui.horizontal(|ui| {
                    ui.label(render_softlink_template(
                        text("softlink_confirmation_prompt"),
                        &[("phrase", CCLEANER_SOFTLINK_MOVE_CONFIRMATION)],
                    ));
                    ui.add(
                        TextEdit::singleline(&mut self.analysis_confirmation).desired_width(250.0),
                    );
                    let authorized = self.analysis_confirmed
                        && self.analysis_confirmation == CCLEANER_SOFTLINK_MOVE_CONFIRMATION;
                    if ui
                        .add_enabled(
                            authorized,
                            egui::Button::new(text("softlink_start_migration")),
                        )
                        .clicked()
                    {
                        self.start_migration(language);
                    }
                });
            });
        });
    }

    fn show_history_card(
        &mut self,
        ui: &mut egui::Ui,
        language: Language,
        busy: bool,
        theme: ThemeMode,
    ) {
        let text = |key| crate::language::text(language, key);
        material_card(ui, theme, |ui| {
            ui.horizontal(|ui| {
                ui.strong(text("softlink_history_title"));
                if ui
                    .add_enabled(!busy, egui::Button::new(text("softlink_refresh_history")))
                    .clicked()
                {
                    self.start_history_refresh(language);
                }
            });
            if self.history.is_empty() {
                ui.label(text("softlink_history_empty"));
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
                            softlink_mode_label(language, record.mode),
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
                    ui.colored_label(app_material::warning(), text("softlink_undo_warning"));
                    ui.checkbox(
                        &mut self.undo_confirmed,
                        text("softlink_undo_confirm_checkbox"),
                    );
                    ui.horizontal(|ui| {
                        ui.label(render_softlink_template(
                            text("softlink_confirmation_prompt"),
                            &[("phrase", CCLEANER_SOFTLINK_UNDO_CONFIRMATION)],
                        ));
                        ui.add(
                            TextEdit::singleline(&mut self.undo_confirmation).desired_width(250.0),
                        );
                        let authorized = self.undo_confirmed
                            && self.undo_confirmation == CCLEANER_SOFTLINK_UNDO_CONFIRMATION;
                        if ui
                            .add_enabled(
                                authorized,
                                egui::Button::new(text("softlink_undo_selected")),
                            )
                            .clicked()
                        {
                            self.start_undo(record.clone(), language);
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

    fn start_analysis(&mut self, automatic_entry: bool, language: Language) {
        if self.is_busy()
            || self.source.trim().is_empty()
            || self.destination_root.trim().is_empty()
        {
            return;
        }
        self.entry_analysis_pending = false;
        self.begin_operation(Operation::Analysis, language);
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
        let worker = thread::spawn(move || {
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
        self.activity_tasks.track_shutdown_worker(worker);
    }

    fn start_recommendation_scan(&mut self, language: Language) {
        if self.is_busy() || self.selected_roots.is_empty() {
            return;
        }
        self.begin_operation(Operation::Recommendation, language);
        self.recommendation_summary = None;
        self.recommendations.clear();
        self.error = None;
        let provider = Arc::clone(&self.provider);
        let roots = self.selected_roots.iter().cloned().collect::<Vec<_>>();
        let cancellation = self.cancellation.clone();
        let progress = Arc::clone(&self.progress);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        let worker = thread::spawn(move || {
            let report = |value| set_progress(&progress, ProgressSnapshot::Recommendation(value));
            let result = provider.recommend(&roots, &cancellation, &report);
            let _ = sender.send(WorkerMessage::Recommendation(result));
        });
        self.activity_tasks.track_shutdown_worker(worker);
    }

    fn start_migration(&mut self, language: Language) {
        let Some(analysis) = self.analysis.clone() else {
            return;
        };
        if self.is_busy()
            || !self.analysis_confirmed
            || self.analysis_confirmation != CCLEANER_SOFTLINK_MOVE_CONFIRMATION
        {
            return;
        }
        self.begin_operation(Operation::Migration, language);
        self.result = None;
        self.error = None;
        let provider = Arc::clone(&self.provider);
        let cancellation = self.cancellation.clone();
        let confirmation = self.analysis_confirmation.clone();
        let confirmed = self.analysis_confirmed;
        let progress = Arc::clone(&self.progress);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        let worker = thread::spawn(move || {
            let report = |value| set_progress(&progress, ProgressSnapshot::Operation(value));
            let result =
                provider.migrate(&analysis, confirmed, &confirmation, &cancellation, &report);
            let _ = sender.send(WorkerMessage::Migration(result));
        });
        self.activity_tasks.track_shutdown_worker(worker);
    }

    fn start_history_refresh(&mut self, language: Language) {
        if self.is_busy() {
            return;
        }
        self.begin_operation(Operation::History, language);
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        let worker = thread::spawn(move || {
            let _ = sender.send(WorkerMessage::History(provider.history()));
        });
        self.activity_tasks.track_shutdown_worker(worker);
    }

    fn try_start_entry_analysis(&mut self, host_busy: bool, language: Language) {
        if self.entry_analysis_pending
            && !host_busy
            && !self.is_busy()
            && self.has_local_analysis_targets()
        {
            self.start_analysis(true, language);
        }
    }

    fn try_start_entry_history(&mut self, language: Language) {
        if self.entry_history_pending && !self.is_busy() {
            self.entry_history_pending = false;
            self.start_history_refresh(language);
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

    fn start_undo(&mut self, record: CcleanerSoftlinkHistoryRecord, language: Language) {
        if self.is_busy()
            || !self.undo_confirmed
            || self.undo_confirmation != CCLEANER_SOFTLINK_UNDO_CONFIRMATION
        {
            return;
        }
        self.begin_operation(Operation::Undo, language);
        self.error = None;
        self.result = None;
        let provider = Arc::clone(&self.provider);
        let cancellation = self.cancellation.clone();
        let confirmed = self.undo_confirmed;
        let confirmation = self.undo_confirmation.clone();
        let progress = Arc::clone(&self.progress);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        let worker = thread::spawn(move || {
            let report = |value| set_progress(&progress, ProgressSnapshot::Operation(value));
            let result = provider.undo(&record, confirmed, &confirmation, &cancellation, &report);
            let _ = sender.send(WorkerMessage::Undo(result));
        });
        self.activity_tasks.track_shutdown_worker(worker);
    }

    fn begin_operation(&mut self, operation: Operation, language: Language) {
        self.operation = Some(operation);
        self.cancellation = CancellationToken::default();
        self.clear_progress();
        let (title_key, stage_key) = softlink_activity_keys(operation);
        let title = crate::language::text(language, title_key);
        let stage = crate::language::text(language, stage_key);
        let mut activity = if operation == Operation::History {
            self.activity_tasks
                .begin(title, crate::language::text(language, "nav_cleanup"))
        } else {
            self.activity_tasks.begin_cancellable(
                title,
                crate::language::text(language, "nav_cleanup"),
                self.cancellation.clone(),
            )
        };
        activity.progress(stage, None, None, stage);
        self.activity = Some(activity);
    }

    fn report_activity_progress(&mut self, language: Language) {
        let Some(operation) = self.operation else {
            return;
        };
        let progress = self.progress.lock().ok().and_then(|value| value.clone());
        let (stage_key, completed, total) = match (operation, progress) {
            (Operation::Recommendation, Some(ProgressSnapshot::Recommendation(progress))) => (
                "softlink_activity_recommendation_stage",
                Some(progress.completed_roots as u64),
                (progress.total_roots > 0).then_some(progress.total_roots as u64),
            ),
            (
                Operation::Analysis | Operation::Migration | Operation::Undo,
                Some(ProgressSnapshot::Operation(progress)),
            ) => (
                softlink_activity_progress_stage_key(operation, progress.stage),
                Some(progress.completed_items as u64),
                (progress.total_items > 0).then_some(progress.total_items as u64),
            ),
            _ => return,
        };
        let Some(activity) = self.activity.as_mut() else {
            return;
        };
        let stage = crate::language::text(language, stage_key);
        activity.progress(stage, completed, total, stage);
    }

    fn finish_activity(&mut self, status: OperationStatus, summary: String) {
        if let Some(mut activity) = self.activity.take() {
            activity.finish(status, summary);
        }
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

fn softlink_activity_keys(operation: Operation) -> (&'static str, &'static str) {
    match operation {
        Operation::Analysis => (
            "softlink_activity_analysis_title",
            "softlink_activity_analysis_stage",
        ),
        Operation::Recommendation => (
            "softlink_activity_recommendation_title",
            "softlink_activity_recommendation_stage",
        ),
        Operation::Migration => (
            "softlink_activity_migration_title",
            "softlink_activity_migration_stage",
        ),
        Operation::History => (
            "softlink_activity_history_title",
            "softlink_activity_history_stage",
        ),
        Operation::Undo => (
            "softlink_activity_undo_title",
            "softlink_activity_undo_stage",
        ),
    }
}

fn softlink_activity_progress_stage_key(
    operation: Operation,
    stage: Option<CcleanerSoftlinkProgressStage>,
) -> &'static str {
    match stage {
        Some(CcleanerSoftlinkProgressStage::Validating) => "softlink_progress_validating",
        Some(CcleanerSoftlinkProgressStage::Estimating) => "softlink_progress_estimating",
        Some(CcleanerSoftlinkProgressStage::Moving) => "softlink_progress_moving_items",
        Some(CcleanerSoftlinkProgressStage::Linking) => "softlink_progress_creating_link",
        Some(CcleanerSoftlinkProgressStage::Recording) => "softlink_progress_saving_history",
        Some(CcleanerSoftlinkProgressStage::Undoing) => "softlink_progress_restoring",
        Some(CcleanerSoftlinkProgressStage::Done) => "softlink_activity_done_stage",
        None => match operation {
            Operation::Analysis => "softlink_activity_analysis_stage",
            Operation::Recommendation => "softlink_activity_recommendation_stage",
            Operation::Migration => "softlink_activity_migration_stage",
            Operation::History => "softlink_activity_history_stage",
            Operation::Undo => "softlink_activity_undo_stage",
        },
    }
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

fn render_softlink_template(template: &str, values: &[(&str, &str)]) -> String {
    let mut rendered = String::with_capacity(template.len());
    let mut remaining = template;
    while let Some(open) = remaining.find('{') {
        let Some(close_offset) = remaining[open..].find('}') else {
            rendered.push_str(remaining);
            return rendered;
        };
        let close = open + close_offset;
        rendered.push_str(&remaining[..open]);
        let name = &remaining[open + 1..close];
        if let Some((_, value)) = values.iter().find(|(key, _)| *key == name) {
            rendered.push_str(value);
        } else {
            rendered.push_str(&remaining[open..=close]);
        }
        remaining = &remaining[close + 1..];
    }
    rendered.push_str(remaining);
    rendered
}

fn softlink_mode_label(language: Language, mode: CcleanerSoftlinkMode) -> &'static str {
    crate::language::text(
        language,
        match mode {
            CcleanerSoftlinkMode::Junction => "softlink_mode_junction",
            CcleanerSoftlinkMode::Symlink => "softlink_mode_symlink",
        },
    )
}

fn softlink_source_kind_label(
    language: Language,
    source_kind: app_core::ccleaner_softlink::CcleanerSoftlinkSourceKind,
) -> &'static str {
    crate::language::text(
        language,
        match source_kind {
            app_core::ccleaner_softlink::CcleanerSoftlinkSourceKind::Directory => {
                "softlink_kind_directory"
            }
            app_core::ccleaner_softlink::CcleanerSoftlinkSourceKind::File => "softlink_kind_file",
        },
    )
}

pub(super) fn localize_softlink_message(language: Language, message: &str) -> String {
    let text = |key| crate::language::text(language, key);
    for (original, key) in [
        (
            "分类自动分析只接受本机普通路径；缺少路径、UNC/远程盘、目录联接或含 .. 的路径不会自动分析。请检查路径，或手动操作。",
            "softlink_auto_analysis_restriction",
        ),
        (
            "自动分析目标在任务启动前已变化或不再是本机普通路径。",
            "softlink_auto_target_changed",
        ),
        ("软链接后台任务异常退出。", "softlink_worker_stopped"),
        (
            "请填写有效的现有源路径和目标目录；页面进入不会猜测迁移位置。",
            "softlink_enter_valid_paths",
        ),
        ("已具备管理员权限", "softlink_permission_admin"),
        (
            "已开启 Windows 开发者模式",
            "softlink_permission_developer_mode",
        ),
        ("需要管理员权限或开启 Windows 开发者模式", "softlink_permission_required"),
        ("无需额外权限", "softlink_permission_not_required"),
        (
            "缓存或日志目录，通常适合迁移",
            "softlink_reason_cache",
        ),
        (
            "开发依赖目录，体积大且可重新下载，适合迁移",
            "softlink_reason_dev_dependencies",
        ),
        (
            "模型目录体积通常较大，迁移收益明显",
            "softlink_reason_models",
        ),
        (
            "游戏目录体积通常很大，迁移后不影响运行",
            "softlink_reason_games",
        ),
        (
            "聊天记录与缓存目录，体积通常持续增长，适合迁移",
            "softlink_reason_chat",
        ),
        (
            "Android 开发相关目录，体积通常较大",
            "softlink_reason_android",
        ),
        (
            "素材或下载目录通常适合作为迁移候选项",
            "softlink_reason_downloads",
        ),
        (
            "容器或虚拟化环境目录，磁盘占用通常很大",
            "softlink_reason_virtualization",
        ),
        (
            "目录体积较大，适合作为迁移候选项",
            "softlink_reason_general",
        ),
        (
            "目标盘剩余空间少于原始估算；断点续迁会逐项检查剩余空间并保留进度。",
            "softlink_warning_resume_space",
        ),
        (
            "源路径与目标位于同一卷，将优先使用快速重命名；失败时按文件逐项迁移。",
            "softlink_warning_same_volume",
        ),
        (
            "源路径位于常用用户目录，请确认目标磁盘和软件访问路径。",
            "softlink_warning_user_directory",
        ),
        (
            "源路径位于系统或程序目录，迁移可能影响软件或系统行为。",
            "softlink_warning_system_directory",
        ),
        ("软链接分析已取消。", "softlink_error_analysis_cancelled"),
        (
            "不能迁移整个卷根目录；请改选具体的普通文件或目录。",
            "softlink_error_volume_root",
        ),
        ("无法计算目标路径。", "softlink_error_target_path"),
        (
            "目标目录必须是普通目录，不能是符号链接或重解析点。",
            "softlink_error_destination_directory",
        ),
        (
            "目标文件没有父目录。",
            "softlink_error_file_target_parent",
        ),
        (
            "源路径已经是符号链接、目录联接或其他重解析点，拒绝重复迁移。",
            "softlink_error_source_reparse",
        ),
        (
            "源路径不是普通文件或目录。",
            "softlink_error_source_type",
        ),
        (
            "源路径不存在，目标内容或迁移断点不匹配，拒绝继续。",
            "softlink_error_resume_mismatch",
        ),
        (
            "源路径不存在，且没有可用的迁移断点记录。",
            "softlink_error_no_resume_record",
        ),
        (
            "扫描范围不能为空或目录不存在。",
            "softlink_error_scan_range",
        ),
        (
            "源路径属于受保护的 Windows 系统或程序目录，已阻止迁移。",
            "softlink_error_protected_source",
        ),
        (
            "目标路径属于受保护的 Windows 系统或程序目录，已阻止迁移。",
            "softlink_error_protected_target",
        ),
        (
            "迁移目标已是链接或重解析点，拒绝覆盖。",
            "softlink_error_target_reparse",
        ),
        (
            "无法解析目标父目录。",
            "softlink_error_target_parent",
        ),
        (
            "计算出的目标路径父目录与所选目标根目录不一致。",
            "softlink_error_target_parent_mismatch",
        ),
        (
            "源路径和目标目录必须是绝对 Windows 路径。",
            "softlink_error_absolute_paths",
        ),
        (
            "无法计算安全的迁移目标路径。",
            "softlink_error_safe_target",
        ),
        (
            "迁移目标与源路径或目标目录不匹配，请重新分析。",
            "softlink_error_target_mismatch",
        ),
        (
            "源路径与目标路径不能相同、互相包含或重叠。",
            "softlink_error_overlapping_paths",
        ),
        (
            "目录联接只支持文件夹，请改用符号链接。",
            "softlink_error_junction_file",
        ),
        (
            "源内容体积统计不完整，已停止迁移。",
            "softlink_error_size_incomplete",
        ),
        (
            "迁移需要勾选风险确认并输入准确确认短语。",
            "softlink_error_move_confirmation",
        ),
        (
            "撤销迁移需要勾选确认并输入准确确认短语。",
            "softlink_error_undo_confirmation",
        ),
        ("历史记录路径无效。", "softlink_error_history_path"),
        ("历史记录数据不完整。", "softlink_error_history_incomplete"),
        (
            "已复核路径和文件身份，复用 5 分钟内的匹配估算。",
            "softlink_progress_reused_estimate",
        ),
        ("正在统计源路径大小…", "softlink_progress_estimating"),
        (
            "缓存估算显示空间不足，正在重新确认剩余目录体积…",
            "softlink_progress_rechecking_space",
        ),
        (
            "正在校验源路径和目标目录…",
            "softlink_progress_validating",
        ),
        (
            "正在复核分析结果与文件身份…",
            "softlink_progress_revalidating",
        ),
        (
            "正在尝试同卷原子重命名；失败时将逐项续迁…",
            "softlink_progress_atomic_move",
        ),
        (
            "正在逐项迁移并保留断点…",
            "softlink_progress_moving_items",
        ),
        ("源文件已移动到目标目录。", "softlink_progress_file_moved"),
        (
            "正在原位置创建目录联接或符号链接…",
            "softlink_progress_creating_link",
        ),
        (
            "链接已创建，正在保存历史…",
            "softlink_progress_saving_history",
        ),
        (
            "正在将目标内容移回原路径；中断后可继续…",
            "softlink_progress_restoring",
        ),
        (
            "已恢复到原路径并移除迁移历史。",
            "softlink_result_restored",
        ),
        (
            "已通过同卷原子重命名迁移目录。",
            "softlink_result_atomic_move",
        ),
        (
            "已完成迁移并创建链接。",
            "softlink_result_migrated",
        ),
        (
            "已取消；源数据保持原状。",
            "softlink_result_cancelled_source_unchanged",
        ),
        (
            "迁移内容已保留在目标目录；已取消创建链接，可重新分析后继续。",
            "softlink_result_cancelled_link_creation",
        ),
        (
            "已取消；已完成部分保留在目标目录，可继续迁移。",
            "softlink_result_cancelled_partial_kept",
        ),
        (
            "目标路径不是普通目录，已停止以避免覆盖。",
            "softlink_error_target_not_directory",
        ),
        (
            "源文件在完整性检查期间发生变化；目标副本保留，源文件未移除。",
            "softlink_error_source_changed_copy_kept",
        ),
        (
            "同卷重命名后文件身份不匹配；文件保留在目标路径。",
            "softlink_error_renamed_file_identity",
        ),
        (
            "迁移已取消；当前文件尚未移动。",
            "softlink_error_cancelled_before_file",
        ),
        (
            "打开的源文件与已扫描文件身份不同，拒绝迁移。",
            "softlink_error_source_identity_changed",
        ),
        (
            "源文件在复制期间发生变化，源文件和半成品均保留。",
            "softlink_error_source_changed_partial_kept",
        ),
        (
            "提交前迁移半成品路径身份发生变化，源文件和半成品均保留。",
            "softlink_error_partial_identity_changed",
        ),
        (
            "提交后的目标身份与已校验半成品不一致；源文件保留。",
            "softlink_error_target_identity_changed",
        ),
        (
            "提交目标后发现源文件发生变化；目标副本保留，源文件未移除。",
            "softlink_error_source_changed_after_commit",
        ),
        (
            "文件一致性检查已取消，源文件未移除。",
            "softlink_error_integrity_cancelled",
        ),
        (
            "链接创建后未能验证其目标；迁移内容仍保留在目标目录。",
            "softlink_error_link_target_unverified",
        ),
        (
            "目标路径已不是重解析链接，拒绝删除。",
            "softlink_error_not_link",
        ),
        (
            "历史记录涉及受保护的 Windows 系统或程序路径，已阻止撤销。",
            "softlink_error_protected_undo",
        ),
    ] {
        if message == original {
            return text(key).to_owned();
        }
    }
    if let Some(mut details) = message
        .strip_prefix("已完成迁移并创建链接。")
        .filter(|v| !v.is_empty())
    {
        let mut localized = text("softlink_result_migrated").to_owned();
        if let Some(rest) = details.strip_prefix("迁移成功，但保存历史失败：") {
            if let Some((error, remaining)) = rest.split_once("；断点仍保留。") {
                localized.push_str(
                    &text("softlink_result_history_save_warning").replace("{error}", error),
                );
                details = remaining;
            }
        }
        if let Some(error) = details
            .strip_prefix("迁移成功，但清理断点记录失败：")
            .and_then(|details| details.strip_suffix("。"))
        {
            localized
                .push_str(&text("softlink_result_journal_clear_warning").replace("{error}", error));
        }
        return localized;
    }
    for (prefix, key) in [
        (
            "目标目录不存在或无法读取：",
            "softlink_detail_destination_unavailable",
        ),
        ("读取源路径失败：", "softlink_detail_source_read_failed"),
        ("检查迁移目标失败：", "softlink_detail_target_check_failed"),
        (
            "读取逻辑磁盘列表失败：",
            "softlink_detail_drive_list_failed",
        ),
        ("打开源文件失败：", "softlink_detail_source_open_failed"),
        (
            "目标副本已确认完整，但移除源文件失败：",
            "softlink_detail_source_remove_failed",
        ),
    ] {
        if let Some(error) = message.strip_prefix(prefix) {
            return text(key).replace("{error}", error);
        }
    }
    if let Some(details) = message.strip_prefix("部分推荐路径无法扫描：") {
        return text("softlink_partial_recommendations").replace("{details}", details);
    }
    if let Some(permission) = message
        .strip_prefix("创建符号链接需要管理员权限或开启 Windows 开发者模式（")
        .and_then(|message| message.strip_suffix("）。"))
    {
        return text("softlink_error_symlink_permission_required").replace(
            "{permission}",
            &localize_softlink_message(language, permission),
        );
    }
    if let Some(count) = message
        .strip_prefix("无法完整统计源目录（")
        .and_then(|message| message.strip_suffix(" 处读取失败），已停止迁移以避免空间预估失真。"))
    {
        return text("softlink_error_source_size_read_errors").replace("{count}", count);
    }
    if let Some(count) = message
        .strip_prefix("无法完整复核源目录（")
        .and_then(|message| message.strip_suffix(" 处读取失败），已停止迁移。"))
    {
        return text("softlink_error_source_recheck_errors").replace("{count}", count);
    }
    if let Some(details) = message.strip_prefix("目标磁盘空间不足：需要 ") {
        if let Some((required, free)) = details
            .split_once(" 字节，仅剩 ")
            .and_then(|(required, rest)| rest.strip_suffix(" 字节。").map(|free| (required, free)))
        {
            return text("softlink_error_insufficient_space")
                .replace("{required}", required)
                .replace("{free}", free);
        }
    }
    if let Some(message) = message.strip_prefix("正在扫描 ") {
        return text("softlink_progress_scanning_root").replace("{path}", message);
    }
    if let Some(message) = message.strip_prefix("正在估算 ") {
        return text("softlink_progress_estimating_path").replace("{path}", message);
    }
    if let Some(count) = message
        .strip_prefix("推荐扫描已取消；已列出 ")
        .and_then(|message| message.strip_suffix(" 项。"))
    {
        return text("softlink_recommendation_cancelled").replace("{count}", count);
    }
    if let Some(count) = message
        .strip_prefix("已找到 ")
        .and_then(|message| message.strip_suffix(" 个推荐目录。"))
    {
        return text("softlink_recommendation_found").replace("{count}", count);
    }
    if message == "未找到合适的推荐目录。" {
        return text("softlink_recommendation_none").to_owned();
    }
    if let Some(counts) = message.strip_prefix("已扫描 ") {
        if let Some((count_text, _)) = counts.split_once(" 个磁盘") {
            if let Some((completed, total)) = count_text.split_once('/') {
                return text("softlink_progress_roots")
                    .replace("{completed}", completed)
                    .replace("{total}", total);
            }
        }
    }
    if let Some(count) = message
        .strip_prefix("已检查 ")
        .and_then(|message| message.strip_suffix(" 个项目"))
    {
        return text("softlink_progress_items_checked").replace("{count}", count);
    }
    if let Some(counts) = message
        .strip_prefix("正在复制文件：")
        .and_then(|message| message.strip_suffix(" 字节"))
    {
        if let Some((copied, total)) = counts.split_once('/') {
            return text("softlink_progress_copy_bytes")
                .replace("{copied}", copied)
                .replace("{total}", total);
        }
    }
    message.to_owned()
}

fn localize_softlink_history_action(language: Language, action: &str) -> String {
    let key = match action {
        "Analyze Softlink Plan" => "softlink_history_action_analyze",
        "Scan Softlink Recommendations" => "softlink_history_action_recommend",
        "Migrate C Cleaner Cache" => "softlink_history_action_migrate",
        "Load Softlink History" => "softlink_history_action_load",
        "Restore C Cleaner Softlink" => "softlink_history_action_undo",
        _ => return action.to_owned(),
    };
    crate::language::text(language, key).to_owned()
}

fn localize_softlink_history_detail(language: Language, detail: &str) -> String {
    let text = |key| crate::language::text(language, key);
    let fields = detail
        .split_whitespace()
        .filter_map(|field| field.split_once('='))
        .collect::<std::collections::HashMap<_, _>>();
    match fields.get("result").copied() {
        Some("ready") => {
            let kind = match fields.get("kind").copied() {
                Some("目录") => softlink_source_kind_label(
                    language,
                    app_core::ccleaner_softlink::CcleanerSoftlinkSourceKind::Directory,
                ),
                Some("文件") => softlink_source_kind_label(
                    language,
                    app_core::ccleaner_softlink::CcleanerSoftlinkSourceKind::File,
                ),
                Some(value) => value,
                None => "",
            };
            text("softlink_history_analysis_ready")
                .replace("{kind}", kind)
                .replace("{bytes}", fields.get("bytes").copied().unwrap_or("0"))
        }
        Some("cancelled") | Some("complete") => {
            let status = if fields.get("result") == Some(&"cancelled") {
                text("softlink_history_status_cancelled")
            } else {
                text("softlink_history_status_complete")
            };
            text("softlink_history_recommendation_result")
                .replace("{status}", status)
                .replace(
                    "{candidates}",
                    fields.get("candidates").copied().unwrap_or("0"),
                )
                .replace("{errors}", fields.get("errors").copied().unwrap_or("0"))
        }
        Some("loaded") => text("softlink_history_loaded")
            .replace("{count}", fields.get("records").copied().unwrap_or("0")),
        Some("worker-disconnected") => text("softlink_history_worker_stopped").to_owned(),
        Some("failed") => text("softlink_history_failed").to_owned(),
        Some(result @ ("succeeded" | "incomplete")) => {
            let localized_result = if result == "succeeded" {
                text("softlink_history_status_complete")
            } else {
                text("softlink_history_status_incomplete")
            };
            let cancelled = if fields.get("cancelled") == Some(&"true") {
                text("softlink_history_status_yes")
            } else {
                text("softlink_history_status_no")
            };
            let Some(mode) = fields.get("mode").copied() else {
                return text("softlink_history_operation_result")
                    .replace("{result}", localized_result)
                    .replace("{cancelled}", cancelled);
            };
            let mode = match mode {
                "目录联接" => text("softlink_mode_junction"),
                "符号链接" => text("softlink_mode_symlink"),
                value => value,
            };
            text("softlink_history_migration_result")
                .replace("{mode}", mode)
                .replace("{result}", localized_result)
                .replace("{cancelled}", cancelled)
        }
        _ => detail.to_owned(),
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
