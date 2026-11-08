use eframe::egui::{self, Color32, RichText};

const COLOR_GOOD: Color32 = Color32::from_rgb(37, 119, 79);
const COLOR_WARNING: Color32 = Color32::from_rgb(155, 100, 0);
const COLOR_DANGER: Color32 = Color32::from_rgb(179, 38, 30);
const COLOR_MUTED: Color32 = crate::material::text_secondary();

#[derive(Clone, Debug, Default, PartialEq)]
pub struct KuduDashboardSnapshot {
    pub hostname: Option<String>,
    pub os_version: Option<String>,
    pub cpu_percent: Option<f64>,
    pub memory_used_bytes: Option<u64>,
    pub memory_total_bytes: Option<u64>,
    pub system_drive_label: Option<String>,
    pub system_drive_free_bytes: Option<u64>,
    pub system_drive_total_bytes: Option<u64>,
    pub real_time_protection_enabled: Option<bool>,
    pub active_threat_count: Option<usize>,
    pub last_protection_scan: Option<String>,
    pub startup_attention_count: Option<usize>,
    pub available_update_count: Option<usize>,
    pub lifetime_space_saved_bytes: Option<u64>,
    pub lifetime_items_cleaned: Option<u64>,
    pub lifetime_scans: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KuduDashboardProtectionStatus {
    Protected,
    NeedsAttention,
    Unknown,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KuduDashboardViewModel {
    pub cpu_percent: Option<u8>,
    pub memory_percent: Option<u8>,
    pub system_drive_used_percent: Option<u8>,
    pub protection_status: KuduDashboardProtectionStatus,
}

pub fn build_view_model(snapshot: &KuduDashboardSnapshot) -> KuduDashboardViewModel {
    let memory_percent = match (snapshot.memory_used_bytes, snapshot.memory_total_bytes) {
        (Some(used), Some(total)) => percentage_from_used_total(used, total),
        _ => None,
    };
    let system_drive_used_percent = match (
        snapshot.system_drive_free_bytes,
        snapshot.system_drive_total_bytes,
    ) {
        (Some(free), Some(total)) if free <= total => {
            percentage_from_used_total(total - free, total)
        }
        _ => None,
    };

    KuduDashboardViewModel {
        cpu_percent: sanitize_percent(snapshot.cpu_percent),
        memory_percent,
        system_drive_used_percent,
        protection_status: protection_status(
            snapshot.real_time_protection_enabled,
            snapshot.active_threat_count,
            snapshot
                .last_protection_scan
                .as_deref()
                .is_some_and(|timestamp| !timestamp.trim().is_empty()),
        ),
    }
}

pub fn percentage_from_used_total(used: u64, total: u64) -> Option<u8> {
    if total == 0 || used > total {
        return None;
    }
    let scaled = u128::from(used) * 100 + u128::from(total) / 2;
    Some((scaled / u128::from(total)) as u8)
}

pub fn sanitize_percent(value: Option<f64>) -> Option<u8> {
    value
        .filter(|value| value.is_finite() && (0.0..=100.0).contains(value))
        .map(|value| value.round() as u8)
}

pub fn protection_status(
    real_time_protection_enabled: Option<bool>,
    active_threat_count: Option<usize>,
    has_completed_scan: bool,
) -> KuduDashboardProtectionStatus {
    if real_time_protection_enabled == Some(false)
        || active_threat_count.is_some_and(|count| count > 0)
    {
        return KuduDashboardProtectionStatus::NeedsAttention;
    }
    if real_time_protection_enabled == Some(true)
        && active_threat_count == Some(0)
        && has_completed_scan
    {
        return KuduDashboardProtectionStatus::Protected;
    }
    KuduDashboardProtectionStatus::Unknown
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub fn show(ui: &mut egui::Ui, snapshot: &KuduDashboardSnapshot) {
    let model = build_view_model(snapshot);
    ui.label(
        "只读查看设备资源与防护状态。此页面不会执行清理或系统变更。其他功能可从上方直接切换。",
    );
    ui.add_space(10.0);

    show_device_identity(ui, snapshot);
    ui.separator();
    show_resource_cards(ui, snapshot, &model);
    ui.separator();
    show_security_status(ui, snapshot, model.protection_status);
    ui.separator();
    show_lifetime_summary(ui, snapshot);
}

fn show_device_identity(ui: &mut egui::Ui, snapshot: &KuduDashboardSnapshot) {
    ui.horizontal_wrapped(|ui| {
        ui.strong("设备");
        ui.label(snapshot.hostname.as_deref().unwrap_or("名称不可用"));
        ui.separator();
        ui.strong("系统");
        ui.label(snapshot.os_version.as_deref().unwrap_or("版本不可用"));
    });
}

fn show_resource_cards(
    ui: &mut egui::Ui,
    snapshot: &KuduDashboardSnapshot,
    model: &KuduDashboardViewModel,
) {
    ui.columns(3, |columns| {
        let memory_value = match (snapshot.memory_used_bytes, snapshot.memory_total_bytes) {
            (Some(used), Some(total)) => {
                format!("{} / {}", format_bytes(used), format_bytes(total))
            }
            (Some(used), None) => format!("{} / 总量未知", format_bytes(used)),
            _ => "不可用".to_owned(),
        };
        let memory_detail = model
            .memory_percent
            .map(|value| format!("已用 {value}%"))
            .or_else(|| {
                (snapshot.memory_used_bytes.is_some() || snapshot.memory_total_bytes.is_some())
                    .then_some("占用比例不可用".to_owned())
            });
        let drive_value = snapshot
            .system_drive_free_bytes
            .map(format_bytes)
            .unwrap_or_else(|| "不可用".to_owned());
        let drive_detail = match (
            snapshot.system_drive_label.as_deref(),
            snapshot.system_drive_total_bytes,
        ) {
            (Some(label), Some(total)) => format!("{label} · 总量 {}", format_bytes(total)),
            (Some(label), None) => format!("{label} · 总量未知"),
            (None, Some(total)) => format!("系统盘 · 总量 {}", format_bytes(total)),
            (None, None) => "系统盘容量不可用".to_owned(),
        };

        show_resource_card(
            &mut columns[0],
            "CPU 使用率",
            model.cpu_percent.map(|value| format!("{value}%")),
            None,
            model.cpu_percent,
            70,
        );
        show_resource_card(
            &mut columns[1],
            "内存",
            Some(memory_value),
            memory_detail,
            model.memory_percent,
            80,
        );
        show_resource_card(
            &mut columns[2],
            "系统盘可用空间",
            Some(drive_value),
            Some(drive_detail),
            model.system_drive_used_percent,
            90,
        );
    });
}

fn show_resource_card(
    ui: &mut egui::Ui,
    title: &str,
    value: Option<String>,
    detail: Option<String>,
    used_percent: Option<u8>,
    attention_threshold: u8,
) {
    ui.strong(title);
    ui.add_space(4.0);
    ui.label(
        RichText::new(value.as_deref().unwrap_or("不可用"))
            .size(18.0)
            .strong(),
    );
    if let Some(detail) = detail.as_deref() {
        ui.label(RichText::new(detail).small().color(COLOR_MUTED));
    }
    if let Some(percent) = used_percent {
        let status_color = if percent >= attention_threshold {
            COLOR_WARNING
        } else {
            COLOR_GOOD
        };
        ui.label(
            RichText::new(if percent >= attention_threshold {
                "使用率偏高"
            } else {
                "使用率正常"
            })
            .small()
            .color(status_color),
        );
        ui.add(egui::ProgressBar::new(percent as f32 / 100.0).text(format!("{percent}%")));
    } else if detail.is_none() {
        ui.label(RichText::new("尚无可用采样").small().color(COLOR_MUTED));
    }
}

fn show_security_status(
    ui: &mut egui::Ui,
    snapshot: &KuduDashboardSnapshot,
    status: KuduDashboardProtectionStatus,
) {
    ui.horizontal(|ui| {
        ui.strong("安全状态");
        ui.label(
            RichText::new(protection_status_label(status))
                .strong()
                .color(protection_status_color(status)),
        );
    });
    ui.add_space(4.0);
    ui.label(format!(
        "实时防护：{} · 未处理威胁：{}",
        optional_bool_label(snapshot.real_time_protection_enabled),
        snapshot
            .active_threat_count
            .map(|count| count.to_string())
            .unwrap_or_else(|| "未知".to_owned())
    ));
    ui.label(format!(
        "最近扫描：{}",
        snapshot
            .last_protection_scan
            .as_deref()
            .unwrap_or("无可用记录")
    ));
}

fn show_lifetime_summary(ui: &mut egui::Ui, snapshot: &KuduDashboardSnapshot) {
    ui.strong("累计活动");
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(format!(
            "释放空间：{}",
            snapshot
                .lifetime_space_saved_bytes
                .map(format_bytes)
                .unwrap_or_else(|| "不可用".to_owned())
        ));
        ui.separator();
        ui.label(format!(
            "处理项目：{}",
            optional_count_label(snapshot.lifetime_items_cleaned)
        ));
        ui.separator();
        ui.label(format!(
            "扫描次数：{}",
            optional_count_label(snapshot.lifetime_scans)
        ));
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(format!(
            "启动项待复核：{}",
            optional_count_label(snapshot.startup_attention_count)
        ));
        ui.separator();
        ui.label(format!(
            "可用软件更新：{}",
            optional_count_label(snapshot.available_update_count)
        ));
    });
}

fn protection_status_label(status: KuduDashboardProtectionStatus) -> &'static str {
    match status {
        KuduDashboardProtectionStatus::Protected => "检查信息完整",
        KuduDashboardProtectionStatus::NeedsAttention => "需要复核",
        KuduDashboardProtectionStatus::Unknown => "信息不足",
    }
}

