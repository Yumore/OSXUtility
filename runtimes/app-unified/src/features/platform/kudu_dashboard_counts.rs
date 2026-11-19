use app_core::kudu_history::{summarize_history, KuduScanHistoryStore};
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub(crate) struct DashboardCounts {
    pub(crate) startup_attention: Option<usize>,
    pub(crate) lifetime_items_cleaned: Option<u64>,
    pub(crate) lifetime_space_saved: Option<u64>,
    pub(crate) lifetime_scans: Option<usize>,
}

pub(crate) fn collect(history_provider: Option<Arc<dyn KuduScanHistoryStore>>) -> DashboardCounts {
    let mut counts = DashboardCounts::default();

    #[cfg(windows)]
    {
        if let Ok(report) = crate::startup::scan() {
            if !report.truncated {
                counts.startup_attention =
                    Some(report.items.iter().filter(|item| item.stale).count());
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        if let Ok(report) = crate::startup::scan_linux() {
            if !report.truncated {
                counts.startup_attention =
                    Some(report.items.iter().filter(|item| item.stale).count());
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(report) = crate::startup_macos::scan() {
            if !report.truncated {
                counts.startup_attention =
                    Some(report.items.iter().filter(|item| item.stale).count());
            }
        }
    }

    if let Some(provider) = history_provider {
        if let Ok(entries) = provider.load() {
            let summary = summarize_history(&entries);
            counts.lifetime_items_cleaned = Some(summary.items_cleaned);
            counts.lifetime_space_saved = Some(summary.space_saved);
            counts.lifetime_scans = Some(summary.total_runs);
        }
    }

    counts
}
