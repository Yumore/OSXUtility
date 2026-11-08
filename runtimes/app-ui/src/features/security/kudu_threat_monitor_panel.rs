use app_core::kudu_threat_monitor::{FlaggedConnection, FlaggedDnsEntry, ThreatSnapshot};
use app_platform_windows::WindowsKuduCloudAgent;
use eframe::egui::{self, Color32, RichText};
use std::sync::Arc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub struct KuduThreatMonitorPanel {
    agent: Arc<WindowsKuduCloudAgent>,
    last_notification: Mutex<Option<String>>,
    notification_deadline: Mutex<Option<Instant>>,
}

impl KuduThreatMonitorPanel {
    pub fn new(agent: Arc<WindowsKuduCloudAgent>) -> Self {
        Self {
            agent,
            last_notification: Mutex::new(None),
            notification_deadline: Mutex::new(None),
        }
    }

    pub fn flagged_count(&self) -> usize {
        self.agent.threat_snapshot().map_or(0, |snapshot| {
            snapshot.flagged_connections.len() + snapshot.flagged_dns.len()
        })
    }

    pub fn request_refresh(&self, context: &egui::Context) {
        if self.agent.threat_monitor_active() {
            context.request_repaint_after(Duration::from_secs(1));
        }
        if let Some(notification) = self.agent.latest_threat_notification() {
            if let Ok(mut last) = self.last_notification.lock() {
                if last.as_deref() != Some(notification.as_str()) {
                    *last = Some(notification.clone());
                    if let Ok(mut deadline) = self.notification_deadline.lock() {
                        *deadline = Some(Instant::now() + Duration::from_secs(6));
                    }
                }
            }
        } else {
            if let Ok(mut last) = self.last_notification.lock() {
                *last = None;
            }
            if let Ok(mut deadline) = self.notification_deadline.lock() {
                *deadline = None;
            }
        }
        let active = self
            .notification_deadline
            .lock()
            .ok()
            .and_then(|deadline| *deadline)
            .is_some_and(|deadline| Instant::now() < deadline);
        if active {
            context.request_repaint_after(Duration::from_millis(200));
            if let Some(notification) = self.agent.latest_threat_notification() {
                egui::Area::new(egui::Id::new("kudu_threat_monitor_notification"))
                    .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-16.0, 16.0))
                    .interactable(false)
                    .show(context, |ui| {
                        egui::Frame::popup(ui.style())
                            .fill(Color32::from_rgb(255, 247, 232))
                            .show(ui, |ui| {
                                ui.strong(
                                    RichText::new("Kudu 威胁监控")
                                        .color(Color32::from_rgb(153, 46, 50)),
                                );
                                ui.label(notification);
                            });
                    });
            }
        }
    }

    pub fn show(&self, ui: &mut egui::Ui, context: &egui::Context) {
        let snapshot = self.agent.threat_snapshot();
        ui.label("连接到 Kudu Cloud 后按 30 秒扫描 TCP 连接、按 60 秒扫描 DNS 缓存。");
        ui.add_space(10.0);

        if !self.agent.threat_monitor_active() {
            let status = self.agent.status();
            let message =
                if status.state != app_core::kudu_cloud::KuduCloudConnectionState::Connected {
                    "需要先连接 Kudu Cloud；扫描仅在云连接期间运行。"
                } else {
                    "监控当前未运行：共享偏好已关闭，或尚未加载有效黑名单。"
                };
            ui.colored_label(Color32::from_rgb(153, 102, 27), message);
            context.request_repaint_after(Duration::from_secs(1));
            return;
        }

        if let Some(message) = self.agent.latest_threat_notification() {
            ui.group(|ui| {
                ui.strong(RichText::new("最近本机提示").color(Color32::from_rgb(153, 46, 50)));
                ui.label(message);
            });
            ui.add_space(8.0);
        }
        if let Some(snapshot) = snapshot {
            render_summary(ui, &snapshot);
            ui.add_space(8.0);
            render_connections(ui, &snapshot.flagged_connections);
            ui.add_space(8.0);
            render_dns(ui, &snapshot.flagged_dns);
        } else {
            ui.label("尚无威胁监控快照。");
        }
        context.request_repaint_after(Duration::from_secs(1));
    }
}

fn render_summary(ui: &mut egui::Ui, snapshot: &ThreatSnapshot) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(format!(
                "黑名单版本：{}",
                snapshot.blacklist_version.as_deref().unwrap_or("未知")
            ));
            ui.label(format!("可疑连接：{}", snapshot.flagged_connections.len()));
            ui.label(format!("可疑 DNS：{}", snapshot.flagged_dns.len()));
        });
        ui.label(format!(
            "最近 TCP 扫描：{}",
            snapshot
                .last_connection_scan_at
                .as_deref()
                .unwrap_or("尚未扫描")
        ));
        ui.label(format!(
            "最近 DNS 扫描：{}",
            snapshot.last_dns_scan_at.as_deref().unwrap_or("尚未扫描")
        ));
    });
}

fn render_connections(ui: &mut egui::Ui, connections: &[FlaggedConnection]) {
    ui.strong("可疑 TCP 连接");
    if connections.is_empty() {
        ui.label("未发现匹配黑名单的连接。");
        return;
    }
    egui::ScrollArea::vertical()
        .max_height(250.0)
        .show(ui, |ui| {
            egui::Grid::new("kudu_threat_connections")
                .striped(true)
                .show(ui, |ui| {
                    for label in ["远端地址", "端口", "PID", "匹配规则", "类型", "发现时间"]
                    {
                        crate::material::table_header(ui, label);
                    }
                    ui.end_row();
                    for item in connections {
                        ui.monospace(&item.remote_address);
                        ui.label(item.remote_port.to_string());
                        ui.label(
                            item.pid
                                .map_or_else(|| "未知".to_owned(), |pid| pid.to_string()),
                        );
                        ui.monospace(&item.matched_rule);
                        ui.label(match item.match_type {
                            app_core::kudu_threat_monitor::ThreatMatchType::Ip => "IP",
                            app_core::kudu_threat_monitor::ThreatMatchType::Cidr => "CIDR",
                        });
                        ui.label(&item.detected_at);
                        ui.end_row();
                    }
                });
        });
}

fn render_dns(ui: &mut egui::Ui, entries: &[FlaggedDnsEntry]) {
    ui.strong("可疑 DNS 缓存");
    if entries.is_empty() {
        ui.label("未发现匹配黑名单的 DNS 条目。");
        return;
    }
    egui::ScrollArea::vertical()
        .max_height(220.0)
        .show(ui, |ui| {
            egui::Grid::new("kudu_threat_dns")
                .striped(true)
                .show(ui, |ui| {
                    for label in ["域名", "解析地址", "匹配规则", "发现时间"] {
                        crate::material::table_header(ui, label);
                    }
                    ui.end_row();
                    for item in entries {
                        ui.monospace(&item.domain);
                        ui.monospace(item.resolved_address.as_deref().unwrap_or("未知"));
                        ui.monospace(&item.matched_rule);
                        ui.label(&item.detected_at);
                        ui.end_row();
                    }
                });
        });
}
