use app_core::kudu_cloud::KuduCloudConnectionState;
use app_core::kudu_threat_monitor::{FlaggedConnection, FlaggedDnsEntry, ThreatSnapshot};
use app_material::ThemeMode;
use app_platform_windows::WindowsKuduCloudAgent;
use eframe::egui::{self};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) struct WindowsKuduThreatMonitorPanel {
    agent: Arc<WindowsKuduCloudAgent>,
    last_notification: Option<String>,
    notification_deadline: Option<Instant>,
}

impl WindowsKuduThreatMonitorPanel {
    pub(super) fn new(agent: Arc<WindowsKuduCloudAgent>) -> Self {
        Self {
            agent,
            last_notification: None,
            notification_deadline: None,
        }
    }

    pub(super) fn flagged_count(&self) -> usize {
        self.agent.threat_snapshot().map_or(0, |snapshot| {
            snapshot.flagged_connections.len() + snapshot.flagged_dns.len()
        })
    }

    pub(super) fn poll_notifications(&mut self, context: &egui::Context, theme: ThemeMode) {
        if self.agent.threat_monitor_active() {
            context.request_repaint_after(Duration::from_secs(1));
        }
        if let Some(notification) = self.agent.latest_threat_notification() {
            if self.last_notification.as_deref() != Some(notification.as_str()) {
                self.last_notification = Some(notification.clone());
                self.notification_deadline = Some(Instant::now() + Duration::from_secs(6));
            }
        } else {
            self.last_notification = None;
            self.notification_deadline = None;
        }

        let notification_is_active = self
            .notification_deadline
            .is_some_and(|deadline| Instant::now() < deadline);
        if notification_is_active {
            context.request_repaint_after(Duration::from_millis(200));
            if let Some(notification) = self.agent.latest_threat_notification() {
                egui::Area::new(egui::Id::new("kudu_threat_monitor_notification"))
                    .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-16.0, 16.0))
                    .interactable(false)
                    .show(context, |ui| {
                        crate::material_card(ui, theme, |ui| {
                            ui.colored_label(app_material::error(), "Kudu threat monitor");
                            ui.label(notification);
                        });
                    });
            }
        }
    }

    pub(super) fn show(&self, ui: &mut egui::Ui, context: &egui::Context, theme: ThemeMode) {
        ui.heading(format!(
            "Kudu threat monitor · {} flagged",
            self.flagged_count()
        ));
        ui.label("Scans TCP connections every 30 seconds and the DNS cache every 60 seconds while Kudu Cloud is connected.");
        ui.add_space(8.0);

        if !self.agent.threat_monitor_active() {
            let status = self.agent.status();
            let message = if status.state != KuduCloudConnectionState::Connected {
                "Connect Kudu Cloud first. Threat scans run only while connected."
            } else {
                "Monitoring is inactive because the shared preference is off or no valid blacklist is loaded."
            };
            ui.colored_label(app_material::warning(), message);
            context.request_repaint_after(Duration::from_secs(1));
            return;
        }

        if let Some(message) = self.agent.latest_threat_notification() {
            crate::material_card(ui, theme, |ui| {
                ui.colored_label(app_material::error(), "Latest local alert");
                ui.label(message);
            });
            ui.add_space(8.0);
        }

        if let Some(snapshot) = self.agent.threat_snapshot() {
            render_summary(ui, &snapshot);
            ui.add_space(8.0);
            render_connections(ui, &snapshot.flagged_connections);
            ui.add_space(8.0);
            render_dns(ui, &snapshot.flagged_dns);
        } else {
            crate::loading(ui, "Waiting for the first threat-monitor snapshot...");
        }
        context.request_repaint_after(Duration::from_secs(1));
    }
}

fn render_summary(ui: &mut egui::Ui, snapshot: &ThreatSnapshot) {
    ui.horizontal_wrapped(|ui| {
        ui.label(format!(
            "Blacklist version: {}",
            snapshot.blacklist_version.as_deref().unwrap_or("Unknown")
        ));
        ui.label(format!(
            "Suspicious connections: {}",
            snapshot.flagged_connections.len()
        ));
        ui.label(format!(
            "Suspicious DNS entries: {}",
            snapshot.flagged_dns.len()
        ));
    });
    ui.label(format!(
        "Last TCP scan: {}",
        snapshot
            .last_connection_scan_at
            .as_deref()
            .unwrap_or("Not scanned")
    ));
    ui.label(format!(
        "Last DNS scan: {}",
        snapshot
            .last_dns_scan_at
            .as_deref()
            .unwrap_or("Not scanned")
    ));
}

fn render_connections(ui: &mut egui::Ui, connections: &[FlaggedConnection]) {
    ui.strong("Suspicious TCP connections");
    if connections.is_empty() {
        ui.label("No connections matched the blacklist.");
        return;
    }
    egui::ScrollArea::vertical()
        .max_height(250.0)
        .show(ui, |ui| {
            egui::Grid::new("unified_kudu_threat_connections")
                .striped(true)
                .show(ui, |ui| {
                    for label in [
                        "Remote address",
                        "Port",
                        "PID",
                        "Matched rule",
                        "Type",
                        "Detected",
                    ] {
                        ui.strong(label);
                    }
                    ui.end_row();
                    for item in connections {
                        ui.monospace(&item.remote_address);
                        ui.label(item.remote_port.to_string());
                        ui.label(
                            item.pid
                                .map_or_else(|| "Unknown".to_owned(), |pid| pid.to_string()),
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
    ui.strong("Suspicious DNS cache entries");
    if entries.is_empty() {
        ui.label("No DNS entries matched the blacklist.");
        return;
    }
    egui::ScrollArea::vertical()
        .max_height(220.0)
        .show(ui, |ui| {
            egui::Grid::new("unified_kudu_threat_dns")
                .striped(true)
                .show(ui, |ui| {
                    for label in ["Domain", "Resolved address", "Matched rule", "Detected"] {
                        ui.strong(label);
                    }
                    ui.end_row();
                    for item in entries {
                        ui.monospace(&item.domain);
                        ui.monospace(item.resolved_address.as_deref().unwrap_or("Unknown"));
                        ui.monospace(&item.matched_rule);
                        ui.label(&item.detected_at);
                        ui.end_row();
                    }
                });
        });
}