fn protection_status_color(status: KuduDashboardProtectionStatus) -> Color32 {
    match status {
        KuduDashboardProtectionStatus::Protected => COLOR_GOOD,
        KuduDashboardProtectionStatus::NeedsAttention => COLOR_DANGER,
        KuduDashboardProtectionStatus::Unknown => COLOR_WARNING,
    }
}

fn optional_bool_label(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "已启用",
        Some(false) => "未启用",
        None => "未知",
    }
}

fn optional_count_label(value: Option<impl ToString>) -> String {
    value
        .map(|count| count.to_string())
        .unwrap_or_else(|| "不可用".to_owned())
}

#[cfg(test)]
mod tests {
    use super::{
        build_view_model, format_bytes, percentage_from_used_total, protection_status,
        sanitize_percent, KuduDashboardProtectionStatus, KuduDashboardSnapshot,
    };

    #[test]
    fn dashboard_metrics_are_unknown_when_inputs_are_missing_or_invalid() {
        let snapshot = KuduDashboardSnapshot {
            cpu_percent: Some(f64::NAN),
            memory_used_bytes: Some(10),
            memory_total_bytes: Some(0),
            system_drive_free_bytes: Some(11),
            system_drive_total_bytes: Some(10),
            ..KuduDashboardSnapshot::default()
        };

        let model = build_view_model(&snapshot);

        assert_eq!(model.cpu_percent, None);
        assert_eq!(model.memory_percent, None);
        assert_eq!(model.system_drive_used_percent, None);
        assert_eq!(
            model.protection_status,
            KuduDashboardProtectionStatus::Unknown
        );
    }

