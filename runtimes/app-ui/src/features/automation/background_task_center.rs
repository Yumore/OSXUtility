use crate::operation_log_entry::OperationLogEntry;
use app_core::background_task::{TaskLogRecord, TaskLogWriter, TaskMetadata, TaskOrigin};
use app_core::event::{ProgressUpdate, TaskEvent};
use app_core::operation_id::OperationId;
use app_core::pause_token::{PauseStatus, PauseToken};
use app_core::result::OperationResult;
use app_core::status::{OperationStatus, Severity};
use std::collections::{HashMap, VecDeque};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const MAX_RECENT_TASKS: usize = 200;

#[derive(Clone, Copy, Debug)]
pub enum TaskState {
    Running,
    Finished(OperationStatus),
}

#[derive(Clone, Debug)]
pub struct TaskSnapshot {
    pub metadata: TaskMetadata,
    pub state: TaskState,
    pub pause_status: Option<PauseStatus>,
    pub stage: String,
    pub completed: Option<u64>,
    pub total: Option<u64>,
    pub message: String,
    pub started_at_unix_millis: u128,
    pub elapsed_milliseconds: u128,
    pub summary: String,
}

pub struct BackgroundTaskCenter {
    receiver: mpsc::Receiver<(OperationId, TaskEvent)>,
    tasks: HashMap<OperationId, TaskSnapshot>,
    order: VecDeque<OperationId>,
    logged_progress: HashMap<OperationId, (String, Option<u64>)>,
    pause_tokens: Arc<Mutex<HashMap<OperationId, PauseToken>>>,
}

#[derive(Clone)]
pub struct BackgroundTaskHandle {
    sender: mpsc::Sender<(OperationId, TaskEvent)>,
    log_writer: Arc<dyn TaskLogWriter>,
    pause_tokens: Arc<Mutex<HashMap<OperationId, PauseToken>>>,
}

pub struct TaskReporter {
    metadata: TaskMetadata,
    started_at_unix_millis: u128,
    started: Instant,
    sender: mpsc::Sender<(OperationId, TaskEvent)>,
    log_writer: Arc<dyn TaskLogWriter>,
    terminal_sent: bool,
    last_progress_key: Option<(String, Option<u64>)>,
    last_progress_at: Instant,
    pause_token: Option<PauseToken>,
    pause_tokens: Arc<Mutex<HashMap<OperationId, PauseToken>>>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct PanelTaskProgress {
    pub(crate) stage: String,
    pub(crate) completed: Option<u64>,
    pub(crate) total: Option<u64>,
    pub(crate) message: String,
}

impl PanelTaskProgress {
    pub(crate) fn new(
        stage: impl Into<String>,
        completed: Option<u64>,
        total: Option<u64>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            stage: stage.into(),
            completed,
            total,
            message: message.into(),
        }
    }

    pub(crate) fn running() -> Self {
        Self::new("运行中", None, None, "")
    }
}

impl BackgroundTaskCenter {
    pub fn new(log_writer: Arc<dyn TaskLogWriter>) -> (Self, BackgroundTaskHandle) {
        let (sender, receiver) = mpsc::channel();
        let pause_tokens = Arc::new(Mutex::new(HashMap::new()));
        (
            Self {
                receiver,
                tasks: HashMap::new(),
                order: VecDeque::new(),
                logged_progress: HashMap::new(),
                pause_tokens: Arc::clone(&pause_tokens),
            },
            BackgroundTaskHandle {
                sender,
                log_writer,
                pause_tokens,
            },
        )
    }

