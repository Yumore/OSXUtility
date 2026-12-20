use crate::activity_task_handle::ActivityQueue;
use crate::activity_task_handle::{ActivityCenterEvent, ActivityTaskHandle};
use crate::activity_task_snapshot::ActivityTaskSnapshot;
use app_core::event::TaskEvent;
use app_core::operation_id::OperationId;
use app_core::status::OperationStatus;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) const MAX_RECENT_TASKS: usize = 100;
const MAX_TASK_LOG_LINES: usize = 200;
const MAX_TASK_LOG_BYTES: usize = 50_000;
const MAX_SESSION_LOG_LINES: usize = 1_200;
const MAX_SESSION_LOG_BYTES: usize = 200_000;
const MAX_SESSION_LOG_LINE_CHARS: usize = 4_096;

pub(crate) struct ActivityTaskCenter {
    receiver: ActivityQueue,
    activity_task_handle: ActivityTaskHandle,
    tasks: HashMap<OperationId, ActivityTaskSnapshot>,
    order: VecDeque<OperationId>,
    session_log: VecDeque<String>,
    session_log_bytes: usize,
}

impl ActivityTaskCenter {
    pub(crate) fn new() -> (Self, ActivityTaskHandle) {
        let receiver = ActivityQueue::default();
        let cancellations = Arc::new(Mutex::new(HashMap::new()));
        let activity_task_handle = ActivityTaskHandle::new(receiver.clone(), cancellations);
        (
            Self {
                receiver,
                activity_task_handle: activity_task_handle.clone(),
                tasks: HashMap::new(),
                order: VecDeque::new(),
                session_log: VecDeque::new(),
                session_log_bytes: 0,
            },
            activity_task_handle,
        )
    }

    pub(crate) fn poll(&mut self, context: &eframe::egui::Context) {
        let started = std::time::Instant::now();
        for _ in 0..128 {
            if started.elapsed() >= std::time::Duration::from_millis(3) {
                break;
            }
            let Some(event) = self.receiver.pop() else {
                break;
            };
            let (operation_id, event) = match event {
                ActivityCenterEvent::SessionDiagnostic {
                    captured_at_unix_millis,
                    level,
                    context,
                    message,
                } => {
                    self.append_session_log_line(format!(
                        "[{captured_at_unix_millis}] [{level:?}] {context}: {message}"
                    ));
                    continue;
                }
                ActivityCenterEvent::Task(operation_id, event) => (operation_id, event),
            };
            match event {
                TaskEvent::Started {
                    metadata,
                    started_at_unix_millis,
                } => {
                    self.append_session_log_line(format!(
                        "[{started_at_unix_millis}] [{}] {}: started",
                        metadata.category, metadata.title
                    ));
                    if !self.tasks.contains_key(&operation_id) {
                        self.order.push_front(operation_id.clone());
                    }
                    self.tasks.insert(
                        operation_id.clone(),
                        ActivityTaskSnapshot {
                            metadata,
                            status: None,
                            stage: String::new(),
                            completed: None,
                            total: None,
                            message: String::new(),
                            logs: VecDeque::new(),
                            started_at_unix_millis,
                            elapsed_milliseconds: 0,
                            summary: String::new(),
                        },
                    );
                    self.append_task_log_line(&operation_id, self.task_context(&operation_id));
                }
                TaskEvent::Progress(progress) => {
                    let session_line = self.tasks.get(&progress.operation_id).map(|task| {
                        let progress_text = progress
                            .total
                            .map(|total| format!(" {}/{}", progress.completed, total))
                            .unwrap_or_default();
                        format!(
                            "[{}] [{}] {}: {}{} {}",
                            unix_millis(),
                            task.metadata.category,
                            task.metadata.title,
                            progress.stage,
                            progress_text,
                            progress.message
                        )
                    });
                    if let Some(line) = session_line {
                        self.append_session_log_line(line);
                    }
                    let task_log_line = self.tasks.get(&progress.operation_id).map(|_| {
                        let progress_text = progress
                            .total
                            .map(|total| format!(" {}/{}", progress.completed, total))
                            .unwrap_or_default();
                        format!("{}{}: {}", progress.stage, progress_text, progress.message)
                    });
                    if let Some(line) = task_log_line {
                        self.append_task_log_line(&progress.operation_id, line);
                    }
                    if let Some(task) = self.tasks.get_mut(&progress.operation_id) {
                        task.stage = progress.stage;
                        task.completed = Some(progress.completed);
                        task.total = progress.total;
                        task.message = progress.message;
                        task.elapsed_milliseconds =
                            unix_millis().saturating_sub(task.started_at_unix_millis);
                    }
                }
                TaskEvent::Completed(result) => {
                    let category = self
                        .tasks
                        .get(&result.operation_id)
                        .map(|task| task.metadata.category.clone())
                        .unwrap_or_default();
                    let context = self.task_context(&result.operation_id);
                    self.append_session_log_line(format!(
                        "[{}] {}: finished ({:?}) {}",
                        unix_millis(),
                        context,
                        result.status,
                        result.summary
                    ));
                    self.append_task_log_line(&result.operation_id, result.summary.clone());
                    self.finish(&result.operation_id, result.status, result.summary);
                    crate::process_memory_trim::after_task_completion(
                        &category,
                        self.activity_task_handle.clone(),
                    );
                }
                TaskEvent::Failed(error) => {
                    if let Some(operation_id) = error.operation_id.as_ref() {
                        let context = self.task_context(operation_id);
                        self.append_session_log_line(format!(
                            "[{}] {}: failed {}",
                            unix_millis(),
                            context,
                            error
                        ));
                        let detail = error.to_string();
                        self.append_task_log_line(operation_id, detail.clone());
                        self.finish(operation_id, OperationStatus::Failure, detail);
                    }
                }
                TaskEvent::Log {
                    operation_id,
                    severity,
                    message,
                } => {
                    let session_line = self.tasks.get(&operation_id).map(|task| {
                        format!(
                            "[{}] [{}] {}: {:?}: {}",
                            unix_millis(),
                            task.metadata.category,
                            task.metadata.title,
                            severity,
                            message
                        )
                    });
                    if let Some(line) = session_line {
                        self.append_session_log_line(line);
                    }
                    self.append_task_log_line(&operation_id, message);
                }
                TaskEvent::ConfirmationRequired(_) | TaskEvent::ReportReady { .. } => {}
            }
        }

        let now = unix_millis();
        for task in self.tasks.values_mut() {
            if task.status.is_none() {
                task.elapsed_milliseconds = now.saturating_sub(task.started_at_unix_millis);
            }
        }
        self.prune_finished_tasks();
        let suppressed = self.receiver.take_suppressed();
        if suppressed > 0 {
            self.append_session_log_line(format!(
                "Skipped {suppressed} progress or log events while busy."
            ));
        }
        if self.receiver.has_pending() {
            context.request_repaint();
        }
    }

