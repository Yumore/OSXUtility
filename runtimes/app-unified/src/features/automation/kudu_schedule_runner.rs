use app_core::cancellation::CancellationToken;
use app_core::kudu_cve_scanner::{KuduCveQuery, KuduCveScannerProvider};
use app_core::kudu_driver_manager::{KuduDriverApplyRequest, KuduDriverManagerProvider};
use app_core::kudu_history::{
    DeletedFileRecord, DeletionOrigin, HistoryCategory, HistoryEntryType, KuduHistoryProvider,
    ScanHistoryEntry,
};
use app_core::kudu_recycle_bin::{KuduRecycleBinCleanRequest, KuduRecycleBinProvider};
use app_core::kudu_registry_cleaner::KuduRegistryCleanerProvider;
use app_core::kudu_schedule::{
    KuduScheduleCompletionStatus, KuduScheduleRunTrigger, KuduScheduleRuntimeProvider,
    KuduScheduleTaskType,
};
use app_core::kudu_software_updater::{
    KuduSoftwareUpdaterProvider, SoftwarePackageManager, SoftwareUpdateRequestItem,
    SoftwareUpdaterPreferences, WINDOWS_SOFTWARE_MANAGERS,
};
use app_core::kudu_system_cleaner::{
    KuduSystemCleanerProvider, KUDU_SYSTEM_CLEANER_DELETE_CONFIRMATION,
};
use app_platform_windows::WindowsKuduScheduleRuntimeProvider;
use eframe::egui;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct TaskTotals {
    label: String,
    task_key: String,
    found: u64,
    cleaned: u64,
    saved: u64,
}

struct RunSummary {
    status: KuduScheduleCompletionStatus,
    totals: Vec<TaskTotals>,
    issues: Vec<String>,
    started_tasks: Vec<KuduScheduleTaskType>,
}

impl RunSummary {
    fn new() -> Self {
        Self {
            status: KuduScheduleCompletionStatus::Success,
            totals: Vec::new(),
            issues: Vec::new(),
            started_tasks: Vec::new(),
        }
    }

    fn partial(&mut self, message: impl Into<String>) {
        if self.status == KuduScheduleCompletionStatus::Success {
            self.status = KuduScheduleCompletionStatus::Partial;
        }
        self.issues.push(message.into());
    }

    fn add_total(
        &mut self,
        task: KuduScheduleTaskType,
        label: &str,
        found: u64,
        cleaned: u64,
        saved: u64,
    ) {
        self.totals.push(TaskTotals {
            label: label.to_owned(),
            task_key: task.key().to_owned(),
            found,
            cleaned,
            saved,
        });
    }

    fn history_entry(
        &self,
        trigger: &KuduScheduleRunTrigger,
        elapsed: Duration,
    ) -> ScanHistoryEntry {
        let entry_type = if self.started_tasks.iter().any(|task| task.is_cleaner()) {
            HistoryEntryType::Cleaner
        } else if self.started_tasks.contains(&KuduScheduleTaskType::Registry) {
            HistoryEntryType::Registry
        } else if self.started_tasks.contains(&KuduScheduleTaskType::Drivers) {
            HistoryEntryType::Drivers
        } else if self
            .started_tasks
            .contains(&KuduScheduleTaskType::SoftwareUpdate)
        {
            HistoryEntryType::SoftwareUpdate
        } else if self.started_tasks.contains(&KuduScheduleTaskType::CveScan) {
            HistoryEntryType::CveScan
        } else {
            HistoryEntryType::Cleaner
        };
        let categories = self
            .totals
            .iter()
            .map(|total| HistoryCategory {
                name: total.label.clone(),
                category_type: Some(total.task_key.clone()),
                items_found: total.found,
                items_cleaned: total.cleaned,
                space_saved: total.saved,
            })
            .collect::<Vec<_>>();
        let found = self
            .totals
            .iter()
            .fold(0_u64, |sum, total| sum.saturating_add(total.found));
        let cleaned = self
            .totals
            .iter()
            .fold(0_u64, |sum, total| sum.saturating_add(total.cleaned));
        let saved = self
            .totals
            .iter()
            .fold(0_u64, |sum, total| sum.saturating_add(total.saved));
        ScanHistoryEntry {
            id: app_core::operation_id::OperationId::new().to_string(),
            entry_type,
            timestamp: utc_timestamp(SystemTime::now()),
            duration: elapsed.as_millis().min(u64::MAX as u128) as u64,
            total_items_found: found,
            total_items_cleaned: cleaned,
            total_items_skipped: found.saturating_sub(cleaned),
            total_space_saved: saved,
            categories,
            error_count: if self.status == KuduScheduleCompletionStatus::Success {
                0
            } else {
                1
            },
            scheduled: Some(trigger.scheduled),
            schedule_name: Some(trigger.schedule_name.clone()),
            cleaned_from: None,
            cleaned_to: None,
        }
    }
}

struct ActiveRunGuard {
    runtime: Arc<WindowsKuduScheduleRuntimeProvider>,
    schedule_id: String,
    run_id: String,
    busy: Arc<AtomicBool>,
    completed: bool,
}

impl Drop for ActiveRunGuard {
    fn drop(&mut self) {
        if !self.completed {
            let _ = self.runtime.interrupt_run(&self.schedule_id, &self.run_id);
        }
        self.busy.store(false, Ordering::Release);
    }
}

/// Consumes scheduler triggers on the UI event loop and runs Kudu workflows in one worker.
/// Each step is re-authorized by the scheduler before its scan and again before a mutation.
pub struct KuduScheduleRunnerServices {
    pub workers: crate::shutdown::Workers,
    pub runtime: Arc<WindowsKuduScheduleRuntimeProvider>,
    pub system_cleaner: Arc<dyn KuduSystemCleanerProvider>,
    pub registry_cleaner: Arc<dyn KuduRegistryCleanerProvider>,
    pub recycle_bin: Arc<dyn KuduRecycleBinProvider>,
    pub driver_manager: Arc<dyn KuduDriverManagerProvider>,
    pub software_updater: Arc<dyn KuduSoftwareUpdaterProvider>,
    pub cve_scanner: Arc<dyn KuduCveScannerProvider>,
    pub settings: Arc<dyn app_core::kudu_config::KuduSettingsProvider>,
    pub history: Arc<dyn KuduHistoryProvider>,
}

pub struct KuduScheduleRunner {
    workers: crate::shutdown::Workers,
    runtime: Arc<WindowsKuduScheduleRuntimeProvider>,
    system_cleaner: Arc<dyn KuduSystemCleanerProvider>,
    registry_cleaner: Arc<dyn KuduRegistryCleanerProvider>,
    recycle_bin: Arc<dyn KuduRecycleBinProvider>,
    driver_manager: Arc<dyn KuduDriverManagerProvider>,
    software_updater: Arc<dyn KuduSoftwareUpdaterProvider>,
    cve_scanner: Arc<dyn KuduCveScannerProvider>,
    settings: Arc<dyn app_core::kudu_config::KuduSettingsProvider>,
    history: Arc<dyn KuduHistoryProvider>,
    busy: Arc<AtomicBool>,
    cancellation: Option<CancellationToken>,
    receiver: Option<Receiver<String>>,
    logs: Vec<String>,
}

impl KuduScheduleRunner {
    pub fn new(services: KuduScheduleRunnerServices) -> Self {
        Self {
            workers: services.workers,
            runtime: services.runtime,
            system_cleaner: services.system_cleaner,
            registry_cleaner: services.registry_cleaner,
            recycle_bin: services.recycle_bin,
            driver_manager: services.driver_manager,
            software_updater: services.software_updater,
            cve_scanner: services.cve_scanner,
            settings: services.settings,
            history: services.history,
            busy: Arc::new(AtomicBool::new(false)),
            cancellation: None,
            receiver: None,
            logs: Vec::new(),
        }
    }

    pub fn is_busy(&self) -> bool {
        self.busy.load(Ordering::Acquire)
    }

