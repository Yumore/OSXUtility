use app_core::kudu_history::KuduHistoryProvider;
use app_core::kudu_metrics::{collect_metrics, KuduMetric, KuduMetricsProvider};
use app_core::kudu_performance_monitor::KuduPerformanceMonitorProvider;
#[cfg(windows)]
use std::thread;
#[cfg(windows)]
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default)]
pub struct WindowsKuduMetrics;

impl KuduMetricsProvider for WindowsKuduMetrics {
    fn collect(&self, version: &str) -> Result<Vec<KuduMetric>, String> {
        #[cfg(windows)]
        {
            collect_windows_metrics(version)
        }
        #[cfg(not(windows))]
        {
            let _ = version;
            Err("Kudu Prometheus metrics are only available on Windows.".to_owned())
        }
    }
}

#[cfg(windows)]
fn collect_windows_metrics(version: &str) -> Result<Vec<KuduMetric>, String> {
    use windows::Win32::System::SystemInformation::GetTickCount64;

    let monitor = crate::WindowsKuduPerformanceMonitor::default();
    let current_stats = match monitor.quick_stats() {
        Ok(_) => {
            thread::sleep(Duration::from_secs(1));
            monitor.quick_stats().ok()
        }
        Err(_) => None,
    };
    let history = crate::WindowsKuduHistory::default()
        .load()
        .unwrap_or_default();
    Ok(collect_metrics(
        version,
        process_architecture(),
        unsafe { GetTickCount64() / 1000 },
        current_stats.as_ref(),
        &history,
    ))
}

#[cfg(windows)]
fn process_architecture() -> &'static str {
    if cfg!(target_arch = "x86_64") {
        "x64"
    } else if cfg!(target_arch = "x86") {
        "ia32"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else if cfg!(target_arch = "arm") {
        "arm"
    } else {
        "unknown"
    }
}
