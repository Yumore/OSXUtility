use crate::activity_task_handle::ActivityTaskHandle;
use crate::activity_task_snapshot::ActivityTaskSnapshot;
use app_core::event::TaskEvent;
use app_core::operation_id::OperationId;
use app_core::status::OperationStatus;
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_RECENT_TASKS: usize = 100;
const MAX_TASK_LOG_LINES: usize = 200;
const MAX_TASK_LOG_BYTES: usize = 50_000;

pub(crate) struct ActivityTaskCenter {
    receiver: Receiver<(OperationId, TaskEvent)>,
    tasks: HashMap<OperationId, ActivityTaskSnapshot>,
    order: VecDeque<OperationId>,
}

impl ActivityTaskCenter {
    pub(crate) fn new() -> (Self, ActivityTaskHandle) {
        let (sender, receiver) = mpsc::channel();
        let cancellations = Arc::new(Mutex::new(HashMap::new()));
        (
            Self {
                receiver,
                tasks: HashMap::new(),
                order: VecDeque::new(),
            },
            ActivityTaskHandle::new(sender, cancellations),
        )
    }

    pub(crate) fn poll(&mut self) {
        while let Ok((operation_id, event)) = self.receiver.try_recv() {
            match event {
                TaskEvent::Started {
                    metadata,
                    started_at_unix_millis,
                } => {
                    if !self.tasks.contains_key(&operation_id) {
                        self.order.push_front(operation_id.clone());
                    }
                    self.tasks.insert(
                        operation_id,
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
                }
                TaskEvent::Progress(progress) => {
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
                    self.finish(&result.operation_id, result.status, result.summary)
                }
                TaskEvent::Failed(error) => {
                    if let Some(operation_id) = error.operation_id.as_ref() {
                        self.finish(operation_id, OperationStatus::Failure, error.to_string());
                    }
                }
                TaskEvent::Log {
                    operation_id,
                    message,
                    ..
                } => {
                    if let Some(task) = self.tasks.get_mut(&operation_id) {
                        task.logs
                            .push_back(message.chars().take(4_096).collect::<String>());
                        while task.logs.len() > MAX_TASK_LOG_LINES
                            || task.logs.iter().map(String::len).sum::<usize>() > MAX_TASK_LOG_BYTES
                        {
                            task.logs.pop_front();
                        }
                    }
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
    }

    pub(crate) fn snapshots(&self) -> Vec<ActivityTaskSnapshot> {
        self.order
            .iter()
            .filter_map(|operation_id| self.tasks.get(operation_id).cloned())
            .collect()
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
}

fn unix_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}