    pub fn poll(&mut self, context: &egui::Context, host_busy: bool) {
        if let Some(receiver) = &self.receiver {
            match receiver.try_recv() {
                Ok(message) => {
                    self.logs.push(message);
                    self.receiver = None;
                    self.cancellation = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.logs.push("Kudu 计划任务工作线程意外退出。".to_owned());
                    self.receiver = None;
                    self.cancellation = None;
                    self.busy.store(false, Ordering::Release);
                }
                Err(TryRecvError::Empty) => {}
            }
        }

        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(200));
            return;
        }

        let triggers = match self.runtime.take_pending_triggers() {
            Ok(triggers) => triggers,
            Err(error) => {
                self.logs.push(format!("读取 Kudu 计划触发器失败：{error}"));
                context.request_repaint_after(Duration::from_secs(2));
                return;
            }
        };
        for trigger in triggers {
            if host_busy {
                if let Err(error) = self.runtime.complete(
                    &trigger.schedule_id,
                    &trigger.run_id,
                    KuduScheduleCompletionStatus::Deferred,
                ) {
                    self.logs
                        .push(format!("推迟计划 {} 失败：{error}", trigger.schedule_name));
                } else {
                    self.logs.push(format!(
                        "计划 {} 因主程序任务繁忙而推迟。",
                        trigger.schedule_name
                    ));
                }
                continue;
            }
            self.start(trigger);
            break;
        }
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(200));
        }
    }

    pub fn take_log_messages(&mut self) -> Vec<String> {
        std::mem::take(&mut self.logs)
    }

    pub fn cancel_active(&mut self) {
        if let Some(cancellation) = &self.cancellation {
            cancellation.cancel();
            self.registry_cleaner.cancel_scan();
            self.registry_cleaner.cancel_fix();
        }
    }

    fn start(&mut self, trigger: KuduScheduleRunTrigger) {
        match self
            .runtime
            .acknowledge(&trigger.schedule_id, &trigger.run_id)
        {
            Ok(true) => {}
            Ok(false) => {
                self.logs.push(format!(
                    "计划 {} 的触发器已失效，已忽略。",
                    trigger.schedule_name
                ));
                return;
            }
            Err(error) => {
                self.logs.push(format!(
                    "确认计划 {} 的触发器失败：{error}",
                    trigger.schedule_name
                ));
                return;
            }
        }
        self.busy.store(true, Ordering::Release);
        let cancellation = CancellationToken::default();
        self.cancellation = Some(cancellation.clone());
        let runtime = Arc::clone(&self.runtime);
        let system_cleaner = Arc::clone(&self.system_cleaner);
        let registry_cleaner = Arc::clone(&self.registry_cleaner);
        let recycle_bin = Arc::clone(&self.recycle_bin);
        let driver_manager = Arc::clone(&self.driver_manager);
        let software_updater = Arc::clone(&self.software_updater);
        let cve_scanner = Arc::clone(&self.cve_scanner);
        let settings = Arc::clone(&self.settings);
        let history = Arc::clone(&self.history);
        let busy = Arc::clone(&self.busy);
        let (sender, receiver) = mpsc::channel();
        self.workers
            .spawn(crate::shutdown::Work::Schedule, move || {
                let mut guard = ActiveRunGuard {
                    runtime: Arc::clone(&runtime),
                    schedule_id: trigger.schedule_id.clone(),
                    run_id: trigger.run_id.clone(),
                    busy,
                    completed: false,
                };
                let started = Instant::now();
                let mut summary = RunSummary::new();
                let task_context = ScheduleTaskContext {
                    runtime: runtime.as_ref(),
                    system_cleaner: system_cleaner.as_ref(),
                    registry_cleaner: registry_cleaner.as_ref(),
                    recycle_bin: recycle_bin.as_ref(),
                    driver_manager: driver_manager.as_ref(),
                    software_updater: software_updater.as_ref(),
                    cve_scanner: cve_scanner.as_ref(),
                    settings: settings.as_ref(),
                    history: history.as_ref(),
                    cancellation: &cancellation,
                };
                for task in &trigger.tasks {
                    if cancellation.is_cancelled() {
                        summary.status = if summary.started_tasks.is_empty() {
                            KuduScheduleCompletionStatus::Deferred
                        } else {
                            KuduScheduleCompletionStatus::Partial
                        };
                        break;
                    }
                    match runtime.authorize_step(&trigger.schedule_id, &trigger.run_id) {
                        Ok(authorization) if authorization.allowed => {}
                        Ok(authorization) => {
                            let message = format!(
                                "条件或计划定义发生变化（{:?}），停止后续步骤。",
                                authorization.reason
                            );
                            if summary.started_tasks.is_empty() {
                                summary.status = KuduScheduleCompletionStatus::Deferred;
                            } else {
                                summary.partial(message.clone());
                            }
                            summary.issues.push(message);
                            break;
                        }
                        Err(error) => {
                            summary.partial(format!("计划步骤授权检查失败：{error}"));
                            break;
                        }
                    }
                    summary.started_tasks.push(*task);
                    if let Err(error) = run_task(*task, &trigger, &task_context, &mut summary) {
                        let stop_remaining = error.starts_with("计划条件");
                        summary.partial(format!("{}：{error}", task.key()));
                        if stop_remaining {
                            break;
                        }
                    }
                }

                // A started mutation must keep its history even when shutdown cancels later steps.
                if cancellation.is_cancelled() && !summary.started_tasks.is_empty() {
                    summary.partial("退出时收到取消请求，请核对已执行的操作。");
                }

                if !summary.started_tasks.is_empty() {
                    if let Err(error) =
                        history.record(summary.history_entry(&trigger, started.elapsed()))
                    {
                        summary.partial(format!("写入 Kudu 计划运行历史失败：{error}"));
                    }
                }
                match runtime.complete(&trigger.schedule_id, &trigger.run_id, summary.status) {
                    Ok(()) => guard.completed = true,
                    Err(error) => {
                        summary.partial(format!("提交计划完成状态失败：{error}"));
                    }
                }
                let message = if summary.issues.is_empty() {
                    format!("计划 {} 执行完成。", trigger.schedule_name)
                } else {
                    format!(
                        "计划 {} 执行结束，{} 项需要关注：{}",
                        trigger.schedule_name,
                        summary.issues.len(),
                        summary.issues.join("；")
                    )
                };
                let _ = sender.send(message);
            });
        self.receiver = Some(receiver);
    }
}

struct ScheduleTaskContext<'a> {
    runtime: &'a dyn KuduScheduleRuntimeProvider,
    system_cleaner: &'a dyn KuduSystemCleanerProvider,
    registry_cleaner: &'a dyn KuduRegistryCleanerProvider,
    recycle_bin: &'a dyn KuduRecycleBinProvider,
    driver_manager: &'a dyn KuduDriverManagerProvider,
    software_updater: &'a dyn KuduSoftwareUpdaterProvider,
    cve_scanner: &'a dyn KuduCveScannerProvider,
    settings: &'a dyn app_core::kudu_config::KuduSettingsProvider,
    history: &'a dyn KuduHistoryProvider,
    cancellation: &'a CancellationToken,
}

fn run_task(
    task: KuduScheduleTaskType,
    trigger: &KuduScheduleRunTrigger,
    context: &ScheduleTaskContext<'_>,
    summary: &mut RunSummary,
) -> Result<(), String> {
    match task {
        KuduScheduleTaskType::CleanerSystem
        | KuduScheduleTaskType::CleanerBrowsers
        | KuduScheduleTaskType::CleanerApps
        | KuduScheduleTaskType::CleanerGaming => run_file_cleaner_task(
            task,
            trigger,
            context.runtime,
            context.system_cleaner,
            context.history,
            context.cancellation,
            summary,
        ),
        KuduScheduleTaskType::CleanerDatabases => run_database_task(
            task,
            trigger,
            context.runtime,
            context.cancellation,
            summary,
        ),
        KuduScheduleTaskType::Registry => run_registry_task(
            task,
            trigger,
            context.runtime,
            context.registry_cleaner,
            context.cancellation,
            summary,
        ),
        KuduScheduleTaskType::SoftwareUpdate => run_software_update_task(
            task,
            trigger,
            context.runtime,
            context.software_updater,
            context.settings,
            context.cancellation,
            summary,
        ),
        KuduScheduleTaskType::CleanerRecycleBin => {
            let record_deletions =
                |records: &[DeletedFileRecord]| context.history.record_deletions(records);
            let recycle_context = RecycleBinTaskContext {
                runtime: context.runtime,
                provider: context.recycle_bin,
                settings: context.settings,
                record_deletions: &record_deletions,
                cancellation: context.cancellation.clone(),
            };
            run_recycle_bin_task(task, trigger, &recycle_context, summary)
        }
        KuduScheduleTaskType::Drivers => run_driver_update_task(
            task,
            trigger,
            context.runtime,
            context.driver_manager,
            context.cancellation,
            summary,
        ),
        KuduScheduleTaskType::CveScan => {
            run_cve_scan_task(task, context.cve_scanner, context.cancellation, summary)
        }
    }
}

