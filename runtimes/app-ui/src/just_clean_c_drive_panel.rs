use app_core::cleanup_audit::{CleanupAudit, CleanupAuditProvider, CleanupCandidate};
use app_core::cleanup_operation::CleanupExecutor;
use app_core::component_store_cleanup::{
    component_store_cleanup_authorized, run_component_store_cleanup, ComponentStoreCleanupProvider,
    ComponentStoreCommandResult,
};
use app_core::just_clean_c_drive::{
    build_just_clean_c_drive_steps, JustCleanCDriveAction, JustCleanCDriveAuditDomain,
    JustCleanCDriveConfirmation, JustCleanCDriveOperationMode, JustCleanCDriveOptions,
    JustCleanCDriveRunSummary, JustCleanCDriveStep,
};
use app_core::operation_id::OperationId;
use app_core::platform::PlatformInfo;
use app_core::system_audit::{SystemMetrics, SystemMetricsProvider};
use app_core::system_cleanup::{
    run_system_cleanup_action, system_cleanup_authorized, SystemCleanupAction,
    SystemCleanupCommandResult, SystemCleanupProvider, SystemCleanupSnapshot,
};
use eframe::egui::{self, Color32, RichText};
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

const RESULT_HISTORY_LIMIT: usize = 300;

/// Owns the interactive state for the Rust implementation of clean-c-drive.
/// The host app can render this panel without importing or launching the old
/// PowerShell UI or launcher.
pub struct JustCleanCDrivePanel {
    services: WorkerServices,
    dry_run: bool,
    unattended: bool,
    developer_mode: bool,
    active_run: Option<ActiveRun>,
    pending_prompt: Option<String>,
    pending_review: Option<CandidateReview>,
    progress: Option<String>,
    result_lines: Vec<String>,
    last_summary: Option<String>,
    log_path: Option<PathBuf>,
    drive_before: Option<DriveSnapshot>,
    drive_after: Option<DriveSnapshot>,
    error: Option<String>,
}

