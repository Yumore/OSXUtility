use crate::activity_task_reporter::ActivityTaskReporter;
use app_core::background_task::{TaskMetadata, TaskOrigin};
use app_core::cancellation::CancellationToken;
use app_core::event::TaskEvent;
use app_core::operation_id::OperationId;
use std::collections::HashMap;
use std::sync::{mpsc::Sender, Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone)]
pub(crate) struct ActivityTaskHandle {
    sender: Sender<(OperationId, TaskEvent)>,
    cancellations: Arc<Mutex<HashMap<OperationId, CancellationToken>>>,
}

impl ActivityTaskHandle {
    pub(super) fn new(
        sender: Sender<(OperationId, TaskEvent)>,
        cancellations: Arc<Mutex<HashMap<OperationId, CancellationToken>>>,
    ) -> Self {
        Self {
            sender,
            cancellations,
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
        let _ = self.sender.send((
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