fn run_cve_scan_task(
    task: KuduScheduleTaskType,
    provider: &dyn KuduCveScannerProvider,
    cancellation: &CancellationToken,
    summary: &mut RunSummary,
) -> Result<(), String> {
    if cancellation.is_cancelled() {
        return Err("CVE 计划任务已中断。".to_owned());
    }
    let result = provider.fetch(&KuduCveQuery {
        page: 1,
        severity: "all".to_owned(),
        search: String::new(),
    })?;
    if cancellation.is_cancelled() {
        return Err("CVE 计划任务已中断。".to_owned());
    }
    summary.add_total(task, "漏洞", result.total as u64, 0, 0);
    Ok(())
}

struct RecycleBinTaskContext<'a> {
    runtime: &'a dyn KuduScheduleRuntimeProvider,
    provider: &'a dyn KuduRecycleBinProvider,
    settings: &'a dyn app_core::kudu_config::KuduSettingsProvider,
    record_deletions: &'a dyn Fn(&[DeletedFileRecord]) -> Result<(), String>,
    cancellation: CancellationToken,
}

fn run_recycle_bin_task(
    task: KuduScheduleTaskType,
    trigger: &KuduScheduleRunTrigger,
    context: &RecycleBinTaskContext<'_>,
    summary: &mut RunSummary,
) -> Result<(), String> {
    let runtime = context.runtime;
    let provider = context.provider;
    let settings = context.settings;
    let cancellation = &context.cancellation;
    if cancellation.is_cancelled() {
        return Err("回收站计划任务已中断。".to_owned());
    }
    let locale = settings.system_locale();
    let resolved_settings = app_core::kudu_config::resolve_settings_for_locale(
        settings.read_config()?,
        locale.as_deref(),
    )?;
    let protect_recycle_bin =
        app_core::kudu_config::setting_at_path(&resolved_settings, "cleaner.protectRecycleBin")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
    if protect_recycle_bin {
        if summary.started_tasks.last().copied() == Some(task) {
            summary.started_tasks.pop();
        }
        return Ok(());
    }
    let before = provider.scan(cancellation)?;
    let found = before.item_count;
    if before.inaccessible_bins > 0 {
        summary.partial(format!(
            "{} 个回收站目录无法读取，扫描结果可能不完整。",
            before.inaccessible_bins
        ));
    }
    if found == 0 {
        if before.inaccessible_bins > 0 {
            summary.add_total(task, "回收站", 0, 0, 0);
        }
        return Ok(());
    }
    if !trigger.auto_apply {
        summary.add_total(task, "回收站", found, 0, 0);
        return Ok(());
    }

    // The schedule may lose its conditions while the scan runs. autoApply is the user's explicit
    // consent to empty the entire bin, so authorize again immediately before the mutation.
    if let Err(error) = authorize(runtime, trigger) {
        summary.add_total(task, "回收站", found, 0, 0);
        return Err(error);
    }
    if cancellation.is_cancelled() {
        summary.add_total(task, "回收站", found, 0, 0);
        return Err("回收站计划任务已中断。".to_owned());
    }

    // The protection setting may change while the scan is running. Re-read it immediately
    // before emptying and fail closed if the latest config cannot be resolved or trusted.
    let latest_settings = (|| {
        let locale = settings.system_locale();
        app_core::kudu_config::resolve_settings_for_locale(
            settings.read_config()?,
            locale.as_deref(),
        )
    })();
    let latest_settings = match latest_settings {
        Ok(settings) => settings,
        Err(error) => {
            summary.add_total(task, "回收站", found, 0, 0);
            return Err(format!("清空前无法确认回收站保护设置：{error}"));
        }
    };
    let latest_protection =
        app_core::kudu_config::setting_at_path(&latest_settings, "cleaner.protectRecycleBin")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
    if latest_protection {
        summary.add_total(task, "回收站", found, 0, 0);
        summary.partial("清理前回收站保护已启用或状态无效，已跳过清空。".to_owned());
        return Ok(());
    }
    if cancellation.is_cancelled() {
        summary.add_total(task, "回收站", found, 0, 0);
        return Err("回收站计划任务已中断。".to_owned());
    }
    let keep_deletion_log =
        app_core::kudu_config::setting_at_path(&latest_settings, "cleaner.keepDeletionLog")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);

    let clean_result = provider.empty(
        &KuduRecycleBinCleanRequest {
            schedule_auto_apply: trigger.auto_apply,
            record_deletions: keep_deletion_log,
        },
        cancellation,
    );
    let mutation_not_performed = clean_result
        .as_ref()
        .ok()
        .is_some_and(|result| result.mutation_not_performed_reason.is_some());
    // Verify the real delta even when clearing is interrupted or reports an error.
    let after = provider.scan(&CancellationToken::default());
    let (cleaned, saved) = match after {
        Ok(after) => {
            let delta = if before.inaccessible_bins > 0 || after.inaccessible_bins > 0 {
                summary.partial(format!(
                    "回收站清理前后有目录无法访问（清理前 {} 个，清理后 {} 个），无法核验总差值。",
                    before.inaccessible_bins, after.inaccessible_bins
                ));
                (0, 0)
            } else if mutation_not_performed {
                (0, 0)
            } else {
                let cleaned = found.saturating_sub(after.item_count);
                let saved = before
                    .total_size_bytes
                    .saturating_sub(after.total_size_bytes);
                (cleaned, saved)
            };
            if after.item_count > 0 {
                summary.partial(format!("回收站仍有 {} 项未能清理。", after.item_count));
            }
            delta
        }
        Err(error) => {
            summary.partial(format!("清理后回收站复查失败：{error}"));
            (0, 0)
        }
    };
    match clean_result {
        Ok(result) => {
            if let Some(reason) = &result.mutation_not_performed_reason {
                summary.partial(format!("未执行回收站清空：{reason}"));
            }
            if keep_deletion_log && result.mutation_not_performed_reason.is_none() {
                if result.deletion_log_entries_unavailable > 0 {
                    summary.partial(format!(
                        "有 {} 项已删除回收站内容无法安全记录原始路径。",
                        result.deletion_log_entries_unavailable
                    ));
                }
                let timestamp = utc_timestamp(SystemTime::now());
                let records = result
                    .deleted_items
                    .iter()
                    .map(|item| DeletedFileRecord {
                        ts: timestamp.clone(),
                        path: item.path.clone(),
                        size: item.size_bytes,
                        category: "Recycle Bin".to_owned(),
                        origin: DeletionOrigin::Local,
                        truncated: None,
                    })
                    .collect::<Vec<_>>();
                if !records.is_empty() {
                    if let Err(error) = (context.record_deletions)(&records) {
                        summary.partial(format!("写入回收站删除明细失败：{error}"));
                    }
                }
            }
            if result.payloads_failed > 0 || result.inaccessible_bins > 0 {
                summary.partial(format!(
                    "回收站清理有 {} 项失败，{} 个目录无法访问。",
                    result.payloads_failed, result.inaccessible_bins
                ));
            }
            if result.cancelled {
                summary.partial("回收站清理已中断；已完成部分已计入历史。".to_owned());
            }
        }
        Err(error) => summary.partial(format!("清空回收站失败：{error}")),
    }
    summary.add_total(task, "回收站", found, cleaned, saved);
    Ok(())
}