impl JustCleanCDrivePanel {
    pub fn new(services: &crate::AppServices) -> Self {
        Self {
            services: WorkerServices::from_app(services),
            dry_run: false,
            unattended: false,
            developer_mode: false,
            active_run: None,
            pending_prompt: None,
            pending_review: None,
            progress: None,
            result_lines: Vec::new(),
            last_summary: None,
            log_path: None,
            drive_before: None,
            drive_after: None,
            error: None,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.active_run.is_some()
    }

    pub(crate) fn current_task_progress(&self) -> Option<crate::background_task_center::PanelTaskProgress> {
        self.progress.as_ref().map(|message| {
            crate::background_task_center::PanelTaskProgress::new(
                "分阶段系统清理",
                None,
                None,
                message.clone(),
            )
        })
    }

    pub fn start_safe_preview_on_entry(&mut self) {
        if self.is_busy() {
            return;
        }
        self.dry_run = true;
        self.unattended = false;
        self.developer_mode = false;
        self.start();
    }

    pub fn poll(&mut self, context: &egui::Context) {
        self.poll_worker();
        if self.is_busy() {
            context.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    pub fn render(&mut self, ui: &mut egui::Ui) {
        ui.label("按安全层、系统深度层、应用层和可选开发者专项顺序执行。文件候选进入可还原隔离区；系统命令按步骤单独确认。");
        ui.label("阶段顺序：1 安全层 → 2 系统深度层 → 3 应用缓存 → 4 开发者专项（仅 Dev）。");

        let busy = self.active_run.is_some();
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!busy, |ui| {
                ui.checkbox(&mut self.dry_run, "DryRun（仅扫描预览）");
                ui.checkbox(&mut self.unattended, "Unattended（自动确认）");
                ui.checkbox(&mut self.developer_mode, "Dev（包含开发者专项）");
            });
        });
        if !self.dry_run {
            ui.colored_label(
                Color32::from_rgb(180, 83, 9),
                "执行模式会运行系统维护命令；Windows.old 删除不可撤销。文件候选会先列出，再由你选择并移入隔离区。",
            );
        }

        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !busy,
                    egui::Button::new(if self.dry_run {
                        "开始预览"
                    } else {
                        "开始清理"
                    }),
                )
                .clicked()
            {
                self.start();
            }
            if busy && ui.button("请求取消").clicked() {
                if let Some(active) = &self.active_run {
                    active.cancel_requested.store(true, Ordering::Release);
                    let _ = active.command_sender.send(WorkerCommand::Cancel);
                }
                self.pending_prompt = None;
                self.pending_review = None;
            }
        });

        self.render_drive_status(ui);
        self.render_prompt(ui);
        self.render_candidate_review(ui);

        if let Some(error) = &self.error {
            ui.colored_label(crate::material::error(), error);
        }
        if let Some(summary) = &self.last_summary {
            ui.separator();
            ui.strong(summary);
        }
        if let Some(path) = &self.log_path {
            ui.label(format!("本地日志：{}", path.display()));
        }
        self.render_result_history(ui);
    }

    fn start(&mut self) {
        let options = JustCleanCDriveOptions {
            dry_run: self.dry_run,
            unattended: self.unattended,
            developer_mode: self.developer_mode,
        };
        let (event_sender, event_receiver) = mpsc::channel();
        let (command_sender, command_receiver) = mpsc::channel();
        let cancel_requested = Arc::new(AtomicBool::new(false));
        let worker_cancel_requested = Arc::clone(&cancel_requested);
        let worker_services = self.services.clone();

        self.error = None;
        self.last_summary = None;
        self.log_path = None;
        self.drive_before = None;
        self.drive_after = None;
        self.result_lines.clear();
        self.pending_prompt = None;
        self.pending_review = None;
        self.active_run = Some(ActiveRun {
            event_receiver,
            command_sender,
            cancel_requested,
        });
        self.progress = None;

        let _ = thread::spawn(move || {
            run_cleanup_profile(
                options,
                worker_services,
                event_sender,
                command_receiver,
                worker_cancel_requested,
            );
        });
    }

    fn poll_worker(&mut self) {
        let Some(active) = &self.active_run else {
            return;
        };
        let events = active.event_receiver.try_iter().collect::<Vec<_>>();
        let mut finished = false;
        for event in events {
            match event {
                WorkerEvent::Progress(message) => self.progress = Some(message),
                WorkerEvent::DriveBefore(snapshot) => self.drive_before = Some(snapshot),
                WorkerEvent::DriveAfter(snapshot) => self.drive_after = Some(snapshot),
                WorkerEvent::Prompt(prompt) => {
                    self.pending_prompt = Some(prompt);
                    self.pending_review = None;
                }
                WorkerEvent::CandidateReview { label, candidates } => {
                    self.pending_prompt = None;
                    self.pending_review = Some(CandidateReview {
                        label,
                        selected: vec![false; candidates.len()],
                        candidates,
                    });
                }
                WorkerEvent::Error(message) => {
                    self.error = Some(message.clone());
                    self.push_result(format!("[失败] {message}"));
                }
                WorkerEvent::Finished {
                    summary,
                    log_path,
                    cancelled: _,
                } => {
                    self.last_summary = Some(summary);
                    self.log_path = log_path;
                    self.pending_prompt = None;
                    self.pending_review = None;
                    self.progress = None;
                    finished = true;
                }
            }
        }
        if finished {
            self.active_run = None;
        }
    }

    fn render_drive_status(&self, ui: &mut egui::Ui) {
        if let Some(before) = &self.drive_before {
            ui.group(|ui| {
                ui.strong(format!("系统盘 {}", before.root));
                ui.label(format!(
                    "清理前：总容量 {} · 已用 {} · 剩余 {} · 使用率 {:.1}%",
                    format_bytes(before.total_bytes),
                    format_bytes(before.total_bytes.saturating_sub(before.available_bytes)),
                    format_bytes(before.available_bytes),
                    use_percent(before.total_bytes, before.available_bytes)
                ));
                if let Some(after) = &self.drive_after {
                    let change =
                        i128::from(after.available_bytes) - i128::from(before.available_bytes);
                    ui.label(format!(
                        "清理后剩余 {} · 实际变化 {change:+}",
                        format_bytes(after.available_bytes)
                    ));
                }
            });
        }
    }

    fn render_prompt(&mut self, ui: &mut egui::Ui) {
        let Some(prompt) = self.pending_prompt.clone() else {
            return;
        };
        ui.group(|ui| {
            ui.heading("确认操作");
            ui.label(&prompt);
            ui.label(RichText::new("默认选择：拒绝（相当于旧脚本的 [y/N]）").weak());
            ui.horizontal(|ui| {
                if ui.button("否，跳过").clicked()
                    || ui.input(|input| input.key_pressed(egui::Key::Escape))
                {
                    self.answer_prompt(false);
                }
                if ui.button("是，继续").clicked() {
                    self.answer_prompt(true);
                }
            });
        });
    }

    fn render_candidate_review(&mut self, ui: &mut egui::Ui) {
        let mut response = None;
        let dry_run = self.dry_run;
        if let Some(review) = &mut self.pending_review {
            let count = review.candidates.len();
            let estimated_bytes = review.candidates.iter().fold(0_u64, |sum, candidate| {
                sum.saturating_add(candidate.byte_count)
            });
            ui.group(|ui| {
                ui.heading(format!("{}：候选复核", review.label));
                ui.label(format!(
                    "发现 {count} 项，估算 {}。候选默认不选中。",
                    format_bytes(estimated_bytes)
                ));
                ui.horizontal(|ui| {
                    if ui.small_button("全选候选").clicked() {
                        review.selected.fill(true);
                    }
                    if ui.small_button("清空选择").clicked() {
                        review.selected.fill(false);
                    }
                });
                egui::ScrollArea::vertical().max_height(280.0).show_rows(
                    ui,
                    24.0,
                    review.candidates.len(),
                    |ui, visible_rows| {
                        for index in visible_rows {
                            let candidate = &review.candidates[index];
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut review.selected[index], "");
                                ui.label(format!(
                                    "{} · {} · {}",
                                    candidate.path,
                                    candidate.category,
                                    format_bytes(candidate.byte_count)
                                ));
                            });
                        }
                    },
                );
                let selected_count = review.selected.iter().filter(|selected| **selected).count();
                let selected_bytes = review
                    .candidates
                    .iter()
                    .zip(&review.selected)
                    .filter(|(_, selected)| **selected)
                    .fold(0_u64, |sum, (candidate, _)| {
                        sum.saturating_add(candidate.byte_count)
                    });
                ui.label(format!(
                    "已选择 {selected_count} 项 · {}",
                    format_bytes(selected_bytes)
                ));
                ui.horizontal(|ui| {
                    if ui.button("跳过本步").clicked()
                        || ui.input(|input| input.key_pressed(egui::Key::Escape))
                    {
                        response = Some(Vec::new());
                    }
                    let apply_label = if dry_run {
                        "预览已选项"
                    } else {
                        "确认移入可还原隔离区"
                    };
                    if ui
                        .add_enabled(selected_count > 0, egui::Button::new(apply_label))
                        .clicked()
                    {
                        response = Some(
                            review
                                .selected
                                .iter()
                                .enumerate()
                                .filter_map(|(index, selected)| selected.then_some(index))
                                .collect(),
                        );
                    }
                });
            });
        }
        if let Some(selected) = response {
            self.answer_candidate_review(selected);
        }
    }

    fn render_result_history(&self, ui: &mut egui::Ui) {
        ui.separator();
        ui.strong("逐项结果");
        if self.result_lines.is_empty() {
            ui.label("开始后会在此显示扫描进度、隔离结果和部分失败。");
            return;
        }
        egui::ScrollArea::vertical()
            .max_height(240.0)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                for line in &self.result_lines {
                    ui.label(line);
                }
            });
    }

    fn answer_prompt(&mut self, confirmed: bool) {
        if let Some(active) = &self.active_run {
            let _ = active
                .command_sender
                .send(WorkerCommand::Confirm(confirmed));
        }
        self.pending_prompt = None;
    }

    fn answer_candidate_review(&mut self, selected: Vec<usize>) {
        if let Some(active) = &self.active_run {
            let _ = active
                .command_sender
                .send(WorkerCommand::ApplySelection(selected));
        }
        self.pending_review = None;
    }

    fn push_result(&mut self, line: String) {
        self.result_lines.push(line);
        if self.result_lines.len() > RESULT_HISTORY_LIMIT {
            let excess = self.result_lines.len() - RESULT_HISTORY_LIMIT;
            self.result_lines.drain(0..excess);
        }
    }
}