    pub fn poll(&mut self) -> Vec<OperationLogEntry> {
        let mut log_entries = Vec::new();
        while let Ok((operation_id, event)) = self.receiver.try_recv() {
            match event {
                TaskEvent::Started {
                    metadata,
                    started_at_unix_millis,
                } => {
                    let source = task_log_source(&metadata);
                    if !self.tasks.contains_key(&operation_id) {
                        self.order.push_front(operation_id.clone());
                    }
                    self.logged_progress.remove(&operation_id);
                    self.tasks.insert(
                        operation_id.clone(),
                        TaskSnapshot {
                            metadata,
                            state: TaskState::Running,
                            pause_status: None,
                            stage: "正在启动".to_owned(),
                            completed: None,
                            total: None,
                            message: String::new(),
                            started_at_unix_millis,
                            elapsed_milliseconds: 0,
                            summary: String::new(),
                        },
                    );
                    log_entries.push(OperationLogEntry::new(
                        source,
                        Severity::Info,
                        "操作已开始。",
                    ));
                }
                TaskEvent::Progress(progress) => {
                    let percentage = progress.total.filter(|total| *total > 0).map(|total| {
                        ((progress.completed as u128 * 100) / total as u128).min(100) as u64
                    });
                    let progress_key = (progress.stage.clone(), percentage);
                    let should_log =
                        self.logged_progress.get(&progress.operation_id) != Some(&progress_key);
                    if should_log {
                        self.logged_progress
                            .insert(progress.operation_id.clone(), progress_key);
                    }
                    if let Some(task) = self.tasks.get_mut(&progress.operation_id) {
                        task.stage = progress.stage.clone();
                        task.completed = Some(progress.completed);
                        task.total = progress.total;
                        task.message = progress.message.clone();
                        task.elapsed_milliseconds =
                            unix_millis().saturating_sub(task.started_at_unix_millis);
                    }
                    if should_log {
                        let source = self
                            .tasks
                            .get(&progress.operation_id)
                            .map(|task| task_log_source(&task.metadata))
                            .unwrap_or_else(|| "后台任务".to_owned());
                        let progress_text = percentage
                            .map(|value| format!("{}（{}%）", progress.stage, value))
                            .unwrap_or_else(|| progress.stage.clone());
                        let message = if progress.message.is_empty() {
                            progress_text
                        } else {
                            format!("{}：{}", progress_text, progress.message)
                        };
                        log_entries.push(OperationLogEntry::new(source, Severity::Info, message));
                    }
                }
                TaskEvent::Completed(result) => {
                    let source = self
                        .tasks
                        .get(&result.operation_id)
                        .map(|task| task_log_source(&task.metadata))
                        .unwrap_or_else(|| "后台任务".to_owned());
                    let (status_text, severity) = status_log(result.status);
                    if let Some(task) = self.tasks.get_mut(&result.operation_id) {
                        task.state = TaskState::Finished(result.status);
                        task.elapsed_milliseconds =
                            unix_millis().saturating_sub(task.started_at_unix_millis);
                        task.summary = result.summary.clone();
                        task.message = task.summary.clone();
                    }
                    self.logged_progress.remove(&result.operation_id);
                    let message = if result.summary.is_empty() {
                        status_text.to_owned()
                    } else {
                        format!("{}：{}", status_text, result.summary)
                    };
                    log_entries.push(OperationLogEntry::new(source, severity, message));
                }
                TaskEvent::Failed(error) => {
                    let summary = error.to_string();
                    let source = error
                        .operation_id
                        .as_ref()
                        .and_then(|id| self.tasks.get(id))
                        .map(|task| task_log_source(&task.metadata))
                        .unwrap_or_else(|| "后台任务".to_owned());
                    if let Some(id) = error.operation_id.as_ref() {
                        if let Some(task) = self.tasks.get_mut(id) {
                            task.state = TaskState::Finished(OperationStatus::Failure);
                            task.elapsed_milliseconds =
                                unix_millis().saturating_sub(task.started_at_unix_millis);
                            task.summary = summary.clone();
                            task.message = task.summary.clone();
                        }
                        self.logged_progress.remove(id);
                    }
                    log_entries.push(OperationLogEntry::new(
                        source,
                        Severity::Error,
                        format!("任务失败：{summary}"),
                    ));
                }
                TaskEvent::Log {
                    operation_id,
                    severity,
                    message,
                } => {
                    let source = self
                        .tasks
                        .get(&operation_id)
                        .map(|task| task_log_source(&task.metadata))
                        .unwrap_or_else(|| "后台任务".to_owned());
                    log_entries.push(OperationLogEntry::new(source, severity, message));
                }
                TaskEvent::ReportReady { operation_id, path } => {
                    let source = self
                        .tasks
                        .get(&operation_id)
                        .map(|task| task_log_source(&task.metadata))
                        .unwrap_or_else(|| "后台任务".to_owned());
                    log_entries.push(OperationLogEntry::new(
                        source,
                        Severity::Info,
                        format!("报告已生成：{}", path.display()),
                    ));
                }
                TaskEvent::ConfirmationRequired(request) => {
                    let source = self
                        .tasks
                        .get(&request.operation_id)
                        .map(|task| task_log_source(&task.metadata))
                        .unwrap_or_else(|| request.title.clone());
                    log_entries.push(OperationLogEntry::new(
                        source,
                        Severity::Warning,
                        format!("等待用户确认：{}", request.title),
                    ));
                }
            }
        }
        let now = unix_millis();
        for task in self.tasks.values_mut() {
            if matches!(task.state, TaskState::Running) {
                task.elapsed_milliseconds = now.saturating_sub(task.started_at_unix_millis);
            }
        }
        self.prune_finished_tasks();
        log_entries
    }