fn run_driver_update_task(
    task: KuduScheduleTaskType,
    trigger: &KuduScheduleRunTrigger,
    runtime: &dyn KuduScheduleRuntimeProvider,
    driver_manager: &dyn KuduDriverManagerProvider,
    cancellation: &CancellationToken,
    summary: &mut RunSummary,
) -> Result<(), String> {
    let scan = driver_manager.scan_updates(&|_| {})?;
    let found = scan.updates.len() as u64;
    if found == 0 {
        return Ok(());
    }

    if !trigger.auto_apply {
        summary.add_total(task, "驱动更新", found, 0, 0);
        return Ok(());
    }

    // The outer runner authorizes before this scan; recheck immediately before installing
    // because schedule conditions or its definition may have changed while Windows Update ran.
    if let Err(error) = authorize(runtime, trigger) {
        if error.starts_with("计划条件") {
            return Err(error);
        }
        summary.partial(format!("驱动更新安装授权检查失败：{error}"));
        summary.add_total(task, "驱动更新", found, 0, 0);
        return Ok(());
    }
    if cancellation.is_cancelled() {
        return Err("驱动更新已中断。".to_owned());
    }
    let request = KuduDriverApplyRequest {
        // A schedule with autoApply enabled is the user's explicit consent for these scanned
        // update IDs. Stale package removal is deliberately excluded from scheduled installs.
        confirmed: true,
        update_ids: scheduled_driver_update_ids(trigger.auto_apply, &scan.updates),
        stale_published_names: Vec::new(),
    };
    match driver_manager.apply(&request, &|_| {}) {
        Ok(result) => {
            if result.failed > 0 {
                summary.partial(format!("{} 项驱动更新安装失败。", result.failed));
            }
            summary.add_total(task, "驱动更新", found, result.installed as u64, 0);
        }
        Err(error) => {
            // Upstream records the scan's found count and zero installed items when the
            // install IPC throws, then continues with later scheduled tasks.
            summary.partial(format!("驱动更新安装失败：{error}"));
            summary.add_total(task, "驱动更新", found, 0, 0);
        }
    }
    Ok(())
}

fn scheduled_driver_update_ids(
    auto_apply: bool,
    updates: &[app_core::kudu_driver_manager::KuduDriverUpdate],
) -> Vec<String> {
    if !auto_apply {
        return Vec::new();
    }
    updates
        .iter()
        .map(|update| update.update_id.clone())
        .collect()
}

fn run_file_cleaner_task(
    task: KuduScheduleTaskType,
    trigger: &KuduScheduleRunTrigger,
    runtime: &dyn KuduScheduleRuntimeProvider,
    cleaner: &dyn KuduSystemCleanerProvider,
    history: &dyn KuduHistoryProvider,
    cancellation: &CancellationToken,
    summary: &mut RunSummary,
) -> Result<(), String> {
    let scan = cleaner.scan(cancellation, &|_| {})?;
    if task == KuduScheduleTaskType::CleanerSystem && !scan.managed_actions.is_empty() {
        summary.partial(format!(
            "{} 项系统托管维护动作未纳入计划任务执行。",
            scan.managed_actions.len()
        ));
    }
    let selected_scope = trigger
        .cleaner_subcategories
        .as_ref()
        .and_then(|items| items.get(&task));
    let targets = scan
        .targets
        .iter()
        .filter(|target| {
            cleaner_target_matches_scope(
                task,
                &target.subcategory,
                selected_scope.map(Vec::as_slice),
            )
        })
        .collect::<Vec<_>>();
    let discovered = targets
        .iter()
        .flat_map(|target| &target.items)
        .cloned()
        .collect::<Vec<_>>();
    let found = discovered.len();
    let selected = discovered
        .iter()
        .filter(|item| item.selected)
        .cloned()
        .collect::<Vec<_>>();
    let mut cleaned = 0_u64;
    let mut saved = 0_u64;
    if trigger.auto_apply && !selected.is_empty() {
        authorize(runtime, trigger)?;
        if cancellation.is_cancelled() {
            return Err("任务已中断。".to_owned());
        }
        let ids = selected
            .iter()
            .map(|item| item.id.clone())
            .collect::<Vec<_>>();
        let started_at = SystemTime::now();
        let close_browsers =
            app_platform_windows::load_kudu_close_browsers_before_clean().unwrap_or(false);
        let execution = cleaner.recycle_selected(
            &scan.scan_id,
            &ids,
            KUDU_SYSTEM_CLEANER_DELETE_CONFIRMATION,
            close_browsers,
        )?;
        cleaned = execution.recycled_ids.len() as u64;
        saved = execution.bytes_recovered;
        if !execution.failed.is_empty() {
            summary.partial(format!("{} 项文件未能移入回收站。", execution.failed.len()));
        }
        let receipt = app_core::kudu_cleanup_receipt::new_cleanup_receipt(
            &selected, &execution, found, None, started_at,
        );
        if let Err(error) = history.record_cleanup_receipt(receipt) {
            summary.partial(format!("写入清理收据失败：{error}"));
        }
    }
    let label = match task {
        KuduScheduleTaskType::CleanerSystem => "系统清理",
        KuduScheduleTaskType::CleanerBrowsers => "浏览器清理",
        KuduScheduleTaskType::CleanerApps => "应用缓存清理",
        KuduScheduleTaskType::CleanerGaming => "游戏缓存清理",
        _ => "清理",
    };
    summary.add_total(task, label, found as u64, cleaned, saved);
    Ok(())
}

fn cleaner_target_matches_scope(
    task: KuduScheduleTaskType,
    subcategory: &str,
    selected_scope: Option<&[String]>,
) -> bool {
    if !app_platform_windows::kudu_schedule_cleaner_subcategory_matches(task, subcategory) {
        return false;
    }
    selected_scope.map_or(true, |scope| {
        scope.iter().any(|name| {
            name == subcategory
                || task == KuduScheduleTaskType::CleanerApps
                    && subcategory
                        .strip_prefix("应用缓存：")
                        .is_some_and(|app_name| app_name == name)
                || task == KuduScheduleTaskType::CleanerGaming
                    && subcategory
                        .strip_prefix("游戏启动器：")
                        .is_some_and(|game_name| game_name == name)
        })
    })
}

fn run_database_task(
    task: KuduScheduleTaskType,
    trigger: &KuduScheduleRunTrigger,
    runtime: &dyn KuduScheduleRuntimeProvider,
    cancellation: &CancellationToken,
    summary: &mut RunSummary,
) -> Result<(), String> {
    let targets = app_platform_windows::discover_kudu_database_actions(cancellation)?;
    let selected_scope = trigger
        .cleaner_subcategories
        .as_ref()
        .and_then(|items| items.get(&task));
    let targets = targets
        .into_iter()
        .filter(|target| {
            selected_scope.map_or(true, |scope| {
                scope.iter().any(|name| {
                    target.subcategory == *name
                        || target
                            .subcategory
                            .strip_prefix(name)
                            .is_some_and(|suffix| suffix.starts_with(" — "))
                })
            })
        })
        .collect::<Vec<_>>();
    let found = targets.len() as u64;
    let mut optimized = 0_u64;
    let mut saved = 0_u64;
    if trigger.auto_apply {
        for target in &targets {
            authorize(runtime, trigger)?;
            if cancellation.is_cancelled() {
                return Err("数据库维护已中断。".to_owned());
            }
            match app_platform_windows::optimize_kudu_database(target, cancellation) {
                Ok(bytes) => {
                    optimized = optimized.saturating_add(1);
                    saved = saved.saturating_add(bytes);
                }
                Err(error) => summary.partial(format!("数据库优化失败：{error}")),
            }
        }
    }
    summary.add_total(task, "数据库优化", found, optimized, saved);
    Ok(())
}

