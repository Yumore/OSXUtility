use crate::activity_task_reporter::ActivityTaskReporter;
use app_core::background_task::{TaskMetadata, TaskOrigin};
use app_core::event::TaskEvent;
use app_core::operation_id::OperationId;
use std::sync::mpsc::Sender;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone)]
pub(crate) struct ActivityTaskHandle {
    sender: Sender<(OperationId, TaskEvent)>,
}

impl ActivityTaskHandle {
    pub(super) fn new(sender: Sender<(OperationId, TaskEvent)>) -> Self {
        Self { sender }
    }

    pub(crate) fn begin(
        &self,
        title: impl Into<String>,
        category: impl Into<String>,
        cancellable: bool,
    ) -> ActivityTaskReporter {
        let metadata = TaskMetadata {
            id: OperationId::new(),
            title: title.into(),
            category: category.into(),
            origin: TaskOrigin::User,
            cancellable,
        };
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
        ActivityTaskReporter::new(metadata, self.sender.clone())
    }
}
