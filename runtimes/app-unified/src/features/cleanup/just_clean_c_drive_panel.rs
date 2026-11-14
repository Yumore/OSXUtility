use app_core::cleanup_audit::{CleanupAudit, CleanupAuditProvider, CleanupCandidate};
use app_core::cleanup_operation::CleanupExecutor;
use app_core::component_store_cleanup::{
    component_store_cleanup_authorized, run_component_store_cleanup, ComponentStoreCleanupProvider,
    ComponentStoreCommandResult,
};
use app_core::just_clean_c_drive::{
    build_just_clean_c_drive_steps, JustCleanCDriveAction, JustCleanCDriveAuditDomain,
    JustCleanCDriveConfirmation, JustCleanCDriveOperationMode, JustCleanCDriveOptions,
    JustCleanCDrivePhase, JustCleanCDriveRunSummary, JustCleanCDriveStep,
};
use app_core::operation_id::OperationId;
use app_core::platform::PlatformInfo;
use app_core::system_audit::{SystemMetrics, SystemMetricsProvider};
use app_core::system_cleanup::{
    run_system_cleanup_action, system_cleanup_authorized, SystemCleanupAction,
    SystemCleanupCommandResult, SystemCleanupProvider, SystemCleanupSnapshot,
};
#[cfg(windows)]
use app_integration::{WindowsComponentStoreCleanup, WindowsSystemCleanup};
#[cfg(windows)]
use app_platform_windows::{
    WindowsCleanupExecutor, WindowsJustCleanStage1Audit, WindowsJustCleanStage1ExtrasAudit,
    WindowsJustCleanStage2UpdateCacheAudit, WindowsJustCleanStage3Audit,
    WindowsJustCleanStage4Audit, WindowsPlatform, WindowsSystemMetrics,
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
    last_summary: Option<JustCleanCDriveRunSummary>,
    last_cancelled: bool,
    history_events: Vec<(String, String, String)>,
    log_path: Option<PathBuf>,
    drive_before: Option<DriveSnapshot>,
    drive_after: Option<DriveSnapshot>,
    error: Option<String>,
}