fn run_registry_task(
    task: KuduScheduleTaskType,
    trigger: &KuduScheduleRunTrigger,
    runtime: &dyn KuduScheduleRuntimeProvider,
    cleaner: &dyn KuduRegistryCleanerProvider,
    cancellation: &CancellationToken,
    summary: &mut RunSummary,
) -> Result<(), String> {
    if !cleaner.is_available() {
        return Err("注册表清理仅支持 Windows。".to_owned());
    }
    let entries = cleaner.scan()?;
    let found = entries.len() as u64;
    let selected = entries
        .iter()
        .filter(|entry| entry.selected)
        .collect::<Vec<_>>();
    let mut fixed = 0_u64;
    if trigger.auto_apply && !selected.is_empty() {
        authorize(runtime, trigger)?;
        if cancellation.is_cancelled() {
            cleaner.cancel_fix();
            return Err("注册表修复已中断。".to_owned());
        }
        let ids = selected
            .iter()
            .map(|entry| entry.id.clone())
            .collect::<Vec<_>>();
        let result = cleaner.fix(&ids, &mut |_, _, _| {})?;
        fixed = result.fixed as u64;
        if result.failed > 0 {
            summary.partial(format!("{} 项注册表候选修复失败。", result.failed));
        }
    }
    summary.add_total(task, "注册表", found, fixed, 0);
    Ok(())
}

fn run_software_update_task(
    task: KuduScheduleTaskType,
    trigger: &KuduScheduleRunTrigger,
    runtime: &dyn KuduScheduleRuntimeProvider,
    updater: &dyn KuduSoftwareUpdaterProvider,
    settings: &dyn app_core::kudu_config::KuduSettingsProvider,
    cancellation: &CancellationToken,
    summary: &mut RunSummary,
) -> Result<(), String> {
    let preferences = load_software_preferences(settings)?;
    let managers = preferences.normalized_windows_managers();
    let check = updater
        .check_for_updates(&managers, cancellation)
        .map_err(|error| error.to_string())?;
    let available = check
        .apps
        .iter()
        .filter(|app| !preferences.is_ignored(app))
        .collect::<Vec<_>>();
    let found = available.len() as u64;
    let mut updated = 0_u64;
    if trigger.auto_apply && !available.is_empty() {
        authorize(runtime, trigger)?;
        if cancellation.is_cancelled() {
            return Err("软件更新已中断。".to_owned());
        }
        let requests = available
            .iter()
            .map(|app| SoftwareUpdateRequestItem {
                id: app.id.clone(),
                source: app.source.clone(),
            })
            .collect::<Vec<_>>();
        let result = updater
            .update_selected(&requests, cancellation, &mut |_| {})
            .map_err(|error| error.to_string())?;
        updated = result.succeeded as u64;
        if result.failed > 0
            || !check
                .managers
                .iter()
                .all(|manager| manager.available || manager.error.is_none())
        {
            summary.partial(format!(
                "软件更新失败 {} 项，或部分包管理器不可用。",
                result.failed
            ));
        }
    } else if check.managers.iter().any(|manager| manager.error.is_some()) {
        summary.partial("部分包管理器检查失败。".to_owned());
    }
    summary.add_total(task, "软件更新", found, updated, 0);
    Ok(())
}