struct ActiveRun {
    event_receiver: mpsc::Receiver<WorkerEvent>,
    command_sender: mpsc::Sender<WorkerCommand>,
    cancel_requested: Arc<AtomicBool>,
}

struct CandidateReview {
    label: String,
    candidates: Vec<CleanupCandidate>,
    selected: Vec<bool>,
}

#[derive(Clone)]
struct WorkerServices {
    platform: Arc<dyn PlatformInfo>,
    metrics: Arc<dyn SystemMetricsProvider>,
    stage1: Arc<dyn CleanupAuditProvider>,
    stage1_extras: Arc<dyn CleanupAuditProvider>,
    stage2_update_cache: Arc<dyn CleanupAuditProvider>,
    stage3: Arc<dyn CleanupAuditProvider>,
    stage4: Arc<dyn CleanupAuditProvider>,
    cleanup_executor: Arc<dyn CleanupExecutor>,
    component_store: Arc<dyn ComponentStoreCleanupProvider>,
    system_cleanup: Arc<dyn SystemCleanupProvider>,
}

impl WorkerServices {
    fn from_app(services: &crate::AppServices) -> Self {
        Self {
            platform: Arc::clone(&services.platform),
            metrics: Arc::clone(&services.metrics_provider),
            stage1: Arc::clone(&services.just_clean_stage1_provider),
            stage1_extras: Arc::clone(&services.just_clean_stage1_extras_provider),
            stage2_update_cache: Arc::clone(&services.just_clean_stage2_update_cache_provider),
            stage3: Arc::clone(&services.just_clean_stage3_provider),
            stage4: Arc::clone(&services.just_clean_stage4_provider),
            cleanup_executor: Arc::clone(&services.cleanup_executor),
            component_store: Arc::clone(&services.component_store_cleanup_provider),
            system_cleanup: Arc::clone(&services.system_cleanup_provider),
        }
    }
}

enum WorkerEvent {
    Progress(String),
    DriveBefore(DriveSnapshot),
    DriveAfter(DriveSnapshot),
    Prompt(String),
    CandidateReview {
        label: String,
        candidates: Vec<CleanupCandidate>,
    },
    Error(String),
    Finished {
        summary: String,
        log_path: Option<PathBuf>,
        cancelled: bool,
    },
}

enum WorkerCommand {
    Confirm(bool),
    ApplySelection(Vec<usize>),
    Cancel,
}

#[derive(Clone, Debug)]
struct DriveSnapshot {
    root: String,
    total_bytes: u64,
    available_bytes: u64,
}

impl From<&SystemMetrics> for DriveSnapshot {
    fn from(metrics: &SystemMetrics) -> Self {
        Self {
            root: metrics.system_drive.root.clone(),
            total_bytes: metrics.system_drive.total_bytes,
            available_bytes: metrics.system_drive.available_bytes,
        }
    }
}

