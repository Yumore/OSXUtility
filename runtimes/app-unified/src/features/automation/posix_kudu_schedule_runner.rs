use app_core::cancellation::CancellationToken;
use app_core::kudu_history::{
    HistoryCategory, HistoryEntryType, KuduScanHistoryStore, ScanHistoryEntry,
};
use app_core::kudu_schedule::{
    KuduScheduleCompletionStatus, KuduScheduleRunTrigger, KuduScheduleRuntimeProvider,
    KuduScheduleTaskType,
};
use app_core::kudu_system_cleaner::{
    validate_system_clean_scan, KuduSystemCleanScanResult, KuduSystemCleanerProvider,
};
use app_platform_posix::PosixKuduScheduleRuntimeProvider;
use eframe::egui;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub struct PosixKuduScheduleRunner {
    runtime: Arc<PosixKuduScheduleRuntimeProvider>,
    system_cleaner: Arc<dyn KuduSystemCleanerProvider>,
    history: Arc<dyn KuduScanHistoryStore>,
    busy: Arc<AtomicBool>,
    cancellation: Option<CancellationToken>,
    receiver: Option<Receiver<String>>,
    worker: Option<JoinHandle<()>>,
    logs: Vec<String>,
}

impl PosixKuduScheduleRunner {
    pub fn new(
        runtime: Arc<PosixKuduScheduleRuntimeProvider>,
        system_cleaner: Arc<dyn KuduSystemCleanerProvider>,
        history: Arc<dyn KuduScanHistoryStore>,
    ) -> Self {
        Self {
            runtime,
            system_cleaner,
            history,
            busy: Arc::new(AtomicBool::new(false)),
            cancellation: None,
            receiver: None,
            worker: None,
            logs: Vec::new(),
        }
    }

    pub fn is_busy(&self) -> bool {
        self.busy.load(Ordering::Acquire)
    }

