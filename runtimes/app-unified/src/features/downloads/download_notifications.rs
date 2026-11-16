use std::sync::OnceLock;
use std::sync::mpsc::{self, SyncSender};

const MAX_PENDING_NOTIFICATIONS: usize = 4;

struct DesktopNotification {
    summary: String,
    body: String,
}

static NOTIFICATION_QUEUE: OnceLock<SyncSender<DesktopNotification>> = OnceLock::new();

pub(super) fn send(events: &[Result<String, String>], language: crate::language::Language) {
    if events.is_empty() {
        return;
    }

    let completed = events.iter().filter(|event| event.is_ok()).count();
    let failed = events.len().saturating_sub(completed);
    let summary = match (completed, failed, events.len()) {
        (1, 0, 1) => crate::language::text(language, "downloads_notification_completed_title"),
        (0, 1, 1) => crate::language::text(language, "downloads_notification_failed_title"),
        _ => crate::language::text(language, "downloads_notification_updated_title"),
    };
    let body = match (completed, failed) {
        (0, failed) => crate::language::text(language, "downloads_notification_failed_body")
            .replace("{}", &download_count(language, failed)),
        (completed, 0) => crate::language::text(language, "downloads_notification_completed_body")
            .replace("{}", &download_count(language, completed)),
        (completed, failed) => crate::language::text(language, "downloads_notification_mixed_body")
            .replace("{completed}", &download_count(language, completed))
            .replace("{failed}", &download_count(language, failed)),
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

fn download_count(language: crate::language::Language, count: usize) -> String {
    let noun = match language.effective() {
        crate::language::Language::SimplifiedChinese => "个下载任务",
        crate::language::Language::TraditionalChinese => "個下載工作",
        crate::language::Language::English if count == 1 => "download",
        crate::language::Language::English => "downloads",
        crate::language::Language::Italian => "download",
        crate::language::Language::Spanish => "descargas",
        crate::language::Language::French => "téléchargements",
        crate::language::Language::German => "Downloads",
        crate::language::Language::Portuguese => "downloads",
        crate::language::Language::Japanese => "件のダウンロード",
        crate::language::Language::Korean => "개 다운로드",
        crate::language::Language::System => "downloads",
    };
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