fn run_cleanup_profile(
    options: JustCleanCDriveOptions,
    services: WorkerServices,
    event_sender: mpsc::Sender<WorkerEvent>,
    command_receiver: mpsc::Receiver<WorkerCommand>,
    cancel_requested: Arc<AtomicBool>,
) {
    let mut log = LocalRunLog::new();
    report(
        &event_sender,
        &mut log,
        format!("C 盘清理模式：{}。", options.mode_label()),
    );
    if let Some(path) = log.path().cloned() {
        report(
            &event_sender,
            &mut log,
            format!("本地日志：{}", path.display()),
        );
    } else {
        report(
            &event_sender,
            &mut log,
            "本地日志文件不可用，结果仍会显示在面板中。".to_owned(),
        );
    }

    let mut summary = JustCleanCDriveRunSummary {
        preview: options.dry_run,
        ..JustCleanCDriveRunSummary::default()
    };
    let mut cancelled = false;
    let mut startup_failed = false;
    let mut drive_before = None::<DriveSnapshot>;

    let startup_result = (|| -> Result<(), String> {
        let metrics = services
            .metrics
            .collect()
            .map_err(|error| error.to_string())?;
        let drive = DriveSnapshot::from(&metrics);
        report(
            &event_sender,
            &mut log,
            format!(
                "系统盘 {}：总容量 {} 字节，已用 {} 字节，剩余 {} 字节。",
                drive.root,
                drive.total_bytes,
                drive.total_bytes.saturating_sub(drive.available_bytes),
                drive.available_bytes
            ),
        );
        let _ = event_sender.send(WorkerEvent::DriveBefore(drive.clone()));
        drive_before = Some(drive);
        if options.operation_mode() == JustCleanCDriveOperationMode::Execute {
            let platform = services
                .platform
                .snapshot()
                .map_err(|error| error.to_string())?;
            if !platform.elevated {
                return Err("执行清理需要管理员权限；请从管理员会话启动。".to_owned());
            }
        }
        Ok(())
    })();
    if let Err(error) = startup_result {
        summary.failed_count += 1;
        startup_failed = true;
        report(&event_sender, &mut log, format!("启动检查失败：{error}"));
        let _ = event_sender.send(WorkerEvent::Error(error));
    }

    let mut stage4_audit = None::<CleanupAudit>;
    let mut pending_orphan_candidates = Vec::<CleanupCandidate>::new();
    if !startup_failed && !is_cancelled(&cancel_requested) {
        let steps = build_just_clean_c_drive_steps(options);
        for phase in options.phases() {
            if is_cancelled(&cancel_requested) {
                cancelled = true;
                break;
            }
            match ask(
                &options,
                phase.prompt(),
                &event_sender,
                &command_receiver,
                &cancel_requested,
                &mut log,
            ) {
                PromptOutcome::Cancelled => {
                    cancelled = true;
                    break;
                }
                PromptOutcome::Rejected => {
                    summary.skipped_phase_count += 1;
                    report(
                        &event_sender,
                        &mut log,
                        format!("阶段 {} 已跳过。", phase.number()),
                    );
                    continue;
                }
                PromptOutcome::Confirmed => {}
            }
            summary.phase_count += 1;
            report(
                &event_sender,
                &mut log,
                format!("开始阶段 {}：{}。", phase.number(), phase.label()),
            );
            for step in steps.iter().filter(|step| step.phase == phase) {
                if is_cancelled(&cancel_requested) {
                    cancelled = true;
                    break;
                }
                let result = {
                    let mut context = RunContext {
                        options,
                        services: &services,
                        event_sender: &event_sender,
                        command_receiver: &command_receiver,
                        cancel_requested: &cancel_requested,
                        stage4_audit: &mut stage4_audit,
                        pending_orphan_candidates: &mut pending_orphan_candidates,
                        summary: &mut summary,
                        log: &mut log,
                    };
                    run_step(*step, &mut context)
                };
                match result {
                    StepOutcome::Continue => {}
                    StepOutcome::Cancelled => {
                        cancelled = true;
                        break;
                    }
                    StepOutcome::Failed(error) => {
                        summary.failed_count += 1;
                        report(&event_sender, &mut log, format!("步骤失败：{error}"));
                    }
                }
            }
            if cancelled {
                break;
            }
        }
    } else if is_cancelled(&cancel_requested) {
        cancelled = true;
    }

    if let Ok(metrics) = services.metrics.collect() {
        let after = DriveSnapshot::from(&metrics);
        if let Some(before) = &drive_before {
            let change = i128::from(after.available_bytes) - i128::from(before.available_bytes);
            report(
                &event_sender,
                &mut log,
                format!(
                    "磁盘空间对比：清理前剩余 {} 字节，清理后剩余 {} 字节，实际变化 {change:+} 字节。",
                    before.available_bytes, after.available_bytes
                ),
            );
        }
        let _ = event_sender.send(WorkerEvent::DriveAfter(after.clone()));
    } else if !cancelled && !startup_failed {
        summary.failed_count += 1;
        report(
            &event_sender,
            &mut log,
            "清理后磁盘状态复核失败。".to_owned(),
        );
    }
    let final_summary = if startup_failed {
        format!("清理未启动：预检失败；失败 {} 项。", summary.failed_count)
    } else if cancelled {
        format!(
            "流程已取消；已处理 {} 项、失败 {} 项；已隔离 {}。",
            summary.succeeded_count,
            summary.failed_count,
            format_bytes(summary.quarantined_bytes)
        )
    } else if summary.failed_count > 0 && summary.succeeded_count > 0 {
        format!(
            "清理部分完成；阶段 {} 个、跳过 {} 个；候选 {} 项，估算 {}；成功 {} 项，失败 {} 项，移入隔离 {}。",
            summary.phase_count,
            summary.skipped_phase_count,
            summary.candidate_count,
            format_bytes(summary.estimated_bytes),
            summary.succeeded_count,
            summary.failed_count,
            format_bytes(summary.quarantined_bytes)
        )
    } else if summary.failed_count > 0 {
        format!("清理未能完成；失败 {} 项。", summary.failed_count)
    } else if summary.phase_count == 0 {
        format!(
            "未执行清理阶段；跳过 {} 个阶段。",
            summary.skipped_phase_count
        )
    } else {
        summary.status_line()
    };
    report(&event_sender, &mut log, final_summary.clone());
    let _ = event_sender.send(WorkerEvent::Finished {
        summary: final_summary,
        log_path: log.path().cloned(),
        cancelled,
    });
}

enum PromptOutcome {
    Confirmed,
    Rejected,
    Cancelled,
}

enum StepOutcome {
    Continue,
    Cancelled,
    Failed(String),
}

struct RunContext<'a> {
    options: JustCleanCDriveOptions,
    services: &'a WorkerServices,
    event_sender: &'a mpsc::Sender<WorkerEvent>,
    command_receiver: &'a mpsc::Receiver<WorkerCommand>,
    cancel_requested: &'a AtomicBool,
    stage4_audit: &'a mut Option<CleanupAudit>,
    pending_orphan_candidates: &'a mut Vec<CleanupCandidate>,
    summary: &'a mut JustCleanCDriveRunSummary,
    log: &'a mut LocalRunLog,
}