impl JustCleanCDrivePanel {
    fn new(services: WorkerServices) -> Self {
        Self {
            services,
            dry_run: false,
            unattended: false,
            developer_mode: false,
            active_run: None,
            pending_prompt: None,
            pending_review: None,
            progress: None,
            result_lines: Vec::new(),
            last_summary: None,
            last_cancelled: false,
            history_events: Vec::new(),
            log_path: None,
            drive_before: None,
            drive_after: None,
            error: None,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.active_run.is_some()
    }

    #[cfg(windows)]
    pub(super) fn new_windows() -> Self {
        Self::new(WorkerServices::windows())
    }

    pub fn start_safe_preview_on_entry(&mut self, language: crate::language::Language) {
        if self.is_busy() {
            return;
        }
        self.dry_run = true;
        self.unattended = false;
        self.developer_mode = false;
        self.start(language);
    }

    pub fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
        self.poll_worker(language);
        if self.is_busy() {
            context.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    pub(super) fn take_history_events(&mut self) -> Vec<(String, String, String)> {
        std::mem::take(&mut self.history_events)
    }

    pub fn render(
        &mut self,
        ui: &mut egui::Ui,
        language: crate::language::Language,
        host_busy: bool,
    ) {
        ui.label(crate::language::text(
            language,
            "just_clean_cdrive_instructions",
        ));
        ui.label(crate::language::text(
            language,
            "just_clean_cdrive_phase_order",
        ));

        let panel_busy = self.active_run.is_some();
        let busy = panel_busy || host_busy;
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!busy, |ui| {
                ui.checkbox(
                    &mut self.dry_run,
                    crate::language::text(language, "just_clean_cdrive_dry_run"),
                );
                ui.checkbox(
                    &mut self.unattended,
                    crate::language::text(language, "just_clean_cdrive_unattended"),
                );
                ui.checkbox(
                    &mut self.developer_mode,
                    crate::language::text(language, "just_clean_cdrive_developer_mode"),
                );
            });
        });
        if !self.dry_run {
            ui.colored_label(
                Color32::from_rgb(180, 83, 9),
                crate::language::text(language, "just_clean_cdrive_execute_warning"),
            );
        }

        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !busy,
                    egui::Button::new(if self.dry_run {
                        crate::language::text(language, "just_clean_cdrive_start_preview")
                    } else {
                        crate::language::text(language, "just_clean_cdrive_start_cleanup")
                    }),
                )
                .clicked()
            {
                self.start(language);
            }
            if panel_busy
                && ui
                    .button(crate::language::text(language, "just_clean_cdrive_cancel"))
                    .clicked()
            {
                if let Some(active) = &self.active_run {
                    active.cancel_requested.store(true, Ordering::Release);
                    let _ = active.command_sender.send(WorkerCommand::Cancel);
                }
                self.pending_prompt = None;
                self.pending_review = None;
            }
        });

        self.render_drive_status(ui, language);
        self.render_prompt(ui, language);
        self.render_candidate_review(ui, language);

        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(summary) = &self.last_summary {
            ui.separator();
            ui.strong(localized_run_summary(
                language,
                summary,
                self.last_cancelled,
            ));
        }
        if let Some(path) = &self.log_path {
            ui.label(
                crate::language::text(language, "just_clean_cdrive_log_path")
                    .replace("{}", &path.display().to_string()),
            );
        }
        self.render_result_history(ui, language);
    }

    fn start(&mut self, language: crate::language::Language) {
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
        self.last_cancelled = false;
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
                language,
                event_sender,
                command_receiver,
                worker_cancel_requested,
            );
        });
    }

    fn poll_worker(&mut self, language: crate::language::Language) {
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
                    cancelled,
                } => {
                    self.last_summary = Some(summary);
                    self.last_cancelled = cancelled;
                    self.log_path = log_path;
                    self.pending_prompt = None;
                    self.pending_review = None;
                    self.progress = None;
                    if let Some(summary) = self.last_summary.as_ref() {
                        self.history_events.push((
                            crate::language::text(language, "just_clean_cdrive_history_action")
                                .to_owned(),
                            crate::language::text(language, "just_clean_cdrive_history_target")
                                .to_owned(),
                            localized_run_summary(language, summary, cancelled),
                        ));
                    }
                    finished = true;
                }
            }
        }
        if finished {
            self.active_run = None;
        }
    }

    fn render_drive_status(&self, ui: &mut egui::Ui, language: crate::language::Language) {
        if let Some(before) = &self.drive_before {
            ui.group(|ui| {
                ui.strong(
                    crate::language::text(language, "just_clean_cdrive_drive")
                        .replace("{}", &before.root),
                );
                let before_text = crate::language::text(language, "just_clean_cdrive_drive_before")
                    .replacen("{}", &format_bytes(before.total_bytes), 1)
                    .replacen(
                        "{}",
                        &format_bytes(before.total_bytes.saturating_sub(before.available_bytes)),
                        1,
                    )
                    .replacen("{}", &format_bytes(before.available_bytes), 1)
                    .replacen(
                        "{:.1}",
                        &format!(
                            "{:.1}",
                            use_percent(before.total_bytes, before.available_bytes)
                        ),
                        1,
                    );
                ui.label(before_text);
                if let Some(after) = &self.drive_after {
                    let change =
                        i128::from(after.available_bytes) - i128::from(before.available_bytes);
                    let after_text =
                        crate::language::text(language, "just_clean_cdrive_drive_after")
                            .replacen("{}", &format_bytes(after.available_bytes), 1)
                            .replacen("{:+}", &format!("{change:+}"), 1);
                    ui.label(after_text);
                }
            });
        }
    }

    fn render_prompt(&mut self, ui: &mut egui::Ui, language: crate::language::Language) {
        let Some(prompt) = self.pending_prompt.clone() else {
            return;
        };
        ui.group(|ui| {
            ui.heading(crate::language::text(
                language,
                "just_clean_cdrive_confirm_title",
            ));
            ui.label(&prompt);
            ui.label(
                RichText::new(crate::language::text(
                    language,
                    "just_clean_cdrive_default_deny",
                ))
                .weak(),
            );
            ui.horizontal(|ui| {
                if ui
                    .button(crate::language::text(language, "just_clean_cdrive_no_skip"))
                    .clicked()
                    || ui.input(|input| input.key_pressed(egui::Key::Escape))
                {
                    self.answer_prompt(false);
                }
                if ui
                    .button(crate::language::text(
                        language,
                        "just_clean_cdrive_yes_continue",
                    ))
                    .clicked()
                {
                    self.answer_prompt(true);
                }
            });
        });
    }

    fn render_candidate_review(&mut self, ui: &mut egui::Ui, language: crate::language::Language) {
        let mut response = None;
        let dry_run = self.dry_run;
        if let Some(review) = &mut self.pending_review {
            let count = review.candidates.len();
            let estimated_bytes = review.candidates.iter().fold(0_u64, |sum, candidate| {
                sum.saturating_add(candidate.byte_count)
            });
            ui.group(|ui| {
                ui.heading(
                    crate::language::text(language, "just_clean_cdrive_candidate_review")
                        .replace("{}", &review.label),
                );
                let count_text =
                    crate::language::text(language, "just_clean_cdrive_candidate_count")
                        .replacen("{}", &count.to_string(), 1)
                        .replacen("{}", &format_bytes(estimated_bytes), 1);
                ui.label(count_text);
                ui.horizontal(|ui| {
                    if ui
                        .small_button(crate::language::text(
                            language,
                            "just_clean_cdrive_select_all",
                        ))
                        .clicked()
                    {
                        review.selected.fill(true);
                    }
                    if ui
                        .small_button(crate::language::text(
                            language,
                            "just_clean_cdrive_clear_selection",
                        ))
                        .clicked()
                    {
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
                let selected_text =
                    crate::language::text(language, "just_clean_cdrive_selected_count")
                        .replacen("{}", &selected_count.to_string(), 1)
                        .replacen("{}", &format_bytes(selected_bytes), 1);
                ui.label(selected_text);
                ui.horizontal(|ui| {
                    if ui
                        .button(crate::language::text(
                            language,
                            "just_clean_cdrive_skip_step",
                        ))
                        .clicked()
                        || ui.input(|input| input.key_pressed(egui::Key::Escape))
                    {
                        response = Some(Vec::new());
                    }
                    let apply_label = if dry_run {
                        crate::language::text(language, "just_clean_cdrive_preview_selected")
                    } else {
                        crate::language::text(language, "just_clean_cdrive_quarantine_selected")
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

    fn render_result_history(&self, ui: &mut egui::Ui, language: crate::language::Language) {
        ui.separator();
        ui.strong(crate::language::text(
            language,
            "just_clean_cdrive_results_title",
        ));
        if self.is_busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::language::text(language, "just_clean_cdrive_running"));
            });
            if let Some(progress) = &self.progress {
                ui.small(progress);
            }
        }
        if self.result_lines.is_empty() {
            ui.label(crate::language::text(
                language,
                "just_clean_cdrive_results_empty",
            ));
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
    #[cfg(windows)]
    fn windows() -> Self {
        Self {
            platform: Arc::new(WindowsPlatform),
            metrics: Arc::new(WindowsSystemMetrics),
            stage1: Arc::new(WindowsJustCleanStage1Audit),
            stage1_extras: Arc::new(WindowsJustCleanStage1ExtrasAudit),
            stage2_update_cache: Arc::new(WindowsJustCleanStage2UpdateCacheAudit),
            stage3: Arc::new(WindowsJustCleanStage3Audit),
            stage4: Arc::new(WindowsJustCleanStage4Audit),
            cleanup_executor: Arc::new(WindowsCleanupExecutor),
            component_store: Arc::new(WindowsComponentStoreCleanup),
            system_cleanup: Arc::new(WindowsSystemCleanup),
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
        summary: JustCleanCDriveRunSummary,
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
    language: crate::language::Language,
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
                localized_phase_prompt(phase, language),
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
                format!(
                    "开始阶段 {}：{}。",
                    phase.number(),
                    localized_phase_label(phase, language)
                ),
            );
            for step in steps.iter().filter(|step| step.phase == phase) {
                if is_cancelled(&cancel_requested) {
                    cancelled = true;
                    break;
                }
                let result = {
                    let mut context = RunContext {
                        options,
                        language,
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
        summary,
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
    language: crate::language::Language,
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
        let prompt = localized_confirmation_prompt(confirmation, context.language);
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
                    format!("[保留] {}。", action_label(step.action, context.language)),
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
            review_candidates(
                domain_label(domain, context.language).to_owned(),
                candidates,
                context,
            )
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
    review_candidates(
        domain_label(domain, context.language).to_owned(),
        candidates,
        context,
    )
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
            format!(
                "{} 不适用，已跳过。",
                system_action_label(action, context.language)
            ),
        );
        return StepOutcome::Continue;
    }
    if let Some(confirmation) = confirmation {
        let prompt = dynamic_system_prompt(confirmation, &snapshot, context.language);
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
                    format!("[保留] {}。", system_action_label(action, context.language)),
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
            format!(
                "[预览] 将执行 {}。",
                system_action_label(action, context.language)
            ),
        );
        return StepOutcome::Continue;
    }
    if !system_cleanup_authorized(Some(&snapshot), action, true, action.confirmation_phrase()) {
        return StepOutcome::Failed("系统清理确认无效；未执行操作。".to_owned());
    }
    match run_system_cleanup_action(context.services.system_cleanup.as_ref(), action) {
        Ok(result) => {
            log_system_result(
                system_action_label(action, context.language),
                &result,
                context.event_sender,
                context.log,
            );
            if result.succeeded() {
                context.summary.succeeded_count += 1;
                StepOutcome::Continue
            } else {
                StepOutcome::Failed(format!(
                    "{}未成功。",
                    system_action_label(action, context.language)
                ))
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
    if is_cancelled(cancel_requested) {
        return PromptOutcome::Cancelled;
    }
    if options.unattended {
        report(event_sender, log, format!("[无人值守，自动确认] {prompt}"));
        return PromptOutcome::Confirmed;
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

fn localized_run_summary(
    language: crate::language::Language,
    summary: &JustCleanCDriveRunSummary,
    cancelled: bool,
) -> String {
    crate::language::text(language, "just_clean_cdrive_summary")
        .replace(
            "{mode}",
            crate::language::text(
                language,
                if summary.preview {
                    "just_clean_cdrive_summary_preview"
                } else {
                    "just_clean_cdrive_summary_cleanup"
                },
            ),
        )
        .replace("{phases}", &summary.phase_count.to_string())
        .replace("{skipped}", &summary.skipped_phase_count.to_string())
        .replace("{candidates}", &summary.candidate_count.to_string())
        .replace("{estimated}", &format_bytes(summary.estimated_bytes))
        .replace("{succeeded}", &summary.succeeded_count.to_string())
        .replace("{failed}", &summary.failed_count.to_string())
        .replace("{quarantined}", &format_bytes(summary.quarantined_bytes))
        .replace(
            "{cancelled}",
            if cancelled {
                crate::language::text(language, "just_clean_cdrive_summary_cancelled")
            } else {
                ""
            },
        )
}

fn localized_phase_label(
    phase: JustCleanCDrivePhase,
    language: crate::language::Language,
) -> &'static str {
    let key = match phase {
        JustCleanCDrivePhase::Safety => "just_clean_cdrive_phase_safety",
        JustCleanCDrivePhase::DeepSystem => "just_clean_cdrive_phase_deep_system",
        JustCleanCDrivePhase::Applications => "just_clean_cdrive_phase_applications",
        JustCleanCDrivePhase::Developer => "just_clean_cdrive_phase_developer",
    };
    crate::language::text(language, key)
}

fn localized_phase_prompt(
    phase: JustCleanCDrivePhase,
    language: crate::language::Language,
) -> &'static str {
    let key = match phase {
        JustCleanCDrivePhase::Safety => "just_clean_cdrive_phase_prompt_safety",
        JustCleanCDrivePhase::DeepSystem => "just_clean_cdrive_phase_prompt_deep_system",
        JustCleanCDrivePhase::Applications => "just_clean_cdrive_phase_prompt_applications",
        JustCleanCDrivePhase::Developer => "just_clean_cdrive_phase_prompt_developer",
    };
    crate::language::text(language, key)
}

fn localized_confirmation_prompt(
    confirmation: JustCleanCDriveConfirmation,
    language: crate::language::Language,
) -> String {
    let key = match confirmation {
        JustCleanCDriveConfirmation::CrashDumps => "just_clean_cdrive_confirm_crash_dumps",
        JustCleanCDriveConfirmation::IisLogs => "just_clean_cdrive_confirm_iis_logs",
        JustCleanCDriveConfirmation::WindowsUpdateCache => "just_clean_cdrive_confirm_update_cache",
        JustCleanCDriveConfirmation::ComponentStore => "just_clean_cdrive_confirm_component_store",
        JustCleanCDriveConfirmation::ShadowCopies => "just_clean_cdrive_confirm_shadow_copies",
        JustCleanCDriveConfirmation::Hibernation => "just_clean_cdrive_confirm_hibernation",
        JustCleanCDriveConfirmation::WindowsOld => "just_clean_cdrive_confirm_windows_old",
        JustCleanCDriveConfirmation::EspIdfDownloads => "just_clean_cdrive_confirm_esp_downloads",
        JustCleanCDriveConfirmation::EspIdfOldToolchain => {
            "just_clean_cdrive_confirm_esp_toolchain"
        }
        JustCleanCDriveConfirmation::PythonBytecodeScan => {
            "just_clean_cdrive_confirm_python_bytecode"
        }
        JustCleanCDriveConfirmation::CargoRegistry => "just_clean_cdrive_confirm_cargo_registry",
        JustCleanCDriveConfirmation::MavenRepository => {
            "just_clean_cdrive_confirm_maven_repository"
        }
        JustCleanCDriveConfirmation::GradleCaches => "just_clean_cdrive_confirm_gradle_caches",
        JustCleanCDriveConfirmation::OrphanNodeModulesScan => {
            "just_clean_cdrive_confirm_node_modules_scan"
        }
        JustCleanCDriveConfirmation::OrphanNodeModulesDelete => {
            "just_clean_cdrive_confirm_node_modules_delete"
        }
    };
    crate::language::text(language, key).to_owned()
}

fn dynamic_system_prompt(
    confirmation: JustCleanCDriveConfirmation,
    snapshot: &SystemCleanupSnapshot,
    language: crate::language::Language,
) -> String {
    match confirmation {
        JustCleanCDriveConfirmation::ShadowCopies => {
            crate::language::text(language, "just_clean_cdrive_shadow_prompt").replace(
                "{}",
                &snapshot.shadow_copy_count.unwrap_or_default().to_string(),
            )
        }
        JustCleanCDriveConfirmation::Hibernation => {
            crate::language::text(language, "just_clean_cdrive_sized_prompt")
                .replacen(
                    "{}",
                    &localized_confirmation_prompt(confirmation, language),
                    1,
                )
                .replacen(
                    "{}",
                    &format_bytes(snapshot.hibernation_file_bytes.unwrap_or_default()),
                    1,
                )
        }
        JustCleanCDriveConfirmation::WindowsOld => {
            crate::language::text(language, "just_clean_cdrive_sized_prompt")
                .replacen(
                    "{}",
                    &localized_confirmation_prompt(confirmation, language),
                    1,
                )
                .replacen(
                    "{}",
                    &format_bytes(snapshot.windows_old_bytes.unwrap_or_default()),
                    1,
                )
        }
        _ => localized_confirmation_prompt(confirmation, language),
    }
}

fn system_action_label(
    action: SystemCleanupAction,
    language: crate::language::Language,
) -> &'static str {
    let key = match action {
        SystemCleanupAction::DeleteOldestShadowCopy => "just_clean_cdrive_system_action_shadow",
        SystemCleanupAction::DisableHibernation => "just_clean_cdrive_system_action_hibernation",
        SystemCleanupAction::DeleteWindowsOld => "just_clean_cdrive_system_action_windows_old",
        SystemCleanupAction::RunCleanMgr => "just_clean_cdrive_system_action_cleanmgr",
    };
    crate::language::text(language, key)
}

fn domain_label(
    domain: JustCleanCDriveAuditDomain,
    language: crate::language::Language,
) -> &'static str {
    let key = match domain {
        JustCleanCDriveAuditDomain::Stage1Caches => "just_clean_cdrive_domain_stage1",
        JustCleanCDriveAuditDomain::CrashDumps => "just_clean_cdrive_domain_crash_dumps",
        JustCleanCDriveAuditDomain::IisLogs => "just_clean_cdrive_domain_iis_logs",
        JustCleanCDriveAuditDomain::WindowsUpdateCache => "just_clean_cdrive_domain_update_cache",
        JustCleanCDriveAuditDomain::Stage3Applications => "just_clean_cdrive_domain_app_caches",
        JustCleanCDriveAuditDomain::EspIdfDownloads => "just_clean_cdrive_domain_esp_downloads",
        JustCleanCDriveAuditDomain::EspIdfOldToolchains => {
            "just_clean_cdrive_domain_esp_toolchains"
        }
        JustCleanCDriveAuditDomain::PythonBytecode => "just_clean_cdrive_domain_python",
        JustCleanCDriveAuditDomain::CargoRegistry => "just_clean_cdrive_domain_cargo",
        JustCleanCDriveAuditDomain::MavenRepository => "just_clean_cdrive_domain_maven",
        JustCleanCDriveAuditDomain::GradleCaches => "just_clean_cdrive_domain_gradle",
        JustCleanCDriveAuditDomain::OrphanNodeModules => "just_clean_cdrive_domain_node_modules",
    };
    crate::language::text(language, key)
}

fn action_label(
    action: JustCleanCDriveAction,
    language: crate::language::Language,
) -> &'static str {
    match action {
        JustCleanCDriveAction::CleanupFiles(domain)
        | JustCleanCDriveAction::ScanFiles(domain)
        | JustCleanCDriveAction::QuarantineScannedFiles(domain) => domain_label(domain, language),
        JustCleanCDriveAction::EmptyRecycleBin => {
            crate::language::text(language, "just_clean_cdrive_action_empty_bin")
        }
        JustCleanCDriveAction::RunCleanMgr => {
            system_action_label(SystemCleanupAction::RunCleanMgr, language)
        }
        JustCleanCDriveAction::RunComponentStoreCleanup => {
            crate::language::text(language, "just_clean_cdrive_action_component_store")
        }
        JustCleanCDriveAction::DeleteOldestShadowCopy => {
            system_action_label(SystemCleanupAction::DeleteOldestShadowCopy, language)
        }
        JustCleanCDriveAction::DisableHibernation => {
            system_action_label(SystemCleanupAction::DisableHibernation, language)
        }
        JustCleanCDriveAction::DeleteWindowsOld => {
            system_action_label(SystemCleanupAction::DeleteWindowsOld, language)
        }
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
