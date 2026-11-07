use app_core::status::Severity;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug)]
pub(crate) struct OperationLogEntry {
    pub timestamp_unix_millis: u128,
    pub local_timestamp: String,
    pub source: String,
    pub severity: Severity,
    pub message: String,
}

impl OperationLogEntry {
    pub(crate) fn new(
        source: impl Into<String>,
        severity: Severity,
        message: impl Into<String>,
    ) -> Self {
        let timestamp_unix_millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let local_time = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let local_timestamp = format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
            local_time.wYear,
            local_time.wMonth,
            local_time.wDay,
            local_time.wHour,
            local_time.wMinute,
            local_time.wSecond,
            local_time.wMilliseconds,
        );

        Self {
            timestamp_unix_millis,
            local_timestamp,
            source: source.into(),
            severity,
            message: message.into(),
        }
    }
}
