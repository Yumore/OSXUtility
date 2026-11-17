use crate::activity_task_reporter::ActivityTaskReporter;
use app_core::background_task::{TaskMetadata, TaskOrigin};
use app_core::cancellation::CancellationToken;
use app_core::event::TaskEvent;
use app_core::operation_id::OperationId;
use std::collections::HashMap;
use std::sync::{mpsc::Sender, Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) enum ActivityCenterEvent {
    Task(OperationId, TaskEvent),
    SessionDiagnostic {
        captured_at_unix_millis: u128,
        level: SessionDiagnosticLevel,
        context: String,
        message: String,
    },
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum SessionDiagnosticLevel {
    Info,
    Warning,
    Error,
}

#[derive(Clone)]
pub(crate) struct ActivityTaskHandle {
    sender: Sender<ActivityCenterEvent>,
    cancellations: Arc<Mutex<HashMap<OperationId, CancellationToken>>>,
    sampled_diagnostic_counts: Arc<Mutex<HashMap<String, usize>>>,
}

impl ActivityTaskHandle {
    pub(super) fn new(
        sender: Sender<ActivityCenterEvent>,
        cancellations: Arc<Mutex<HashMap<OperationId, CancellationToken>>>,
    ) -> Self {
        Self {
            sender,
            cancellations,
            sampled_diagnostic_counts: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub(crate) fn begin(
        &self,
        title: impl Into<String>,
        category: impl Into<String>,
    ) -> ActivityTaskReporter {
        self.begin_inner(title.into(), category.into(), None)
    }

    pub(crate) fn begin_cancellable(
        &self,
        title: impl Into<String>,
        category: impl Into<String>,
        cancellation: CancellationToken,
    ) -> ActivityTaskReporter {
        self.begin_inner(title.into(), category.into(), Some(cancellation))
    }

    fn begin_inner(
        &self,
        title: String,
        category: String,
        cancellation: Option<CancellationToken>,
    ) -> ActivityTaskReporter {
        let metadata = TaskMetadata {
            id: OperationId::new(),
            title,
            category,
            origin: TaskOrigin::User,
            cancellable: cancellation.is_some(),
        };
        if let Some(cancellation) = cancellation {
            self.cancellations
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(metadata.id.clone(), cancellation);
        }
        let started_at_unix_millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let _ = self.sender.send(ActivityCenterEvent::Task(
            metadata.id.clone(),
            TaskEvent::Started {
                metadata: metadata.clone(),
                started_at_unix_millis,
            },
        ));
        ActivityTaskReporter::new(
            metadata,
            self.sender.clone(),
            Arc::clone(&self.cancellations),
        )
    }

    pub(crate) fn record_session_diagnostic(
        &self,
        level: SessionDiagnosticLevel,
        context: impl Into<String>,
        message: impl Into<String>,
    ) {
        let context = bounded_diagnostic_text(context.into(), 256);
        let message = bounded_diagnostic_text(message.into(), 3_584);
        let _ = self.sender.send(ActivityCenterEvent::SessionDiagnostic {
            captured_at_unix_millis: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis(),
            level,
            context: context.into(),
            message: message.into(),
        });
    }

    pub(crate) fn record_sampled_session_error(
        &self,
        context: impl Into<String>,
        message: impl Into<String>,
        limit: usize,
    ) {
        self.record_sampled_session_event(
            SessionDiagnosticLevel::Error,
            context.into(),
            message.into(),
            limit,
        );
    }

    pub(crate) fn record_sampled_session_warning(
        &self,
        context: impl Into<String>,
        message: impl Into<String>,
        limit: usize,
    ) {
        self.record_sampled_session_event(
            SessionDiagnosticLevel::Warning,
            context.into(),
            message.into(),
            limit,
        );
    }

    fn record_sampled_session_event(
        &self,
        level: SessionDiagnosticLevel,
        context: String,
        message: String,
        limit: usize,
    ) {
        let should_record = {
            let mut counts = self
                .sampled_diagnostic_counts
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if counts.len() >= 32 && !counts.contains_key(&context) {
                false
            } else {
                let count = counts.entry(context.clone()).or_default();
                if *count >= limit.clamp(1, 6) {
                    false
                } else {
                    *count += 1;
                    true
                }
            }
        };
        if should_record {
            self.record_session_diagnostic(level, context, message);
        }
    }

    pub(crate) fn cancel(&self, operation_id: &OperationId) -> bool {
        let cancellation = self
            .cancellations
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(operation_id)
            .cloned();
        if let Some(cancellation) = cancellation {
            cancellation.cancel();
            true
        } else {
            false
        }
    }

    pub(crate) fn cancellation_requested(&self, operation_id: &OperationId) -> bool {
        self.cancellations
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(operation_id)
            .is_some_and(CancellationToken::is_cancelled)
    }
}

fn bounded_diagnostic_text(value: String, limit: usize) -> String {
    let mut bounded = String::with_capacity(value.len().min(limit));
    for character in value.chars() {
        if character.is_control() && character != '\t' {
            continue;
        }
        if bounded.len().saturating_add(character.len_utf8()) > limit {
            break;
        }
        bounded.push(character);
    }
    bounded
}