fn load_software_preferences(
    settings: &dyn app_core::kudu_config::KuduSettingsProvider,
) -> Result<SoftwareUpdaterPreferences, String> {
    let locale = settings.system_locale();
    let settings = app_core::kudu_config::resolve_settings_for_locale(
        settings.read_config()?,
        locale.as_deref(),
    )?;
    let managers = settings
        .get("windowsPackageManagers")
        .and_then(serde_json::Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(serde_json::Value::as_str)
                .filter_map(SoftwarePackageManager::parse)
                .filter(|manager| manager.is_windows_manager())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let ignored_ids = settings
        .get("ignoredSoftwareUpdates")
        .and_then(serde_json::Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(serde_json::Value::as_str)
                .filter(|value| !value.is_empty() && value.len() <= 2048)
                .take(10_000)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Ok(SoftwareUpdaterPreferences {
        enabled_managers: if managers.is_empty() {
            WINDOWS_SOFTWARE_MANAGERS.to_vec()
        } else {
            managers
        },
        ignored_ids,
    })
}

fn authorize(
    runtime: &dyn KuduScheduleRuntimeProvider,
    trigger: &KuduScheduleRunTrigger,
) -> Result<(), String> {
    let authorization = runtime.authorize_step(&trigger.schedule_id, &trigger.run_id)?;
    if authorization.allowed {
        Ok(())
    } else {
        Err(format!(
            "计划条件不再满足或定义已变更：{:?}。",
            authorization.reason
        ))
    }
}

fn utc_timestamp(time: SystemTime) -> String {
    let elapsed = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let days = (elapsed.as_secs() / 86_400) as i64;
    let seconds = elapsed.as_secs() % 86_400;
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        seconds / 3_600,
        seconds % 3_600 / 60,
        seconds % 60,
        elapsed.subsec_millis()
    )
}

#[cfg(test)]
mod tests {
    use super::{
        authorize, cleaner_target_matches_scope, run_driver_update_task, run_recycle_bin_task,
        RecycleBinTaskContext, RunSummary,
    };
    use app_core::cancellation::CancellationToken;
    use app_core::kudu_driver_manager::{
        KuduDriverActionResult, KuduDriverApplyRequest, KuduDriverIgnoreResult,
        KuduDriverManagerProvider, KuduDriverPackage, KuduDriverProgress, KuduDriverRestoreRequest,
        KuduDriverScanResult, KuduDriverUpdate, KuduDriverUpdateScanResult,
    };
    use app_core::kudu_history::{DeletedFileRecord, DeletionOrigin};
    use app_core::kudu_recycle_bin::{
        KuduRecycleBinCleanRequest, KuduRecycleBinCleanResult, KuduRecycleBinDeletedItem,
        KuduRecycleBinProvider, KuduRecycleBinStats,
    };
    use app_core::kudu_schedule::{
        KuduScheduleAuthorization, KuduScheduleCompletionStatus, KuduScheduleRunTrigger,
        KuduScheduleRuntime, KuduScheduleRuntimeProvider, KuduScheduleTaskType as Task,
    };
    use serde_json::{json, Value};
    use std::sync::{Arc, Mutex};
    use std::{collections::VecDeque, time::Duration};

    struct FakeSettings(Value);

    impl app_core::kudu_config::KuduSettingsProvider for FakeSettings {
        fn system_locale(&self) -> Option<String> {
            None
        }

        fn read_config(&self) -> Result<Option<Value>, String> {
            Ok(Some(self.0.clone()))
        }

        fn write_config(&self, _config: &Value) -> Result<(), String> {
            Ok(())
        }
    }

    struct SequenceSettings(Mutex<VecDeque<Result<Option<Value>, String>>>);

    impl app_core::kudu_config::KuduSettingsProvider for SequenceSettings {
        fn system_locale(&self) -> Option<String> {
            None
        }

        fn read_config(&self) -> Result<Option<Value>, String> {
            self.0
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| Err("fake settings config missing".to_owned()))
        }

        fn write_config(&self, _config: &Value) -> Result<(), String> {
            Ok(())
        }
    }

    struct FakeRecycleBinProvider {
        events: Arc<Mutex<Vec<&'static str>>>,
        scans: Mutex<VecDeque<Result<KuduRecycleBinStats, String>>>,
        clean_result: Result<KuduRecycleBinCleanResult, String>,
        request: Mutex<Option<KuduRecycleBinCleanRequest>>,
    }

    impl KuduRecycleBinProvider for FakeRecycleBinProvider {
        fn scan(&self, _cancellation: &CancellationToken) -> Result<KuduRecycleBinStats, String> {
            self.events.lock().unwrap().push("scan");
            self.scans
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| Err("fake recycle bin scan result missing".to_owned()))
        }

        fn empty(
            &self,
            request: &KuduRecycleBinCleanRequest,
            _cancellation: &CancellationToken,
        ) -> Result<KuduRecycleBinCleanResult, String> {
            self.events.lock().unwrap().push("empty");
            *self.request.lock().unwrap() = Some(*request);
            self.clean_result.clone()
        }
    }

    fn recycle_settings(protect: bool) -> FakeSettings {
        recycle_settings_with_log(protect, false)
    }

    fn recycle_settings_with_log(protect: bool, keep_deletion_log: bool) -> FakeSettings {
        FakeSettings(json!({
            "settings": { "cleaner": {
                "protectRecycleBin": protect,
                "keepDeletionLog": keep_deletion_log
            } }
        }))
    }

    fn recycle_settings_value(protect: Value) -> Value {
        json!({
            "settings": { "cleaner": {
                "protectRecycleBin": protect,
                "keepDeletionLog": false
            } }
        })
    }

    fn ignore_deletion_records(_records: &[DeletedFileRecord]) -> Result<(), String> {
        Ok(())
    }

    fn recycle_task_context<'a>(
        runtime: &'a dyn KuduScheduleRuntimeProvider,
        provider: &'a dyn KuduRecycleBinProvider,
        settings: &'a dyn app_core::kudu_config::KuduSettingsProvider,
        cancellation: &CancellationToken,
    ) -> RecycleBinTaskContext<'a> {
        RecycleBinTaskContext {
            runtime,
            provider,
            settings,
            record_deletions: &ignore_deletion_records,
            cancellation: cancellation.clone(),
        }
    }

    struct FakeScheduleRuntime {
        events: Arc<Mutex<Vec<&'static str>>>,
    }

    impl KuduScheduleRuntimeProvider for FakeScheduleRuntime {
        fn runtime(&self) -> Result<Vec<KuduScheduleRuntime>, String> {
            Ok(Vec::new())
        }

        fn run_now(&self, _schedule_id: &str) -> Result<Option<KuduScheduleRuntime>, String> {
            Ok(None)
        }

        fn take_pending_triggers(&self) -> Result<Vec<KuduScheduleRunTrigger>, String> {
            Ok(Vec::new())
        }

        fn acknowledge(&self, _schedule_id: &str, _run_id: &str) -> Result<bool, String> {
            Ok(true)
        }

        fn authorize_step(
            &self,
            _schedule_id: &str,
            _run_id: &str,
        ) -> Result<KuduScheduleAuthorization, String> {
            self.events.lock().unwrap().push("authorize");
            Ok(KuduScheduleAuthorization {
                allowed: true,
                reason: None,
            })
        }

        fn complete(
            &self,
            _schedule_id: &str,
            _run_id: &str,
            _status: KuduScheduleCompletionStatus,
        ) -> Result<(), String> {
            Ok(())
        }
    }

    struct FakeDriverManager {
        events: Arc<Mutex<Vec<&'static str>>>,
        updates: Vec<KuduDriverUpdate>,
        applied_request: Mutex<Option<KuduDriverApplyRequest>>,
    }

    impl KuduDriverManagerProvider for FakeDriverManager {
        fn scan_packages(
            &self,
            _progress: &dyn Fn(KuduDriverProgress),
        ) -> Result<KuduDriverScanResult, String> {
            Ok(KuduDriverScanResult {
                packages: Vec::<KuduDriverPackage>::new(),
                total_stale_size: 0,
                total_stale_count: 0,
                total_current_count: 0,
                enumeration_mode: app_core::kudu_driver_manager::KuduDriverEnumerationMode::Unknown,
            })
        }

        fn scan_updates(
            &self,
            _progress: &dyn Fn(KuduDriverProgress),
        ) -> Result<KuduDriverUpdateScanResult, String> {
            self.events.lock().unwrap().push("scan");
            Ok(KuduDriverUpdateScanResult {
                total_available: self.updates.len(),
                updates: self.updates.clone(),
                ignored_updates: Vec::new(),
                scan_duration_ms: 0,
                updates_disabled: false,
            })
        }

        fn set_update_ignored(
            &self,
            _update_id: &str,
            _ignored: bool,
        ) -> Result<KuduDriverIgnoreResult, String> {
            Ok(KuduDriverIgnoreResult {
                windows_update_hidden: false,
                error: None,
            })
        }

        fn list_rollback_backups(&self) -> Result<Vec<String>, String> {
            Ok(Vec::new())
        }

        fn apply(
            &self,
            request: &KuduDriverApplyRequest,
            _progress: &dyn Fn(KuduDriverProgress),
        ) -> Result<KuduDriverActionResult, String> {
            self.events.lock().unwrap().push("apply");
            *self.applied_request.lock().unwrap() = Some(request.clone());
            Ok(KuduDriverActionResult {
                installed: request.update_ids.len(),
                removed: 0,
                failed: 0,
                reboot_required: false,
                space_recovered: 0,
                space_recovered_complete: true,
                rollback_backups: Vec::new(),
                errors: Vec::new(),
            })
        }

        fn restore_exported_driver(
            &self,
            _request: &KuduDriverRestoreRequest,
            _progress: &dyn Fn(KuduDriverProgress),
        ) -> Result<KuduDriverActionResult, String> {
            Ok(KuduDriverActionResult {
                installed: 0,
                removed: 0,
                failed: 0,
                reboot_required: false,
                space_recovered: 0,
                space_recovered_complete: true,
                rollback_backups: Vec::new(),
                errors: Vec::new(),
            })
        }
    }

    fn fake_update(row_id: &str, update_id: &str) -> KuduDriverUpdate {
        KuduDriverUpdate {
            id: row_id.to_owned(),
            update_id: update_id.to_owned(),
            device_name: "Test device".to_owned(),
            device_id: "test-device-id".to_owned(),
            class_name: "System".to_owned(),
            current_version: "1.0".to_owned(),
            current_date: "2026-01-01".to_owned(),
            available_version: "2.0".to_owned(),
            available_date: "2026-02-01".to_owned(),
            provider: "Test provider".to_owned(),
            update_title: "Test driver update".to_owned(),
            download_size: "1 MB".to_owned(),
            selected: false,
            is_hidden: false,
        }
    }

    fn trigger(auto_apply: bool) -> KuduScheduleRunTrigger {
        KuduScheduleRunTrigger {
            schedule_id: "schedule-1".to_owned(),
            run_id: "run-1".to_owned(),
            schedule_name: "Scheduled driver updates".to_owned(),
            scheduled: true,
            tasks: vec![Task::Drivers],
            auto_apply,
            cleaner_subcategories: None,
        }
    }

    fn recycle_trigger(auto_apply: bool) -> KuduScheduleRunTrigger {
        KuduScheduleRunTrigger {
            schedule_id: "schedule-1".to_owned(),
            run_id: "run-1".to_owned(),
            schedule_name: "Scheduled recycle bin clean".to_owned(),
            scheduled: true,
            tasks: vec![Task::CleanerRecycleBin],
            auto_apply,
            cleaner_subcategories: None,
        }
    }

    #[test]
    fn recycle_bin_schedule_without_auto_apply_only_scans_and_records_found_totals() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let runtime = FakeScheduleRuntime {
            events: Arc::clone(&events),
        };
        let provider = FakeRecycleBinProvider {
            events: Arc::clone(&events),
            scans: Mutex::new(VecDeque::from([Ok(KuduRecycleBinStats {
                item_count: 4,
                total_size_bytes: 1200,
                inaccessible_bins: 0,
            })])),
            clean_result: Ok(KuduRecycleBinCleanResult::default()),
            request: Mutex::new(None),
        };
        let settings = recycle_settings(false);
        let trigger = recycle_trigger(false);
        let mut summary = RunSummary::new();
        let context = recycle_task_context(
            &runtime,
            &provider,
            &settings,
            &CancellationToken::default(),
        );

        authorize(&runtime, &trigger).unwrap();
        run_recycle_bin_task(Task::CleanerRecycleBin, &trigger, &context, &mut summary).unwrap();

        assert_eq!(*events.lock().unwrap(), vec!["authorize", "scan"]);
        assert!(provider.request.lock().unwrap().is_none());
        assert_eq!(summary.totals[0].found, 4);
        assert_eq!(summary.totals[0].cleaned, 0);
        assert_eq!(summary.totals[0].saved, 0);
        assert_eq!(
            summary
                .history_entry(&trigger, Duration::ZERO)
                .total_space_saved,
            0
        );
    }

    #[test]
    fn recycle_bin_auto_apply_reauthorizes_and_records_verified_partial_deltas() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let runtime = FakeScheduleRuntime {
            events: Arc::clone(&events),
        };
        let provider = FakeRecycleBinProvider {
            events: Arc::clone(&events),
            scans: Mutex::new(VecDeque::from([
                Ok(KuduRecycleBinStats {
                    item_count: 5,
                    total_size_bytes: 1000,
                    inaccessible_bins: 0,
                }),
                Ok(KuduRecycleBinStats {
                    item_count: 2,
                    total_size_bytes: 280,
                    inaccessible_bins: 0,
                }),
            ])),
            clean_result: Ok(KuduRecycleBinCleanResult {
                payloads_found: 5,
                payloads_deleted: 3,
                payloads_failed: 2,
                ..KuduRecycleBinCleanResult::default()
            }),
            request: Mutex::new(None),
        };
        let settings = recycle_settings(false);
        let trigger = recycle_trigger(true);
        let mut summary = RunSummary::new();
        let context = recycle_task_context(
            &runtime,
            &provider,
            &settings,
            &CancellationToken::default(),
        );

        authorize(&runtime, &trigger).unwrap();
        run_recycle_bin_task(Task::CleanerRecycleBin, &trigger, &context, &mut summary).unwrap();

        assert_eq!(
            *events.lock().unwrap(),
            vec!["authorize", "scan", "authorize", "empty", "scan"]
        );
        assert_eq!(
            *provider.request.lock().unwrap(),
            Some(KuduRecycleBinCleanRequest {
                schedule_auto_apply: true,
                record_deletions: false,
            })
        );
        assert_eq!(summary.totals[0].found, 5);
        assert_eq!(summary.totals[0].cleaned, 3);
        assert_eq!(summary.totals[0].saved, 720);
        assert_eq!(summary.status, KuduScheduleCompletionStatus::Partial);
        let history = summary.history_entry(&trigger, Duration::ZERO);
        assert_eq!(history.total_items_found, 5);
        assert_eq!(history.total_items_cleaned, 3);
        assert_eq!(history.total_items_skipped, 2);
        assert_eq!(history.total_space_saved, 720);
    }

    #[test]
    fn recycle_bin_delta_is_not_reported_when_either_scan_has_inaccessible_bins() {
        for (before_inaccessible, after_inaccessible) in [(0, 1), (1, 0)] {
            let events = Arc::new(Mutex::new(Vec::new()));
            let runtime = FakeScheduleRuntime {
                events: Arc::clone(&events),
            };
            let provider = FakeRecycleBinProvider {
                events: Arc::clone(&events),
                scans: Mutex::new(VecDeque::from([
                    Ok(KuduRecycleBinStats {
                        item_count: 5,
                        total_size_bytes: 1000,
                        inaccessible_bins: before_inaccessible,
                    }),
                    Ok(KuduRecycleBinStats {
                        item_count: 2,
                        total_size_bytes: 280,
                        inaccessible_bins: after_inaccessible,
                    }),
                ])),
                clean_result: Ok(KuduRecycleBinCleanResult {
                    payloads_found: 5,
                    payloads_deleted: 3,
                    ..KuduRecycleBinCleanResult::default()
                }),
                request: Mutex::new(None),
            };
            let settings = recycle_settings(false);
            let trigger = recycle_trigger(true);
            let cancellation = CancellationToken::default();
            let context = recycle_task_context(&runtime, &provider, &settings, &cancellation);
            let mut summary = RunSummary::new();

            authorize(&runtime, &trigger).unwrap();
            run_recycle_bin_task(Task::CleanerRecycleBin, &trigger, &context, &mut summary)
                .unwrap();

            assert_eq!(summary.totals[0].found, 5);
            assert_eq!(summary.totals[0].cleaned, 0);
            assert_eq!(summary.totals[0].saved, 0);
            assert_eq!(summary.status, KuduScheduleCompletionStatus::Partial);
            let history = summary.history_entry(&trigger, Duration::ZERO);
            assert_eq!(history.total_items_cleaned, 0);
            assert_eq!(history.total_space_saved, 0);
        }
    }

    #[test]
    fn recycle_bin_refusal_before_mutation_never_counts_scan_delta() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let runtime = FakeScheduleRuntime {
            events: Arc::clone(&events),
        };
        let provider = FakeRecycleBinProvider {
            events: Arc::clone(&events),
            scans: Mutex::new(VecDeque::from([
                Ok(KuduRecycleBinStats {
                    item_count: 5,
                    total_size_bytes: 1000,
                    inaccessible_bins: 0,
                }),
                Ok(KuduRecycleBinStats {
                    item_count: 2,
                    total_size_bytes: 280,
                    inaccessible_bins: 0,
                }),
            ])),
            clean_result: Ok(KuduRecycleBinCleanResult {
                mutation_not_performed_reason: Some("安全策略拒绝 mutation".to_owned()),
                ..KuduRecycleBinCleanResult::default()
            }),
            request: Mutex::new(None),
        };
        let settings = recycle_settings(false);
        let trigger = recycle_trigger(true);
        let cancellation = CancellationToken::default();
        let context = recycle_task_context(&runtime, &provider, &settings, &cancellation);
        let mut summary = RunSummary::new();

        authorize(&runtime, &trigger).unwrap();
        run_recycle_bin_task(Task::CleanerRecycleBin, &trigger, &context, &mut summary).unwrap();

        assert_eq!(summary.totals[0].cleaned, 0);
        assert_eq!(summary.totals[0].saved, 0);
        assert_eq!(summary.status, KuduScheduleCompletionStatus::Partial);
    }

    #[test]
    fn recycle_bin_auto_apply_honors_optional_deletion_log_setting() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let runtime = FakeScheduleRuntime {
            events: Arc::clone(&events),
        };
        let provider = FakeRecycleBinProvider {
            events: Arc::clone(&events),
            scans: Mutex::new(VecDeque::from([
                Ok(KuduRecycleBinStats {
                    item_count: 1,
                    total_size_bytes: 42,
                    inaccessible_bins: 0,
                }),
                Ok(KuduRecycleBinStats::default()),
            ])),
            clean_result: Ok(KuduRecycleBinCleanResult {
                payloads_found: 1,
                payloads_deleted: 1,
                deleted_items: vec![KuduRecycleBinDeletedItem {
                    path: r"C:\Users\test\deleted.txt".to_owned(),
                    size_bytes: 42,
                }],
                ..KuduRecycleBinCleanResult::default()
            }),
            request: Mutex::new(None),
        };
        let settings = recycle_settings_with_log(false, true);
        let trigger = recycle_trigger(true);
        let logged = Arc::new(Mutex::new(Vec::new()));
        let logged_records = Arc::clone(&logged);
        let write_deletions = move |records: &[DeletedFileRecord]| {
            logged_records.lock().unwrap().extend_from_slice(records);
            Ok(())
        };
        let mut summary = RunSummary::new();
        let context = RecycleBinTaskContext {
            runtime: &runtime,
            provider: &provider,
            settings: &settings,
            record_deletions: &write_deletions,
            cancellation: CancellationToken::default(),
        };

        authorize(&runtime, &trigger).unwrap();
        run_recycle_bin_task(Task::CleanerRecycleBin, &trigger, &context, &mut summary).unwrap();

        assert_eq!(
            *provider.request.lock().unwrap(),
            Some(KuduRecycleBinCleanRequest {
                schedule_auto_apply: true,
                record_deletions: true,
            })
        );
        let records = logged.lock().unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].path, r"C:\Users\test\deleted.txt");
        assert_eq!(records[0].category, "Recycle Bin");
        assert_eq!(records[0].size, 42);
        assert_eq!(records[0].origin, DeletionOrigin::Local);
        assert_eq!(summary.status, KuduScheduleCompletionStatus::Success);
    }

    #[test]
    fn recycle_bin_protection_enabled_during_scan_prevents_emptying() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let runtime = FakeScheduleRuntime {
            events: Arc::clone(&events),
        };
        let provider = FakeRecycleBinProvider {
            events: Arc::clone(&events),
            scans: Mutex::new(VecDeque::from([Ok(KuduRecycleBinStats {
                item_count: 3,
                total_size_bytes: 500,
                inaccessible_bins: 0,
            })])),
            clean_result: Ok(KuduRecycleBinCleanResult::default()),
            request: Mutex::new(None),
        };
        let settings = SequenceSettings(Mutex::new(VecDeque::from([
            Ok(Some(recycle_settings_value(json!(false)))),
            Ok(Some(recycle_settings_value(json!(true)))),
        ])));
        let trigger = recycle_trigger(true);
        let mut summary = RunSummary::new();
        let context = recycle_task_context(
            &runtime,
            &provider,
            &settings,
            &CancellationToken::default(),
        );

        authorize(&runtime, &trigger).unwrap();
        run_recycle_bin_task(Task::CleanerRecycleBin, &trigger, &context, &mut summary).unwrap();

        assert_eq!(
            *events.lock().unwrap(),
            vec!["authorize", "scan", "authorize"]
        );
        assert!(provider.request.lock().unwrap().is_none());
        assert_eq!(summary.totals[0].found, 3);
        assert_eq!(summary.totals[0].cleaned, 0);
        assert_eq!(summary.totals[0].saved, 0);
        assert_eq!(summary.status, KuduScheduleCompletionStatus::Partial);
    }

    #[test]
    fn invalid_recycle_bin_protection_setting_fails_closed_before_emptying() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let runtime = FakeScheduleRuntime {
            events: Arc::clone(&events),
        };
        let provider = FakeRecycleBinProvider {
            events: Arc::clone(&events),
            scans: Mutex::new(VecDeque::from([Ok(KuduRecycleBinStats {
                item_count: 2,
                total_size_bytes: 100,
                inaccessible_bins: 0,
            })])),
            clean_result: Ok(KuduRecycleBinCleanResult::default()),
            request: Mutex::new(None),
        };
        let settings = SequenceSettings(Mutex::new(VecDeque::from([
            Ok(Some(recycle_settings_value(json!(false)))),
            Ok(Some(recycle_settings_value(json!("false")))),
        ])));
        let trigger = recycle_trigger(true);
        let mut summary = RunSummary::new();
        let context = recycle_task_context(
            &runtime,
            &provider,
            &settings,
            &CancellationToken::default(),
        );

        authorize(&runtime, &trigger).unwrap();
        run_recycle_bin_task(Task::CleanerRecycleBin, &trigger, &context, &mut summary).unwrap();

        assert_eq!(
            *events.lock().unwrap(),
            vec!["authorize", "scan", "authorize"]
        );
        assert!(provider.request.lock().unwrap().is_none());
        assert_eq!(summary.totals[0].found, 2);
        assert_eq!(summary.totals[0].cleaned, 0);
        assert_eq!(summary.status, KuduScheduleCompletionStatus::Partial);
    }

    #[test]
    fn recycle_bin_protection_setting_skips_the_task_without_scanning() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let runtime = FakeScheduleRuntime {
            events: Arc::clone(&events),
        };
        let provider = FakeRecycleBinProvider {
            events: Arc::clone(&events),
            scans: Mutex::new(VecDeque::new()),
            clean_result: Ok(KuduRecycleBinCleanResult::default()),
            request: Mutex::new(None),
        };
        let settings = recycle_settings(true);
        let trigger = recycle_trigger(true);
        let mut summary = RunSummary::new();
        summary.started_tasks.push(Task::CleanerRecycleBin);
        let context = recycle_task_context(
            &runtime,
            &provider,
            &settings,
            &CancellationToken::default(),
        );

        authorize(&runtime, &trigger).unwrap();
        run_recycle_bin_task(Task::CleanerRecycleBin, &trigger, &context, &mut summary).unwrap();

        assert_eq!(*events.lock().unwrap(), vec!["authorize"]);
        assert!(summary.totals.is_empty());
        assert!(summary.started_tasks.is_empty());
    }

    #[test]
    fn cancelled_recycle_bin_task_does_not_scan_or_empty() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let runtime = FakeScheduleRuntime {
            events: Arc::clone(&events),
        };
        let provider = FakeRecycleBinProvider {
            events: Arc::clone(&events),
            scans: Mutex::new(VecDeque::new()),
            clean_result: Ok(KuduRecycleBinCleanResult::default()),
            request: Mutex::new(None),
        };
        let settings = recycle_settings(false);
        let trigger = recycle_trigger(true);
        let cancellation = CancellationToken::default();
        cancellation.cancel();
        let mut summary = RunSummary::new();
        let context = recycle_task_context(&runtime, &provider, &settings, &cancellation);

        assert!(
            run_recycle_bin_task(Task::CleanerRecycleBin, &trigger, &context, &mut summary,)
                .is_err()
        );
        assert!(events.lock().unwrap().is_empty());
    }

    #[test]
    fn selected_scopes_keep_legacy_app_names_and_exact_cleaner_categories() {
        let app_scope = ["Discord".to_owned()];
        assert!(cleaner_target_matches_scope(
            Task::CleanerApps,
            "应用缓存：Discord",
            Some(&app_scope)
        ));
        assert!(!cleaner_target_matches_scope(
            Task::CleanerApps,
            "应用缓存：Slack",
            Some(&app_scope)
        ));

        let system_scope = ["Windows Logs".to_owned()];
        assert!(cleaner_target_matches_scope(
            Task::CleanerSystem,
            "Windows Logs",
            Some(&system_scope)
        ));
        assert!(!cleaner_target_matches_scope(
            Task::CleanerSystem,
            "Chrome - Default Cache",
            Some(&system_scope)
        ));

        let unrestricted = None;
        assert!(cleaner_target_matches_scope(
            Task::CleanerApps,
            "应用缓存：Slack",
            unrestricted
        ));
    }

    #[test]
    fn driver_schedule_without_auto_apply_only_scans() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let runtime = FakeScheduleRuntime {
            events: Arc::clone(&events),
        };
        let manager = FakeDriverManager {
            events: Arc::clone(&events),
            updates: vec![fake_update("row-1", "update-1")],
            applied_request: Mutex::new(None),
        };
        let trigger = trigger(false);
        let mut summary = RunSummary::new();

        authorize(&runtime, &trigger).unwrap();
        run_driver_update_task(
            Task::Drivers,
            &trigger,
            &runtime,
            &manager,
            &CancellationToken::default(),
            &mut summary,
        )
        .unwrap();

        assert_eq!(*events.lock().unwrap(), vec!["authorize", "scan"]);
        assert!(manager.applied_request.lock().unwrap().is_none());
        assert_eq!(summary.totals[0].found, 1);
        assert_eq!(summary.totals[0].cleaned, 0);
    }

    #[test]
    fn driver_schedule_auto_apply_reauthorizes_and_installs_only_scanned_update_ids() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let runtime = FakeScheduleRuntime {
            events: Arc::clone(&events),
        };
        let manager = FakeDriverManager {
            events: Arc::clone(&events),
            updates: vec![
                fake_update("row-1", "update-1"),
                fake_update("row-2", "update-2"),
            ],
            applied_request: Mutex::new(None),
        };
        let trigger = trigger(true);
        let mut summary = RunSummary::new();

        // The runner authorizes before entering each task; the task authorizes again before install.
        authorize(&runtime, &trigger).unwrap();
        run_driver_update_task(
            Task::Drivers,
            &trigger,
            &runtime,
            &manager,
            &CancellationToken::default(),
            &mut summary,
        )
        .unwrap();

        assert_eq!(
            *events.lock().unwrap(),
            vec!["authorize", "scan", "authorize", "apply"]
        );
        let request = manager.applied_request.lock().unwrap().clone().unwrap();
        assert!(request.confirmed);
        assert_eq!(
            request.update_ids,
            vec!["update-1".to_owned(), "update-2".to_owned()]
        );
        assert!(request.stale_published_names.is_empty());
        assert_eq!(summary.totals[0].found, 2);
        assert_eq!(summary.totals[0].cleaned, 2);
    }
}
