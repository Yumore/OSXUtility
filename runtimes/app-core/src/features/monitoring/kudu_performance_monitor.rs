use crate::high_resource_process::ProcessSnapshot;
use std::collections::VecDeque;
use std::time::SystemTime;

pub const PERFORMANCE_HISTORY_MAX_SAMPLES: usize = 901;
pub const PERFORMANCE_CHART_MAX_POINTS: usize = 120;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduPerformanceSystemInfo {
    pub cpu_model: String,
    pub physical_cores: u32,
    pub logical_threads: u32,
    pub total_memory_bytes: u64,
    pub os_version: String,
    pub hostname: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KuduPerformanceQuickStats {
    pub sampled_at_unix_ms: u64,
    pub cpu_percent: f64,
    pub per_core_cpu_percent: Vec<f64>,
    pub memory_used_bytes: u64,
    pub memory_total_bytes: u64,
    pub memory_percent: f64,
    pub disk_read_bytes_per_sec: Option<f64>,
    pub disk_write_bytes_per_sec: Option<f64>,
    pub network_rx_bytes_per_sec: Option<f64>,
    pub network_tx_bytes_per_sec: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KuduPerformanceProcess {
    pub process_id: u32,
    pub name: String,
    pub parent_process_id: Option<u32>,
    pub cpu_percent: f64,
    pub private_bytes: u64,
    pub process_snapshot: ProcessSnapshot,
    pub user: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KuduPerformanceTemperatures {
    pub sampled_at_unix_ms: u64,
    pub cpu_celsius: Option<f64>,
    pub cpu_max_celsius: Option<f64>,
    pub gpus: Vec<KuduGpuTemperature>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KuduGpuTemperature {
    pub name: String,
    pub celsius: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KuduPerformanceDiskHealth {
    pub device: String,
    pub model: String,
    pub disk_type: String,
    pub size_bytes: u64,
    pub temperature_celsius: Option<f64>,
    pub health_status: String,
    pub power_on_hours: Option<u64>,
    pub remaining_life_percent: Option<u8>,
    pub media_errors: Option<u64>,
}

pub trait KuduPerformanceMonitorProvider: Send + Sync {
    fn system_info(&self) -> Result<KuduPerformanceSystemInfo, String>;
    fn quick_stats(&self) -> Result<KuduPerformanceQuickStats, String>;
    fn processes(&self) -> Result<Vec<KuduPerformanceProcess>, String>;
    fn temperatures(&self) -> Result<KuduPerformanceTemperatures, String>;
    fn disk_health(&self) -> Result<Vec<KuduPerformanceDiskHealth>, String>;
}

pub fn unix_millis(time: SystemTime) -> u64 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64
}

pub fn select_history_window(
    history: &VecDeque<KuduPerformanceQuickStats>,
    window_ms: u64,
    max_points: usize,
) -> Vec<KuduPerformanceQuickStats> {
    let Some(last) = history.back() else {
        return Vec::new();
    };
    if max_points == 0 {
        return Vec::new();
    }
    if max_points == 1 {
        return vec![last.clone()];
    }
    let threshold = last.sampled_at_unix_ms.saturating_sub(window_ms);
    let visible = history
        .iter()
        .filter(|sample| sample.sampled_at_unix_ms >= threshold)
        .collect::<Vec<_>>();
    if visible.is_empty() {
        return Vec::new();
    }
    let step = visible.len().div_ceil(max_points - 1);
    let mut selected = visible
        .iter()
        .step_by(step)
        .map(|sample| (*sample).clone())
        .collect::<Vec<_>>();
    let latest_sample_is_missing = match selected.last() {
        Some(sample) => sample.sampled_at_unix_ms != last.sampled_at_unix_ms,
        None => true,
    };
    if latest_sample_is_missing {
        selected.push(last.clone());
    }
    selected
}

pub fn has_sustained_high_cpu(history: &VecDeque<KuduPerformanceQuickStats>) -> bool {
    history.len() >= 5
        && history
            .iter()
            .rev()
            .take(5)
            .all(|sample| sample.cpu_percent > 90.0)
}

#[cfg(test)]
mod tests {
    use super::{
        has_sustained_high_cpu, select_history_window, unix_millis, KuduPerformanceQuickStats,
    };
    use std::collections::VecDeque;
    use std::time::{Duration, UNIX_EPOCH};

    fn stats(sampled_at_unix_ms: u64) -> KuduPerformanceQuickStats {
        KuduPerformanceQuickStats {
            sampled_at_unix_ms,
            cpu_percent: 0.0,
            per_core_cpu_percent: Vec::new(),
            memory_used_bytes: 0,
            memory_total_bytes: 0,
            memory_percent: 0.0,
            disk_read_bytes_per_sec: None,
            disk_write_bytes_per_sec: None,
            network_rx_bytes_per_sec: None,
            network_tx_bytes_per_sec: None,
        }
    }

    #[test]
    fn performance_timestamp_uses_unix_milliseconds_and_saturates() {
        assert_eq!(unix_millis(UNIX_EPOCH + Duration::from_millis(1234)), 1234);
        assert_eq!(unix_millis(UNIX_EPOCH - Duration::from_secs(1)), 0);
    }

    #[test]
    fn history_window_uses_recorded_time_and_includes_the_boundary() {
        let history = (0..=20)
            .map(|second| stats(second * 1000))
            .collect::<VecDeque<_>>();
        let selected = select_history_window(&history, 10_000, 120);
        assert_eq!(selected.first().unwrap().sampled_at_unix_ms, 10_000);
        assert_eq!(selected.last().unwrap().sampled_at_unix_ms, 20_000);
        assert_eq!(selected.len(), 11);
    }

    #[test]
    fn history_downsampling_caps_work_and_preserves_latest_reading() {
        let history = (0..=900)
            .map(|second| stats(second * 1000))
            .collect::<VecDeque<_>>();
        let selected = select_history_window(&history, 900_000, 120);
        assert!(selected.len() <= 120);
        assert_eq!(selected.first().unwrap().sampled_at_unix_ms, 0);
        assert_eq!(selected.last().unwrap().sampled_at_unix_ms, 900_000);
        assert!(selected
            .windows(2)
            .all(|pair| { pair[0].sampled_at_unix_ms < pair[1].sampled_at_unix_ms }));
    }

    #[test]
    fn history_window_handles_empty_input_and_zero_chart_capacity() {
        assert!(select_history_window(&VecDeque::new(), 60_000, 120).is_empty());
        let history = VecDeque::from([stats(1000)]);
        assert!(select_history_window(&history, 60_000, 0).is_empty());
        let history = (0..=3)
            .map(|second| stats(second * 1000))
            .collect::<VecDeque<_>>();
        let selected = select_history_window(&history, 60_000, 1);
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].sampled_at_unix_ms, 3000);
    }

    #[test]
    fn high_cpu_alert_requires_five_latest_samples_strictly_above_ninety_percent() {
        let history = (0..4)
            .map(|second| {
                let mut sample = stats(second * 1000);
                sample.cpu_percent = 99.0;
                sample
            })
            .collect::<VecDeque<_>>();
        assert!(!has_sustained_high_cpu(&history));

        let mut history = (0..5)
            .map(|second| {
                let mut sample = stats(second * 1000);
                sample.cpu_percent = 90.1;
                sample
            })
            .collect::<VecDeque<_>>();
        assert!(has_sustained_high_cpu(&history));

        history.back_mut().unwrap().cpu_percent = 90.0;
        assert!(!has_sustained_high_cpu(&history));
    }

    #[test]
    fn high_cpu_alert_uses_only_the_five_most_recent_samples() {
        let mut history = (0..6)
            .map(|second| {
                let mut sample = stats(second * 1000);
                sample.cpu_percent = 91.0;
                sample
            })
            .collect::<VecDeque<_>>();
        history.front_mut().unwrap().cpu_percent = 0.0;
        assert!(has_sustained_high_cpu(&history));

        history.back_mut().unwrap().cpu_percent = 0.0;
        assert!(!has_sustained_high_cpu(&history));
    }
}
