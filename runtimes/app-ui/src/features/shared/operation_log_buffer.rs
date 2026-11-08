use crate::operation_log_entry::OperationLogEntry;
use app_core::status::Severity;
use std::collections::VecDeque;

const MAX_OPERATION_LOG_ENTRIES: usize = 2_000;

#[derive(Default)]
pub(crate) struct OperationLogBuffer {
    entries: VecDeque<OperationLogEntry>,
}

impl OperationLogBuffer {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn push(&mut self, message: impl Into<String>) {
        self.push_from("应用", Severity::Info, message);
    }

    pub(crate) fn extend<I>(&mut self, messages: I)
    where
        I: IntoIterator<Item = String>,
    {
        self.extend_from("应用", Severity::Info, messages);
    }

    pub(crate) fn push_from(
        &mut self,
        source: impl Into<String>,
        severity: Severity,
        message: impl Into<String>,
    ) {
        self.append(OperationLogEntry::new(source, severity, message));
    }

    pub(crate) fn extend_from<I>(
        &mut self,
        source: impl Into<String>,
        severity: Severity,
        messages: I,
    ) where
        I: IntoIterator<Item = String>,
    {
        let source = source.into();
        for message in messages {
            self.push_from(source.clone(), severity, message);
        }
    }

    pub(crate) fn extend_entries<I>(&mut self, entries: I)
    where
        I: IntoIterator<Item = OperationLogEntry>,
    {
        for entry in entries {
            self.append(entry);
        }
    }

    pub(crate) fn snapshot(&self) -> Vec<OperationLogEntry> {
        self.entries.iter().cloned().collect()
    }

    fn append(&mut self, entry: OperationLogEntry) {
        if self.entries.len() >= MAX_OPERATION_LOG_ENTRIES {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
    }
}
