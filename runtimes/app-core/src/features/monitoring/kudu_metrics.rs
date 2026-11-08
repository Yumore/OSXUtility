use crate::kudu_history::{parse_iso_millis, ScanHistoryEntry};
use crate::kudu_performance_monitor::KuduPerformanceQuickStats;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct KuduMetric {
    pub name: String,
    #[serde(rename = "type")]
    pub metric_type: &'static str,
    pub help: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<BTreeMap<String, String>>,
    pub value: f64,
}

pub trait KuduMetricsProvider: Send + Sync {
    fn collect(&self, version: &str) -> Result<Vec<KuduMetric>, String>;
}

pub fn collect_metrics(
    version: &str,
    architecture: &str,
    uptime_seconds: u64,
    current_stats: Option<&KuduPerformanceQuickStats>,
    history: &[ScanHistoryEntry],
) -> Vec<KuduMetric> {
    let mut metrics = vec![metric(
        "kudu_info",
        "gauge",
        "Kudu application info",
        Some(BTreeMap::from([
            ("version".to_owned(), version.to_owned()),
            ("platform".to_owned(), "win32".to_owned()),
            ("arch".to_owned(), architecture.to_owned()),
        ])),
        1.0,
    )];
    metrics.push(metric(
        "kudu_system_uptime_seconds",
        "gauge",
        "System uptime in seconds",
        None,
        uptime_seconds as f64,
    ));
    if let Some(stats) = current_stats {
        metrics.push(metric(
            "kudu_system_cpu_usage_percent",
            "gauge",
            "Current CPU usage percentage",
            None,
            round_two(stats.cpu_percent),
        ));
        metrics.push(metric(
            "kudu_system_memory_total_bytes",
            "gauge",
            "Total system memory in bytes",
            None,
            stats.memory_total_bytes as f64,
        ));
        metrics.push(metric(
            "kudu_system_memory_used_bytes",
            "gauge",
            "Used system memory in bytes",
            None,
            stats.memory_used_bytes as f64,
        ));
    }

    let history = history.iter().take(100).collect::<Vec<_>>();
    metrics.push(metric(
        "kudu_scans_total",
        "gauge",
        "Total number of scans in history",
        None,
        history.len() as f64,
    ));
    metrics.push(metric(
        "kudu_items_cleaned_total",
        "gauge",
        "Total items cleaned across history",
        None,
        history.iter().fold(0u64, |total, entry| {
            total.saturating_add(entry.total_items_cleaned)
        }) as f64,
    ));
    metrics.push(metric(
        "kudu_space_saved_bytes_total",
        "gauge",
        "Total space saved across history",
        None,
        history.iter().fold(0u64, |total, entry| {
            total.saturating_add(entry.total_space_saved)
        }) as f64,
    ));
    metrics.push(metric(
        "kudu_scan_errors_total",
        "gauge",
        "Total scan errors across history",
        None,
        history
            .iter()
            .fold(0u64, |total, entry| total.saturating_add(entry.error_count)) as f64,
    ));
    if let Some(latest) = history.first() {
        if let Ok(timestamp_millis) = parse_iso_millis(&latest.timestamp) {
            metrics.push(metric(
                "kudu_last_scan_timestamp_seconds",
                "gauge",
                "Timestamp of the most recent scan in seconds since epoch",
                None,
                timestamp_millis.div_euclid(1000) as f64,
            ));
        }
        metrics.push(metric(
            "kudu_last_scan_duration_seconds",
            "gauge",
            "Duration of the most recent scan in seconds",
            None,
            round_two(latest.duration as f64 / 1000.0),
        ));
        metrics.push(metric(
            "kudu_last_scan_items_found",
            "gauge",
            "Number of items found in the most recent scan",
            None,
            latest.total_items_found as f64,
        ));
    }
    metrics
}

pub fn format_prometheus(metrics: &[KuduMetric]) -> String {
    let mut output = String::new();
    for metric in metrics {
        output.push_str(&format!("# HELP {} {}\n", metric.name, metric.help));
        output.push_str(&format!("# TYPE {} {}\n", metric.name, metric.metric_type));
        output.push_str(&metric.name);
        if let Some(labels) = &metric.labels {
            if !labels.is_empty() {
                let labels = labels
                    .iter()
                    .map(|(name, value)| format!("{name}=\"{}\"", escape_label(value)))
                    .collect::<Vec<_>>()
                    .join(",");
                output.push_str(&format!("{{{labels}}}"));
            }
        }
        output.push_str(&format!(" {}\n\n", metric.value));
    }
    output
}

