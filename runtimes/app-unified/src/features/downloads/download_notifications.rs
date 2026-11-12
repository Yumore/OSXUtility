use std::sync::mpsc::{self, SyncSender};
use std::sync::OnceLock;

const MAX_PENDING_NOTIFICATIONS: usize = 4;

struct DesktopNotification {
    summary: String,
    body: String,
}

static NOTIFICATION_QUEUE: OnceLock<SyncSender<DesktopNotification>> = OnceLock::new();

pub(super) fn send(events: &[Result<String, String>]) {
    if events.is_empty() {
        return;
    }

    let completed = events.iter().filter(|event| event.is_ok()).count();
    let failed = events.len().saturating_sub(completed);
    let summary = match (completed, failed, events.len()) {
        (1, 0, 1) => "Download completed",
        (0, 1, 1) => "Download failed",
        _ => "Downloads updated",
    };
    let body = match (completed, failed) {
        (0, failed) => format!(
            "{} failed. Open OSXUtility to review task details.",
            download_count(failed)
        ),
        (completed, 0) => format!(
            "{} completed. Open OSXUtility to review task details.",
            download_count(completed)
        ),
        (completed, failed) => format!(
            "{} completed; {} failed. Open OSXUtility to review task details.",
            download_count(completed),
            download_count(failed)
        ),
    };

    if let Err(error) = notification_queue().try_send(DesktopNotification {
        summary: summary.to_owned(),
        body,
    }) {
        match error {
            mpsc::TrySendError::Full(_) => {
                eprintln!("Download notification queue is full; this update was skipped.");
            }
            mpsc::TrySendError::Disconnected(_) => {
                eprintln!("Download notification worker is unavailable.");
            }
        }
    }
}

fn download_count(count: usize) -> String {
    let noun = if count == 1 { "download" } else { "downloads" };
    format!("{count} {noun}")
}

fn notification_queue() -> &'static SyncSender<DesktopNotification> {
    NOTIFICATION_QUEUE.get_or_init(|| {
        let (sender, receiver) =
            mpsc::sync_channel::<DesktopNotification>(MAX_PENDING_NOTIFICATIONS);
        if let Err(error) = std::thread::Builder::new()
            .name("osxutility-notifications".into())
            .spawn(move || {
                for notification in receiver {
                    if let Err(error) = show_notification(&notification.summary, &notification.body)
                    {
                        eprintln!("Could not show download notification: {error}");
                    }
                }
            })
        {
            eprintln!("Could not start download notification worker: {error}");
        }
        sender
    })
}

fn show_notification(summary: &str, body: &str) -> Result<(), String> {
    #[cfg(windows)]
    app_platform_windows::ensure_windows_notification_identity()?;

    let mut notification = notify_rust::Notification::new();
    #[cfg(windows)]
    notification.app_id(app_platform_windows::WINDOWS_NOTIFICATION_APP_ID);
    notification
        .summary(summary)
        .body(body)
        .show()
        .map(|_| ())
        .map_err(|error| error.to_string())
}