fn run_step(step: JustCleanCDriveStep, context: &mut RunContext<'_>) -> StepOutcome {
    let dynamic_system_confirmation = matches!(
        step.action,
        JustCleanCDriveAction::DeleteOldestShadowCopy
            | JustCleanCDriveAction::DisableHibernation
            | JustCleanCDriveAction::DeleteWindowsOld
    );
    let confirmation_is_handled_by_candidate_review = matches!(
        step.action,
        JustCleanCDriveAction::CleanupFiles(JustCleanCDriveAuditDomain::EspIdfOldToolchains)
            | JustCleanCDriveAction::QuarantineScannedFiles(_)
    );
    if let Some(confirmation) = step
        .confirmation
        .filter(|_| !dynamic_system_confirmation && !confirmation_is_handled_by_candidate_review)
    {
        let prompt = confirmation.prompt().to_owned();
        match ask(
            &context.options,
            &prompt,
            context.event_sender,
            context.command_receiver,
            context.cancel_requested,
            context.log,
        ) {
            PromptOutcome::Confirmed => {}
            PromptOutcome::Rejected => {
                report(
                    context.event_sender,
                    context.log,
                    format!("[保留] {}。", action_label(step.action)),
                );
                return StepOutcome::Continue;
            }
            PromptOutcome::Cancelled => return StepOutcome::Cancelled,
        }
    }

    let result = match step.action {
        JustCleanCDriveAction::CleanupFiles(domain) => run_file_cleanup(domain, context),
        JustCleanCDriveAction::ScanFiles(domain) => {
            let candidates = match scan_domain(
                domain,
                context.services,
                context.summary,
                context.event_sender,
                context.log,
                context.stage4_audit,
            ) {
                Ok(candidates) => candidates,
                Err(error) => return StepOutcome::Failed(error),
            };
            for candidate in &candidates {
                report(
                    context.event_sender,
                    context.log,
                    format!(
                        "孤儿 node_modules 候选：{} · {}。",
                        candidate.path,
                        format_bytes(candidate.byte_count)
                    ),
                );
            }
            *context.pending_orphan_candidates = candidates;
            return StepOutcome::Continue;
        }
        JustCleanCDriveAction::QuarantineScannedFiles(domain) => {
            let candidates = std::mem::take(context.pending_orphan_candidates);
            if candidates.is_empty() {
                report(
                    context.event_sender,
                    context.log,
                    "未发现孤儿 node_modules；无需处置。".to_owned(),
                );
                return StepOutcome::Continue;
            }
            review_candidates(domain_label(domain).to_owned(), candidates, context)
        }
        JustCleanCDriveAction::EmptyRecycleBin => {
            if context.options.dry_run {
                report(
                    context.event_sender,
                    context.log,
                    "[预览] 将清空 Windows 回收站。".to_owned(),
                );
                return StepOutcome::Continue;
            }
            let result = context.services.cleanup_executor.quarantine(
                &[],
                &OperationId::new().to_string(),
                true,
            );
            match result {
                Ok(result) => {
                    if result.recycle_bin_status.starts_with("Failed:") {
                        context.summary.failed_count += 1;
                    } else {
                        context.summary.succeeded_count += 1;
                    }
                    report(
                        context.event_sender,
                        context.log,
                        format!("回收站：{}。", result.recycle_bin_status),
                    );
                    StepOutcome::Continue
                }
                Err(error) => StepOutcome::Failed(error.to_string()),
            }
        }
        JustCleanCDriveAction::RunComponentStoreCleanup => run_component_store(
            context.options,
            context.services,
            context.event_sender,
            context.summary,
            context.log,
        ),
        action @ (JustCleanCDriveAction::RunCleanMgr
        | JustCleanCDriveAction::DeleteOldestShadowCopy
        | JustCleanCDriveAction::DisableHibernation
        | JustCleanCDriveAction::DeleteWindowsOld) => {
            let Some(system_action) = action.system_cleanup_action() else {
                return StepOutcome::Failed("系统清理操作映射缺失。".to_owned());
            };
            run_system_action(system_action, step.confirmation, context)
        }
    };
    result
}

fn run_file_cleanup(
    domain: JustCleanCDriveAuditDomain,
    context: &mut RunContext<'_>,
) -> StepOutcome {
    let candidates = match scan_domain(
        domain,
        context.services,
        context.summary,
        context.event_sender,
        context.log,
        context.stage4_audit,
    ) {
        Ok(candidates) => candidates,
        Err(error) => return StepOutcome::Failed(error),
    };
    if candidates.is_empty() {
        report(
            context.event_sender,
            context.log,
            "未发现符合条件的清理候选。".to_owned(),
        );
        return StepOutcome::Continue;
    }
    review_candidates(domain_label(domain).to_owned(), candidates, context)
}

fn scan_domain(
    domain: JustCleanCDriveAuditDomain,
    services: &WorkerServices,
    summary: &mut JustCleanCDriveRunSummary,
    event_sender: &mpsc::Sender<WorkerEvent>,
    log: &mut LocalRunLog,
    stage4_audit: &mut Option<CleanupAudit>,
) -> Result<Vec<CleanupCandidate>, String> {
    let root = services
        .metrics
        .collect()
        .map_err(|error| format!("读取系统盘失败：{error}"))?
        .system_drive
        .root;
    let is_stage4 = matches!(
        domain,
        JustCleanCDriveAuditDomain::EspIdfDownloads
            | JustCleanCDriveAuditDomain::EspIdfOldToolchains
            | JustCleanCDriveAuditDomain::PythonBytecode
            | JustCleanCDriveAuditDomain::CargoRegistry
            | JustCleanCDriveAuditDomain::MavenRepository
            | JustCleanCDriveAuditDomain::GradleCaches
            | JustCleanCDriveAuditDomain::OrphanNodeModules
    );
    let audit = if is_stage4 {
        if stage4_audit.is_none() {
            *stage4_audit = Some(services.stage4.collect(&root));
        }
        std::borrow::Cow::Borrowed(
            stage4_audit
                .as_ref()
                .ok_or_else(|| "开发者专项扫描未返回结果。".to_owned())?,
        )
    } else {
        let audit = match domain {
            JustCleanCDriveAuditDomain::Stage1Caches => services.stage1.collect(&root),
            JustCleanCDriveAuditDomain::CrashDumps | JustCleanCDriveAuditDomain::IisLogs => {
                services.stage1_extras.collect(&root)
            }
            JustCleanCDriveAuditDomain::WindowsUpdateCache => {
                services.stage2_update_cache.collect(&root)
            }
            JustCleanCDriveAuditDomain::Stage3Applications => services.stage3.collect(&root),
            _ => return Err("清理扫描类别映射缺失。".to_owned()),
        };
        std::borrow::Cow::Owned(audit)
    };
    if let Some(error) = &audit.configuration_error {
        return Err(error.clone());
    }
    if !audit.scan_errors.is_empty() {
        summary.failed_count = summary.failed_count.saturating_add(audit.scan_errors.len());
        for error in &audit.scan_errors {
            report(event_sender, log, format!("扫描受限：{error}"));
        }
    }
    let candidates = audit
        .candidates
        .iter()
        .filter(|candidate| domain.matches_category(&candidate.category))
        .cloned()
        .collect::<Vec<_>>();
    let bytes = candidates.iter().fold(0_u64, |sum, candidate| {
        sum.saturating_add(candidate.byte_count)
    });
    summary.candidate_count = summary.candidate_count.saturating_add(candidates.len());
    summary.estimated_bytes = summary.estimated_bytes.saturating_add(bytes);
    report(
        event_sender,
        log,
        format!(
            "扫描完成：{} 个候选，估算 {}。",
            candidates.len(),
            format_bytes(bytes)
        ),
    );
    Ok(candidates)
}