    pub fn poll(&mut self, context: &egui::Context, host_busy: bool) {
        self.reap_finished_worker();
        if let Some(receiver) = &self.receiver {
            match receiver.try_recv() {
                Ok(message) => {
                    self.logs.push(message);
                    self.receiver = None;
                    self.cancellation = None;
                    self.reap_finished_worker();
                }
                Err(TryRecvError::Disconnected) => {
                    if !self
                        .cancellation
                        .as_ref()
                        .is_some_and(CancellationToken::is_cancelled)
                    {
                        self.logs
                            .push("POSIX Kudu 计划任务工作线程意外退出。".to_owned());
                    }
                    self.receiver = None;
                    self.cancellation = None;
                    self.busy.store(false, Ordering::Release);
                    self.reap_finished_worker();
                }
                Err(TryRecvError::Empty) => {}
            }
        }

        if self.is_busy() || self.worker.is_some() {
            context.request_repaint_after(Duration::from_millis(200));
            return;
        }

        let triggers = match self.runtime.take_pending_triggers() {
            Ok(triggers) => triggers,
            Err(error) => {
                self.logs
                    .push(format!("读取 POSIX Kudu 计划触发器失败：{error}"));
                context.request_repaint_after(Duration::from_secs(2));
                return;
            }
        };
        for trigger in triggers {
            if host_busy {
                match self.runtime.complete_run(
                    &trigger.schedule_id,
                    &trigger.run_id,
                    KuduScheduleCompletionStatus::Deferred,
                ) {
                    Ok(true) => self.logs.push(format!(
                        "计划 {} 因主程序任务繁忙而推迟。",
                        trigger.schedule_name
                    )),
                    Ok(false) => self.logs.push(format!(
                        "计划 {} 的触发器已失效，已忽略。",
                        trigger.schedule_name
                    )),
                    Err(error) => self
                        .logs
                        .push(format!("推迟计划 {} 失败：{error}", trigger.schedule_name)),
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
        }
    }

    pub fn wait_for_shutdown(&mut self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let Some(receiver) = self.receiver.take() else {
            return self.wait_for_worker_until(deadline);
        };
        match receiver.recv_timeout(timeout) {
            Ok(message) => self.logs.push(message),
            Err(RecvTimeoutError::Disconnected) => {
                if !self
                    .cancellation
                    .as_ref()
                    .is_some_and(CancellationToken::is_cancelled)
                {
                    self.logs
                        .push("POSIX Kudu 计划任务工作线程意外退出。".to_owned());
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                self.receiver = Some(receiver);
                return false;
            }
        }
        self.cancellation = None;
        self.wait_for_worker_until(deadline)
    }

    fn wait_for_worker_until(&mut self, deadline: Instant) -> bool {
        loop {
            let finished = self.worker.as_ref().is_none_or(JoinHandle::is_finished);
            if finished {
                self.reap_finished_worker();
                return self.worker.is_none();
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return false;
            }
            std::thread::sleep(remaining.min(Duration::from_millis(10)));
        }
    }

    fn reap_finished_worker(&mut self) {
        if !self.worker.as_ref().is_some_and(JoinHandle::is_finished) {
            return;
        }
        if self
            .worker
            .take()
            .is_some_and(|worker| worker.join().is_err())
        {
            self.logs
                .push("POSIX Kudu 计划任务工作线程意外退出。".to_owned());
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
        let cleaner = Arc::clone(&self.system_cleaner);
        let history = Arc::clone(&self.history);
        let busy = Arc::clone(&self.busy);
        let (sender, receiver) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let mut guard = ActiveRunGuard {
                runtime: Arc::clone(&runtime),
                schedule_id: trigger.schedule_id.clone(),
                run_id: trigger.run_id.clone(),
                busy,
                completed: false,
            };
            let started = Instant::now();
            let mut summary = RunSummary::default();

            if trigger.auto_apply {
                summary.partial("此平台上的自动应用设置被忽略，仅执行扫描并记录数量。".to_owned());
            }

            for task in &trigger.tasks {
                if cancellation.is_cancelled() {
                    return;
                }
                if *task != KuduScheduleTaskType::CleanerSystem {
                    summary.partial(format!("计划任务 {} 在此平台不可用，已跳过。", task.key()));
                    continue;
                }

                match runtime.authorize_step(&trigger.schedule_id, &trigger.run_id) {
                    Ok(authorization) if authorization.allowed => {}
                    Ok(authorization) => {
                        let message = format!(
                            "计划条件或定义已变化（{:?}），停止扫描。",
                            authorization.reason
                        );
                        if summary.started_scan {
                            summary.partial(message);
                        } else {
                            summary.status = KuduScheduleCompletionStatus::Deferred;
                            summary.issues.push(message);
                        }
                        break;
                    }
                    Err(error) => {
                        summary.partial(format!("计划扫描授权检查失败：{error}"));
                        break;
                    }
                }

                summary.started_scan = true;
                match cleaner.scan(&cancellation, &|_| {}) {
                    Ok(scan) => {
                        if let Err(error) = validate_system_clean_scan(&scan) {
                            summary.partial(format!("系统清理扫描结果无效：{error}"));
                        } else {
                            summarize_scan(&trigger, &scan, &mut summary);
                        }
                    }
                    Err(error) => summary.partial(format!("系统清理扫描失败：{error}")),
                }
                break;
            }

            if cancellation.is_cancelled() {
                return;
            }
            if !summary.started_scan && summary.status == KuduScheduleCompletionStatus::Success {
                summary.status = KuduScheduleCompletionStatus::Skipped;
            }
            match runtime.complete_run(&trigger.schedule_id, &trigger.run_id, summary.status) {
                Ok(true) => guard.completed = true,
                Ok(false) => {
                    summary.partial("计划定义或运行状态已变化，未提交扫描结果。".to_owned());
                }
                Err(error) => summary.partial(format!("提交计划完成状态失败：{error}")),
            }
            if summary.started_scan {
                let entry = history_entry(&trigger, started.elapsed(), &summary);
                if let Err(error) = history.record(entry) {
                    summary
                        .issues
                        .push(format!("写入 POSIX Kudu 扫描历史失败：{error}"));
                }
            }

            let message = if summary.issues.is_empty() {
                format!("计划 {} 扫描完成。", trigger.schedule_name)
            } else {
                format!(
                    "计划 {} 执行结束，{} 项需要关注：{}",
                    trigger.schedule_name,
                    summary.issues.len(),
                    summary.issues.join("；")
                )
            };
            drop(guard);
            let _ = sender.send(message);
        });
        self.receiver = Some(receiver);
        self.worker = Some(worker);
    }
}

struct RunSummary {
    status: KuduScheduleCompletionStatus,
    issues: Vec<String>,
    categories: Vec<HistoryCategory>,
    found: u64,
    started_scan: bool,
}

impl Default for RunSummary {
    fn default() -> Self {
        Self {
            status: KuduScheduleCompletionStatus::Success,
            issues: Vec::new(),
            categories: Vec::new(),
            found: 0,
            started_scan: false,
        }
    }
}

impl RunSummary {
    fn partial(&mut self, message: String) {
        if self.status == KuduScheduleCompletionStatus::Success {
            self.status = KuduScheduleCompletionStatus::Partial;
        }
        self.issues.push(message);
    }
}

struct ActiveRunGuard {
    runtime: Arc<PosixKuduScheduleRuntimeProvider>,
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

fn summarize_scan(
    trigger: &KuduScheduleRunTrigger,
    scan: &KuduSystemCleanScanResult,
    summary: &mut RunSummary,
) {
    let selected_scope = trigger
        .cleaner_subcategories
        .as_ref()
        .and_then(|items| items.get(&KuduScheduleTaskType::CleanerSystem));
    for target in &scan.targets {
        if selected_scope.is_some_and(|scope| !scope.iter().any(|name| name == &target.subcategory))
        {
            continue;
        }
        let found = target.items.len() as u64;
        summary.found = summary.found.saturating_add(found);
        summary.categories.push(HistoryCategory {
            name: target.subcategory.clone(),
            category_type: Some(KuduScheduleTaskType::CleanerSystem.key().to_owned()),
            items_found: found,
            items_cleaned: 0,
            space_saved: 0,
        });
    }

    if !scan.skipped_for_elevation.is_empty() {
        summary.partial(format!(
            "{} 个需提升权限的系统目标已跳过。",
            scan.skipped_for_elevation.len()
        ));
    }
    if !scan.unsupported_targets.is_empty() {
        summary.partial(format!(
            "{} 个系统目标在此平台不受支持。",
            scan.unsupported_targets.len()
        ));
    }
    if !scan.managed_actions.is_empty() {
        summary.partial(format!(
            "{} 个托管维护动作未纳入计划扫描。",
            scan.managed_actions.len()
        ));
    }
}

fn history_entry(
    trigger: &KuduScheduleRunTrigger,
    elapsed: Duration,
    summary: &RunSummary,
) -> ScanHistoryEntry {
    ScanHistoryEntry {
        id: app_core::operation_id::OperationId::new().to_string(),
        entry_type: HistoryEntryType::Cleaner,
        timestamp: utc_timestamp(SystemTime::now()),
        duration: elapsed.as_millis().min(u64::MAX as u128) as u64,
        total_items_found: summary.found,
        total_items_cleaned: 0,
        total_items_skipped: summary.found,
        total_space_saved: 0,
        categories: summary.categories.clone(),
        error_count: if summary.status == KuduScheduleCompletionStatus::Success {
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