    pub fn snapshots(&self) -> Vec<TaskSnapshot> {
        let pause_tokens = self
            .pause_tokens
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        self.order
            .iter()
            .filter_map(|id| {
                let mut snapshot = self.tasks.get(id)?.clone();
                snapshot.pause_status = pause_tokens.get(id).map(PauseToken::status);
                Some(snapshot)
            })
            .collect()
    }

    pub fn active_count(&self) -> usize {
        self.tasks
            .values()
            .filter(|task| matches!(task.state, TaskState::Running))
            .count()
    }

    fn prune_finished_tasks(&mut self) {
        let mut finished_count = 0;
        let mut retained = VecDeque::with_capacity(self.order.len());
        for id in self.order.drain(..) {
            let finished = self
                .tasks
                .get(&id)
                .is_some_and(|task| matches!(task.state, TaskState::Finished(_)));
            if finished {
                finished_count += 1;
                if finished_count > MAX_RECENT_TASKS {
                    self.tasks.remove(&id);
                    continue;
                }
            }
            retained.push_back(id);
        }
        self.order = retained;
    }
}

impl BackgroundTaskHandle {
    pub fn begin(
        &self,
        title: impl Into<String>,
        category: impl Into<String>,
        origin: TaskOrigin,
        cancellable: bool,
    ) -> TaskReporter {
        self.begin_inner(title, category, origin, cancellable, None)
    }

    pub fn begin_pausable(
        &self,
        title: impl Into<String>,
        category: impl Into<String>,
        origin: TaskOrigin,
        cancellable: bool,
    ) -> (TaskReporter, PauseToken) {
        let pause_token = PauseToken::default();
        let reporter = self.begin_inner(
            title,
            category,
            origin,
            cancellable,
            Some(pause_token.clone()),
        );
        (reporter, pause_token)
    }

    fn begin_inner(
        &self,
        title: impl Into<String>,
        category: impl Into<String>,
        origin: TaskOrigin,
        cancellable: bool,
        pause_token: Option<PauseToken>,
    ) -> TaskReporter {
        let metadata = TaskMetadata {
            id: OperationId::new(),
            title: title.into(),
            category: category.into(),
            origin,
            cancellable,
        };
        if let Some(pause_token) = &pause_token {
            self.pause_tokens
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .insert(metadata.id.clone(), pause_token.clone());
        }
        let started_at_unix_millis = unix_millis();
        let _ = self.sender.send((
            metadata.id.clone(),
            TaskEvent::Started {
                metadata: metadata.clone(),
                started_at_unix_millis,
            },
        ));
        TaskReporter {
            metadata,
            started_at_unix_millis,
            started: Instant::now(),
            sender: self.sender.clone(),
            log_writer: Arc::clone(&self.log_writer),
            terminal_sent: false,
            last_progress_key: None,
            last_progress_at: Instant::now(),
            pause_token,
            pause_tokens: Arc::clone(&self.pause_tokens),
        }
    }
}