fn review_candidates(
    label: String,
    candidates: Vec<CleanupCandidate>,
    context: &mut RunContext<'_>,
) -> StepOutcome {
    if context.options.unattended {
        report(
            context.event_sender,
            context.log,
            format!("[无人值守，自动选择] {} 个候选。", candidates.len()),
        );
        if context.options.dry_run {
            for candidate in &candidates {
                report(
                    context.event_sender,
                    context.log,
                    format!(
                        "[预览] {} · {}。",
                        candidate.path,
                        format_bytes(candidate.byte_count)
                    ),
                );
            }
            return StepOutcome::Continue;
        }
        return quarantine_candidates(
            &candidates,
            label,
            context.services,
            context.event_sender,
            context.summary,
            context.log,
        );
    }

    let _ = context.event_sender.send(WorkerEvent::CandidateReview {
        label: label.clone(),
        candidates: candidates.clone(),
    });
    let selected_indices =
        match wait_for_selection(context.command_receiver, context.cancel_requested) {
            Some(selected) => selected,
            None => return StepOutcome::Cancelled,
        };
    let selected = selected_indices
        .into_iter()
        .filter_map(|index| candidates.get(index).cloned())
        .collect::<Vec<_>>();
    if selected.is_empty() {
        report(
            context.event_sender,
            context.log,
            format!("[保留] {label} 候选。"),
        );
        return StepOutcome::Continue;
    }
    if context.options.dry_run {
        for candidate in selected {
            report(
                context.event_sender,
                context.log,
                format!(
                    "[预览] {} · {}。",
                    candidate.path,
                    format_bytes(candidate.byte_count)
                ),
            );
        }
        return StepOutcome::Continue;
    }
    quarantine_candidates(
        &selected,
        label,
        context.services,
        context.event_sender,
        context.summary,
        context.log,
    )
}

fn quarantine_candidates(
    candidates: &[CleanupCandidate],
    label: String,
    services: &WorkerServices,
    event_sender: &mpsc::Sender<WorkerEvent>,
    summary: &mut JustCleanCDriveRunSummary,
    log: &mut LocalRunLog,
) -> StepOutcome {
    let result =
        services
            .cleanup_executor
            .quarantine(candidates, &OperationId::new().to_string(), false);
    match result {
        Ok(result) => {
            let failed = result
                .files
                .iter()
                .filter(|file| file.quarantine_path.is_none())
                .count();
            let succeeded = result.files.len().saturating_sub(failed);
            summary.succeeded_count = summary.succeeded_count.saturating_add(succeeded);
            summary.failed_count = summary.failed_count.saturating_add(failed);
            summary.quarantined_bytes = summary
                .quarantined_bytes
                .saturating_add(result.moved_byte_count);
            for file in &result.files {
                report(
                    event_sender,
                    log,
                    format!(
                        "{} [{}] · {} · {} · {}",
                        if file.quarantine_path.is_some() {
                            "已隔离"
                        } else {
                            "失败"
                        },
                        label,
                        file.source_path,
                        format_bytes(file.byte_count),
                        file.message
                    ),
                );
            }
            report(
                event_sender,
                log,
                format!(
                    "隔离结果：成功 {succeeded} 项，失败 {failed} 项；清单 {}。",
                    result.manifest_path
                ),
            );
            StepOutcome::Continue
        }
        Err(error) => StepOutcome::Failed(error.to_string()),
    }
}

fn run_component_store(
    options: JustCleanCDriveOptions,
    services: &WorkerServices,
    event_sender: &mpsc::Sender<WorkerEvent>,
    summary: &mut JustCleanCDriveRunSummary,
    log: &mut LocalRunLog,
) -> StepOutcome {
    if options.dry_run {
        return match services.component_store.analyze() {
            Ok(analysis) => {
                log_component_result("DISM 组件存储分析", &analysis, event_sender, log);
                if analysis.succeeded() {
                    report(
                        event_sender,
                        log,
                        "[预览] 未启动 DISM 组件存储清理。".to_owned(),
                    );
                    StepOutcome::Continue
                } else {
                    StepOutcome::Failed("DISM 组件存储分析失败；未执行清理。".to_owned())
                }
            }
            Err(error) => StepOutcome::Failed(error.to_string()),
        };
    }
    match run_component_store_cleanup(services.component_store.as_ref()) {
        Ok(result) => {
            report(event_sender, log, result.summary.clone());
            log_component_result("DISM 分析", &result.analysis, event_sender, log);
            log_component_result("DISM 清理", &result.cleanup, event_sender, log);
            if component_store_cleanup_authorized(
                Some(&result.analysis),
                true,
                "CLEAN-DISM-COMPONENTS",
            ) && result.cleanup.succeeded()
            {
                summary.succeeded_count += 1;
                StepOutcome::Continue
            } else {
                StepOutcome::Failed("DISM 清理未成功；请检查逐项输出。".to_owned())
            }
        }
        Err(error) => StepOutcome::Failed(error.to_string()),
    }
}

