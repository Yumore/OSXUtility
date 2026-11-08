use app_core::background_task::{TaskLogRecord, TaskLogWriter};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::sync::{Mutex, OnceLock};

pub struct WindowsBackgroundTaskLogWriter;

static TASK_LOG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

impl TaskLogWriter for WindowsBackgroundTaskLogWriter {
    fn append_task_record(&self, record: &TaskLogRecord) -> Result<(), String> {
        let timestamp = super::audit_report::format_timestamp(record.started_at_unix_millis);
        let date_folder = timestamp.get(..10).unwrap_or("1970-01-01").replace('-', "");
        let origin = match record.metadata.origin {
            app_core::background_task::TaskOrigin::User => "User",
            app_core::background_task::TaskOrigin::Schedule => "Schedule",
        };
        let summary = truncate_summary(&record.summary);
        let value = serde_json::json!({
            "schemaVersion": 1,
            "taskId": record.metadata.id.to_string(),
            "title": &record.metadata.title,
            "category": &record.metadata.category,
            "origin": origin,
            "startedAt": timestamp,
            "elapsedMs": record.elapsed_milliseconds,
            "status": format!("{:?}", record.status),
            "summary": summary,
        });
        let mut bytes = serde_json::to_vec(&value)
            .map_err(|error| format!("序列化后台任务日志失败：{error}"))?;
        bytes.push(b'\n');

        let _guard = TASK_LOG_LOCK
            .get_or_init(|| Mutex::new(()))
            .lock()
            .map_err(|_| "后台任务日志锁已损坏。".to_owned())?;
        let report_directory = super::audit_report::locate_tool_root()
            .map_err(|error| error.to_string())?
            .join("reports")
            .join(date_folder);
        fs::create_dir_all(&report_directory)
            .map_err(|error| format!("创建后台任务日志目录失败：{error}"))?;
        let path = report_directory.join("background-tasks.jsonl");
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|error| format!("打开后台任务日志失败：{error}"))?;
        file.write_all(&bytes)
            .map_err(|error| format!("写入后台任务日志失败：{error}"))
    }
}

fn truncate_summary(summary: &str) -> String {
    const MAX_BYTES: usize = 2048;
    if summary.len() <= MAX_BYTES {
        return summary.to_owned();
    }
    let mut end = MAX_BYTES;
    while !summary.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n[日志截断]", &summary[..end])
}