impl TaskReporter {
    pub fn id(&self) -> &OperationId {
        &self.metadata.id
    }

    pub fn progress(
        &mut self,
        stage: impl Into<String>,
        completed: Option<u64>,
        total: Option<u64>,
        message: impl Into<String>,
    ) {
        let stage = stage.into();
        let message = message.into();
        let percentage = total.filter(|total| *total > 0).map(|total| {
            ((completed.unwrap_or_default() as u128 * 100) / total as u128).min(100) as u64
        });
        let key = (stage.clone(), percentage);
        let now = Instant::now();
        if self.last_progress_key.as_ref() == Some(&key)
            && now.duration_since(self.last_progress_at).as_millis() < 300
        {
            return;
        }
        self.last_progress_key = Some(key);
        self.last_progress_at = now;
        let _ = self.sender.send((
            self.metadata.id.clone(),
            TaskEvent::Progress(ProgressUpdate {
                operation_id: self.metadata.id.clone(),
                stage,
                completed: completed.unwrap_or_default(),
                total,
                message,
            }),
        ));
    }

    pub fn finish(mut self, status: OperationStatus, summary: impl Into<String>) {
        self.finish_inner(status, summary.into());
    }

    fn finish_inner(&mut self, status: OperationStatus, summary: String) {
        if self.terminal_sent {
            return;
        }
        self.terminal_sent = true;
        if let Some(pause_token) = &self.pause_token {
            pause_token.finish();
        }
        self.pause_tokens
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&self.metadata.id);
        let result = OperationResult {
            operation_id: self.metadata.id.clone(),
            status,
            summary: summary.clone(),
            details: Vec::new(),
        };
        let _ = self
            .sender
            .send((self.metadata.id.clone(), TaskEvent::Completed(result)));
        let record = TaskLogRecord {
            metadata: self.metadata.clone(),
            started_at_unix_millis: self.started_at_unix_millis,
            elapsed_milliseconds: self.started.elapsed().as_millis(),
            status,
            summary,
        };
        if let Err(error) = self.log_writer.append_task_record(&record) {
            let _ = self.sender.send((
                self.metadata.id.clone(),
                TaskEvent::Log {
                    operation_id: self.metadata.id.clone(),
                    severity: Severity::Warning,
                    message: format!("任务摘要未写入每日 JSONL：{error}"),
                },
            ));
        }
    }
}

impl Drop for TaskReporter {
    fn drop(&mut self) {
        if !self.terminal_sent {
            self.finish_inner(
                OperationStatus::Failure,
                "工作线程结束时没有报告任务终态。".to_owned(),
            );
        }
    }
}

fn unix_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn task_log_source(metadata: &TaskMetadata) -> String {
    format!("{} / {}", metadata.category, metadata.title)
}

fn status_log(status: OperationStatus) -> (&'static str, Severity) {
    match status {
        OperationStatus::Success => ("成功", Severity::Info),
        OperationStatus::Preview => ("预览完成", Severity::Info),
        OperationStatus::Partial => ("部分完成", Severity::Warning),
        OperationStatus::Skipped => ("已跳过", Severity::Warning),
        OperationStatus::Failure => ("失败", Severity::Error),
        OperationStatus::Cancelled => ("已取消", Severity::Warning),
        OperationStatus::Unknown => ("结果待功能页确认", Severity::Info),
    }
}