fn run_system_action(
    action: SystemCleanupAction,
    confirmation: Option<JustCleanCDriveConfirmation>,
    context: &mut RunContext<'_>,
) -> StepOutcome {
    if context.options.dry_run && action == SystemCleanupAction::RunCleanMgr {
        report(
            context.event_sender,
            context.log,
            "[预览] 将运行 cleanmgr /sagerun:99。".to_owned(),
        );
        return StepOutcome::Continue;
    }
    let snapshot = match context.services.system_cleanup.inspect_for_action(action) {
        Ok(snapshot) => snapshot,
        Err(error) => return StepOutcome::Failed(error.to_string()),
    };
    if !system_action_available(&snapshot, action) {
        if action == SystemCleanupAction::DeleteWindowsOld
            && snapshot.windows_old_scan_error.is_some()
        {
            return StepOutcome::Failed("Windows.old 扫描不完整，已拒绝删除。".to_owned());
        }
        report(
            context.event_sender,
            context.log,
            format!("{} 不适用，已跳过。", system_action_label(action)),
        );
        return StepOutcome::Continue;
    }
    if let Some(confirmation) = confirmation {
        let prompt = dynamic_system_prompt(confirmation, &snapshot);
        match ask(
            &context.options,
            &prompt,
            context.event_sender,
            context.command_receiver,
            context.cancel_requested,
            context.log,
        ) {
            PromptOutcome::Confirmed => {}
            PromptOutcome::Rejected => {
                report(
                    context.event_sender,
                    context.log,
                    format!("[保留] {}。", system_action_label(action)),
                );
                return StepOutcome::Continue;
            }
            PromptOutcome::Cancelled => return StepOutcome::Cancelled,
        }
    }
    if context.options.dry_run {
        report(
            context.event_sender,
            context.log,
            format!("[预览] 将执行 {}。", system_action_label(action)),
        );
        return StepOutcome::Continue;
    }
    if !system_cleanup_authorized(Some(&snapshot), action, true, action.confirmation_phrase()) {
        return StepOutcome::Failed("系统清理确认无效；未执行操作。".to_owned());
    }
    match run_system_cleanup_action(context.services.system_cleanup.as_ref(), action) {
        Ok(result) => {
            log_system_result(
                system_action_label(action),
                &result,
                context.event_sender,
                context.log,
            );
            if result.succeeded() {
                context.summary.succeeded_count += 1;
                StepOutcome::Continue
            } else {
                StepOutcome::Failed(format!("{}未成功。", system_action_label(action)))
            }
        }
        Err(error) => StepOutcome::Failed(error.to_string()),
    }
}

fn ask(
    options: &JustCleanCDriveOptions,
    prompt: &str,
    event_sender: &mpsc::Sender<WorkerEvent>,
    command_receiver: &mpsc::Receiver<WorkerCommand>,
    cancel_requested: &AtomicBool,
    log: &mut LocalRunLog,
) -> PromptOutcome {
    if options.unattended {
        report(event_sender, log, format!("[无人值守，自动确认] {prompt}"));
        return PromptOutcome::Confirmed;
    }
    if is_cancelled(cancel_requested) {
        return PromptOutcome::Cancelled;
    }
    let _ = event_sender.send(WorkerEvent::Prompt(prompt.to_owned()));
    loop {
        if is_cancelled(cancel_requested) {
            return PromptOutcome::Cancelled;
        }
        match command_receiver.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(WorkerCommand::Confirm(true)) => {
                report(event_sender, log, format!("确认：{prompt}"));
                return PromptOutcome::Confirmed;
            }
            Ok(WorkerCommand::Confirm(false)) => {
                report(event_sender, log, format!("拒绝（默认）：{prompt}"));
                return PromptOutcome::Rejected;
            }
            Ok(WorkerCommand::Cancel) => return PromptOutcome::Cancelled,
            Ok(WorkerCommand::ApplySelection(_)) => continue,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return PromptOutcome::Cancelled,
        }
    }
}

fn wait_for_selection(
    command_receiver: &mpsc::Receiver<WorkerCommand>,
    cancel_requested: &AtomicBool,
) -> Option<Vec<usize>> {
    loop {
        if is_cancelled(cancel_requested) {
            return None;
        }
        match command_receiver.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(WorkerCommand::ApplySelection(selected)) => return Some(selected),
            Ok(WorkerCommand::Cancel) => return None,
            Ok(WorkerCommand::Confirm(_)) => continue,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return None,
        }
    }
}

fn system_action_available(snapshot: &SystemCleanupSnapshot, action: SystemCleanupAction) -> bool {
    match action {
        SystemCleanupAction::DeleteOldestShadowCopy => {
            snapshot.shadow_copy_count.is_some_and(|count| count > 1)
        }
        SystemCleanupAction::DisableHibernation => snapshot.hibernation_file_bytes.is_some(),
        SystemCleanupAction::DeleteWindowsOld => {
            snapshot.windows_old_bytes.is_some() && snapshot.windows_old_scan_error.is_none()
        }
        SystemCleanupAction::RunCleanMgr => snapshot.cleanmgr_available,
    }
}