    pub(crate) fn snapshots(&self) -> Vec<ActivityTaskSnapshot> {
        self.order
            .iter()
            .filter_map(|operation_id| self.tasks.get(operation_id).cloned())
            .collect()
    }

    pub(crate) fn session_log(&self) -> &VecDeque<String> {
        &self.session_log
    }

    pub(crate) fn has_running_tasks(&self) -> bool {
        self.tasks.values().any(|task| task.status.is_none())
    }

    fn finish(&mut self, operation_id: &OperationId, status: OperationStatus, summary: String) {
        if let Some(task) = self.tasks.get_mut(operation_id) {
            task.status = Some(status);
            task.elapsed_milliseconds = unix_millis().saturating_sub(task.started_at_unix_millis);
            task.summary = summary.clone();
            task.message = summary;
        }
    }

    fn prune_finished_tasks(&mut self) {
        let mut finished_count = 0;
        let mut retained = VecDeque::with_capacity(self.order.len());
        for operation_id in self.order.drain(..) {
            let finished = self
                .tasks
                .get(&operation_id)
                .is_some_and(|task| task.status.is_some());
            if finished {
                finished_count += 1;
                if finished_count > MAX_RECENT_TASKS {
                    self.tasks.remove(&operation_id);
                    continue;
                }
            }
            retained.push_back(operation_id);
        }
        self.order = retained;
    }

    fn task_context(&self, operation_id: &OperationId) -> String {
        self.tasks
            .get(operation_id)
            .map(|task| format!("[{}] {}", task.metadata.category, task.metadata.title))
            .unwrap_or_else(|| format!("task {}", operation_id))
    }

    fn append_session_log_line(&mut self, line: String) {
        let line = line
            .chars()
            .take(MAX_SESSION_LOG_LINE_CHARS)
            .filter(|character| !character.is_control() || *character == '\t')
            .collect::<String>();
        if line.is_empty() {
            return;
        }
        self.session_log_bytes = self.session_log_bytes.saturating_add(line.len());
        self.session_log.push_back(line);
        while self.session_log.len() > MAX_SESSION_LOG_LINES
            || self.session_log_bytes > MAX_SESSION_LOG_BYTES
        {
            if let Some(removed) = self.session_log.pop_front() {
                self.session_log_bytes = self.session_log_bytes.saturating_sub(removed.len());
            } else {
                self.session_log_bytes = 0;
                break;
            }
        }
    }

    fn append_task_log_line(&mut self, operation_id: &OperationId, line: String) {
        let line = line
            .chars()
            .take(4_096)
            .filter(|character| !character.is_control() || *character == '\t')
            .collect::<String>();
        if line.is_empty() {
            return;
        }
        if let Some(task) = self.tasks.get_mut(operation_id) {
            task.logs.push_back(line);
            while task.logs.len() > MAX_TASK_LOG_LINES
                || task.logs.iter().map(String::len).sum::<usize>() > MAX_TASK_LOG_BYTES
            {
                task.logs.pop_front();
            }
        }
    }
}

fn unix_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_burst_preserves_completion_failure_and_cancellation() {
        let (mut center, handle) = ActivityTaskCenter::new();
        let context = eframe::egui::Context::default();
        let cancel = app_core::cancellation::CancellationToken::default();
        let mut reporter = handle.begin_cancellable("scan", "test", cancel.clone());
        center.poll(&context);
        let id = center.snapshots()[0].metadata.id.clone();
        for n in 0..5000 {
            reporter.progress("scan", Some(n), Some(5000), "busy");
            reporter.log("line");
        }
        assert!(handle.cancel(&id));
        assert!(cancel.is_cancelled());
        reporter.finish(OperationStatus::Success, "done");
        drop(handle.begin("aborted", "test"));
        center.poll(&context);
        assert!(center.has_running_tasks());
        for _ in 0..100 {
            center.poll(&context);
        }
        assert_eq!(center.snapshots().len(), 2);
        assert_eq!(center.snapshots()[0].status, Some(OperationStatus::Failure));
        assert_eq!(center.snapshots()[1].status, Some(OperationStatus::Success));
    }
}