    #[test]
    fn dashboard_usage_percentages_round_and_reject_out_of_range_values() {
        assert_eq!(sanitize_percent(Some(74.6)), Some(75));
        assert_eq!(sanitize_percent(Some(-0.1)), None);
        assert_eq!(sanitize_percent(Some(100.1)), None);
        assert_eq!(percentage_from_used_total(3, 4), Some(75));
        assert_eq!(percentage_from_used_total(5, 4), None);
        assert_eq!(percentage_from_used_total(0, 0), None);
    }

    #[test]
    fn dashboard_view_model_derives_only_from_complete_capacity_pairs() {
        let snapshot = KuduDashboardSnapshot {
            cpu_percent: Some(42.4),
            memory_used_bytes: Some(3 * 1024_u64.pow(3)),
            memory_total_bytes: Some(8 * 1024_u64.pow(3)),
            system_drive_free_bytes: Some(40),
            system_drive_total_bytes: Some(100),
            real_time_protection_enabled: Some(true),
            active_threat_count: Some(0),
            last_protection_scan: Some("2026-10-24 12:34".to_owned()),
            ..KuduDashboardSnapshot::default()
        };

        let model = build_view_model(&snapshot);

        assert_eq!(model.cpu_percent, Some(42));
        assert_eq!(model.memory_percent, Some(38));
        assert_eq!(model.system_drive_used_percent, Some(60));
        assert_eq!(
            model.protection_status,
            KuduDashboardProtectionStatus::Protected
        );
    }

    #[test]
    fn protection_requires_enabled_realtime_protection_zero_threats_and_scan() {
        assert_eq!(
            protection_status(Some(true), Some(0), true),
            KuduDashboardProtectionStatus::Protected
        );
        assert_eq!(
            protection_status(Some(false), Some(0), true),
            KuduDashboardProtectionStatus::NeedsAttention
        );
        assert_eq!(
            protection_status(Some(true), Some(2), true),
            KuduDashboardProtectionStatus::NeedsAttention
        );
        assert_eq!(
            protection_status(Some(true), Some(0), false),
            KuduDashboardProtectionStatus::Unknown
        );
        assert_eq!(
            build_view_model(&KuduDashboardSnapshot {
                real_time_protection_enabled: Some(true),
                active_threat_count: Some(0),
                last_protection_scan: Some("  ".to_owned()),
                ..KuduDashboardSnapshot::default()
            })
            .protection_status,
            KuduDashboardProtectionStatus::Unknown
        );
        assert_eq!(
            protection_status(None, None, false),
            KuduDashboardProtectionStatus::Unknown
        );
    }

    #[test]
    fn dashboard_byte_format_uses_binary_units() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1536), "1.5 KiB");
        assert_eq!(format_bytes(1024_u64.pow(3)), "1.0 GiB");
    }
}