fn dynamic_system_prompt(
    confirmation: JustCleanCDriveConfirmation,
    snapshot: &SystemCleanupSnapshot,
) -> String {
    match confirmation {
        JustCleanCDriveConfirmation::ShadowCopies => format!(
            "删除除最新 1 个外的旧还原点（检测到 {} 个）",
            snapshot.shadow_copy_count.unwrap_or_default()
        ),
        JustCleanCDriveConfirmation::Hibernation => format!(
            "{}（约 {}）",
            confirmation.prompt(),
            format_bytes(snapshot.hibernation_file_bytes.unwrap_or_default())
        ),
        JustCleanCDriveConfirmation::WindowsOld => format!(
            "{}（约 {}）",
            confirmation.prompt(),
            format_bytes(snapshot.windows_old_bytes.unwrap_or_default())
        ),
        _ => confirmation.prompt().to_owned(),
    }
}

fn system_action_label(action: SystemCleanupAction) -> &'static str {
    match action {
        SystemCleanupAction::DeleteOldestShadowCopy => "删除旧 Shadow Copy",
        SystemCleanupAction::DisableHibernation => "关闭休眠",
        SystemCleanupAction::DeleteWindowsOld => "删除 Windows.old",
        SystemCleanupAction::RunCleanMgr => "运行 cleanmgr 深度清理",
    }
}

fn domain_label(domain: JustCleanCDriveAuditDomain) -> &'static str {
    match domain {
        JustCleanCDriveAuditDomain::Stage1Caches => "阶段 1 系统缓存",
        JustCleanCDriveAuditDomain::CrashDumps => "崩溃转储",
        JustCleanCDriveAuditDomain::IisLogs => "IIS 日志",
        JustCleanCDriveAuditDomain::WindowsUpdateCache => "Windows Update 缓存",
        JustCleanCDriveAuditDomain::Stage3Applications => "应用缓存",
        JustCleanCDriveAuditDomain::EspIdfDownloads => "ESP-IDF 下载缓存",
        JustCleanCDriveAuditDomain::EspIdfOldToolchains => "ESP-IDF 旧工具链",
        JustCleanCDriveAuditDomain::PythonBytecode => "Python 字节码缓存",
        JustCleanCDriveAuditDomain::CargoRegistry => "Cargo 注册表缓存",
        JustCleanCDriveAuditDomain::MavenRepository => "Maven 本地仓库",
        JustCleanCDriveAuditDomain::GradleCaches => "Gradle 缓存",
        JustCleanCDriveAuditDomain::OrphanNodeModules => "孤儿 node_modules",
    }
}

fn action_label(action: JustCleanCDriveAction) -> &'static str {
    match action {
        JustCleanCDriveAction::CleanupFiles(domain)
        | JustCleanCDriveAction::ScanFiles(domain)
        | JustCleanCDriveAction::QuarantineScannedFiles(domain) => domain_label(domain),
        JustCleanCDriveAction::EmptyRecycleBin => "清空回收站",
        JustCleanCDriveAction::RunCleanMgr => "运行 cleanmgr",
        JustCleanCDriveAction::RunComponentStoreCleanup => "DISM 组件存储清理",
        JustCleanCDriveAction::DeleteOldestShadowCopy => "删除旧 Shadow Copy",
        JustCleanCDriveAction::DisableHibernation => "关闭休眠",
        JustCleanCDriveAction::DeleteWindowsOld => "删除 Windows.old",
    }
}

fn log_system_result(
    label: &str,
    result: &SystemCleanupCommandResult,
    event_sender: &mpsc::Sender<WorkerEvent>,
    log: &mut LocalRunLog,
) {
    report(
        event_sender,
        log,
        format!(
            "{label}：退出码 {:?} · 耗时 {} ms · 超时 {}。",
            result.exit_code,
            result.elapsed_milliseconds,
            if result.timed_out { "是" } else { "否" }
        ),
    );
    for output in [&result.stdout, &result.stderr] {
        if !output.trim().is_empty() {
            report(event_sender, log, output.clone());
        }
    }
}

fn log_component_result(
    label: &str,
    result: &ComponentStoreCommandResult,
    event_sender: &mpsc::Sender<WorkerEvent>,
    log: &mut LocalRunLog,
) {
    report(
        event_sender,
        log,
        format!(
            "{label}：退出码 {:?} · 耗时 {} ms · 超时 {}。",
            result.exit_code,
            result.elapsed_milliseconds,
            if result.timed_out { "是" } else { "否" }
        ),
    );
    for output in [&result.stdout, &result.stderr] {
        if !output.trim().is_empty() {
            report(event_sender, log, output.clone());
        }
    }
}

fn report(event_sender: &mpsc::Sender<WorkerEvent>, log: &mut LocalRunLog, message: String) {
    log.write(&message);
    let _ = event_sender.send(WorkerEvent::Progress(message));
}

fn is_cancelled(cancel_requested: &AtomicBool) -> bool {
    cancel_requested.load(Ordering::Acquire)
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn use_percent(total_bytes: u64, available_bytes: u64) -> f64 {
    if total_bytes == 0 {
        0.0
    } else {
        total_bytes.saturating_sub(available_bytes) as f64 * 100.0 / total_bytes as f64
    }
}

struct LocalRunLog {
    writer: Option<BufWriter<File>>,
    path: Option<PathBuf>,
}

impl LocalRunLog {
    fn new() -> Self {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "antidefender-clean-c-drive-{timestamp}-{}.log",
            std::process::id()
        ));
        let writer = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .ok()
            .map(BufWriter::new);
        Self {
            writer,
            path: Some(path),
        }
    }

    fn path(&self) -> Option<&PathBuf> {
        self.writer.as_ref().and(self.path.as_ref())
    }

    fn write(&mut self, message: &str) {
        if let Some(writer) = self.writer.as_mut() {
            let _ = writeln!(writer, "{message}");
            let _ = writer.flush();
        }
    }
}
