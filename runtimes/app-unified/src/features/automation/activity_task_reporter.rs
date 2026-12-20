use crate::activity_task_handle::ActivityCenterEvent;
use crate::activity_task_handle::ActivityQueue;
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use app_core::event::{ProgressUpdate, TaskEvent};
use app_core::operation_id::OperationId;
use app_core::result::OperationResult;
use app_core::status::{OperationStatus, Severity};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use app_core::background_task::TaskMetadata;

pub(crate) fn activity_output_truncated_notice(
    language: crate::language::Language,
    count: usize,
) -> String {
    crate::language::text_with_values(
        language,
        "activity_page_log_truncated",
        &[("count", count.to_string())],
    )
}

pub(crate) fn bounded_activity_detail(value: &str) -> String {
    const MAX_BYTES: usize = 768;
    let mut result = String::with_capacity(value.len().min(MAX_BYTES));
    let mut truncated = false;
    for character in value.chars().filter(|character| !character.is_control()) {
        if result.len().saturating_add(character.len_utf8()) > MAX_BYTES - '…'.len_utf8() {
            truncated = true;
            break;
        }
        result.push(character);
    }
    if truncated {
        result.push('…');
    }
    result
}

pub(crate) struct ActivityTaskReporter {
    metadata: TaskMetadata,
    sender: ActivityQueue,
    cancellations: Arc<Mutex<HashMap<OperationId, CancellationToken>>>,
    terminal_sent: bool,
    last_progress_key: Option<(String, Option<u64>)>,
    last_progress_at: Instant,
}

impl ActivityTaskReporter {
    pub(super) fn new(
        metadata: TaskMetadata,
        sender: ActivityQueue,
        cancellations: Arc<Mutex<HashMap<OperationId, CancellationToken>>>,
    ) -> Self {
        Self {
            metadata,
            sender,
            cancellations,
            terminal_sent: false,
            last_progress_key: None,
            last_progress_at: Instant::now(),
        }
    }

    pub(crate) fn progress(
        &mut self,
        stage: impl Into<String>,
        completed: Option<u64>,
        total: Option<u64>,
        message: impl Into<String>,
    ) {
        let stage = stage.into();
        let message: String = message.into().chars().take(4096).collect();
        let percentage = total.filter(|total| *total > 0).map(|total| {
            (((completed.unwrap_or_default() as u128 * 100) / total as u128).min(100)) as u64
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
        self.sender.send(ActivityCenterEvent::Task(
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

    pub(crate) fn log(&self, message: impl Into<String>) {
        let message: String = message.into().chars().take(4096).collect();
        self.sender.send(ActivityCenterEvent::Task(
            self.metadata.id.clone(),
            TaskEvent::Log {
                operation_id: self.metadata.id.clone(),
                severity: Severity::Info,
                message,
            },
        ));
    }

    pub(crate) fn finish(&mut self, status: OperationStatus, summary: impl Into<String>) {
        self.finish_inner(status, summary.into());
    }

    fn finish_inner(&mut self, status: OperationStatus, summary: String) {
        if self.terminal_sent {
            return;
        }
        self.terminal_sent = true;
        self.sender.send(ActivityCenterEvent::Task(
            self.metadata.id.clone(),
            TaskEvent::Completed(OperationResult {
                operation_id: self.metadata.id.clone(),
                status,
                summary,
                details: Vec::new(),
            }),
        ));
        self.clear_cancellation();
    }

    fn clear_cancellation(&self) {
        self.cancellations
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.metadata.id);
    }
}

impl Drop for ActivityTaskReporter {
    fn drop(&mut self) {
        if !self.terminal_sent {
            let error = AppError {
                operation_id: Some(self.metadata.id.clone()),
                stage: None,
                message: String::new(),
                native_code: None,
                process_exit_code: None,
            };
            self.sender.send(ActivityCenterEvent::Task(
                self.metadata.id.clone(),
                TaskEvent::Failed(error),
            ));
            self.terminal_sent = true;
        }
        self.clear_cancellation();
    }
}