fn metric(
    name: &str,
    metric_type: &'static str,
    help: &str,
    labels: Option<BTreeMap<String, String>>,
    value: f64,
) -> KuduMetric {
    KuduMetric {
        name: name.to_owned(),
        metric_type,
        help: help.to_owned(),
        labels,
        value,
    }
}

fn round_two(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn escape_label(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

#[cfg(test)]
mod tests {
    use super::{collect_metrics, format_prometheus, KuduMetric};
    use crate::kudu_history::{HistoryEntryType, ScanHistoryEntry};
    use crate::kudu_performance_monitor::KuduPerformanceQuickStats;
    use std::collections::BTreeMap;

    fn history_entry(timestamp: &str, found: u64, cleaned: u64, saved: u64) -> ScanHistoryEntry {
        ScanHistoryEntry {
            id: format!("run-{found}"),
            entry_type: HistoryEntryType::Cleaner,
            timestamp: timestamp.to_owned(),
            duration: 1_250,
            total_items_found: found,
            total_items_cleaned: cleaned,
            total_items_skipped: 0,
            total_space_saved: saved,
            categories: Vec::new(),
            error_count: 2,
            scheduled: None,
            schedule_name: None,
            cleaned_from: None,
            cleaned_to: None,
        }
    }

    #[test]
    fn exports_legacy_metric_names_history_aggregates_and_latest_run_values() {
        let history = [
            history_entry("2026-10-23T00:00:02.999Z", 8, 3, 2048),
            history_entry("2026-10-22T00:00:00.000Z", 5, 2, 1024),
        ];
        let stats = KuduPerformanceQuickStats {
            sampled_at_unix_ms: 1,
            cpu_percent: 7.126,
            per_core_cpu_percent: Vec::new(),
            memory_used_bytes: 2_048,
            memory_total_bytes: 4_096,
            memory_percent: 50.0,
            disk_read_bytes_per_sec: None,
            disk_write_bytes_per_sec: None,
            network_rx_bytes_per_sec: None,
            network_tx_bytes_per_sec: None,
        };
        let metrics = collect_metrics("3.8.0", "x64", 42, Some(&stats), &history);
        let values = metrics
            .iter()
            .map(|metric| (metric.name.as_str(), metric.value))
            .collect::<BTreeMap<_, _>>();
        assert_eq!(values["kudu_system_cpu_usage_percent"], 7.13);
        assert_eq!(values["kudu_scans_total"], 2.0);
        assert_eq!(values["kudu_items_cleaned_total"], 5.0);
        assert_eq!(values["kudu_space_saved_bytes_total"], 3_072.0);
        assert_eq!(values["kudu_scan_errors_total"], 4.0);
        assert_eq!(values["kudu_last_scan_timestamp_seconds"], 1_792_713_602.0);
        assert_eq!(values["kudu_last_scan_duration_seconds"], 1.25);
        assert_eq!(values["kudu_last_scan_items_found"], 8.0);
        assert_eq!(metrics[0].labels.as_ref().unwrap()["arch"], "x64");
    }

    #[test]
    fn omits_live_metrics_without_a_sample_and_invalid_latest_timestamp() {
        let metrics = collect_metrics(
            "3.8.0",
            "x64",
            0,
            None,
            &[history_entry("invalid", 0, 0, 0)],
        );
        assert!(metrics.iter().all(|metric| {
            !matches!(
                metric.name.as_str(),
                "kudu_system_cpu_usage_percent"
                    | "kudu_system_memory_total_bytes"
                    | "kudu_system_memory_used_bytes"
            )
        }));
        assert!(metrics
            .iter()
            .all(|metric| metric.name != "kudu_last_scan_timestamp_seconds"));
        assert!(metrics
            .iter()
            .any(|metric| metric.name == "kudu_last_scan_duration_seconds"));
    }

    #[test]
    fn prometheus_formatter_escapes_label_values_and_keeps_metric_contract() {
        let metrics = [KuduMetric {
            name: "kudu_info".to_owned(),
            metric_type: "gauge",
            help: "Kudu application info".to_owned(),
            labels: Some(BTreeMap::from([(
                "version".to_owned(),
                "3.8\\\"\n.0".to_owned(),
            )])),
            value: 1.0,
        }];
        assert_eq!(
            format_prometheus(&metrics),
            "# HELP kudu_info Kudu application info\n# TYPE kudu_info gauge\nkudu_info{version=\"3.8\\\\\\\"\\n.0\"} 1\n\n"
        );
    }
}
