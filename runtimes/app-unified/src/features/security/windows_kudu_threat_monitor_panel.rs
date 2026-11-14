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

    pub(super) fn poll_notifications(
        &mut self,
        context: &egui::Context,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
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
                            ui.colored_label(
                                app_material::error(),
                                crate::language::text(language, "threat_monitor_title_short"),
                            );
                            ui.label(notification);
                        });
                    });
            }
        }
    }

    pub(super) fn show(
        &self,
        ui: &mut egui::Ui,
        context: &egui::Context,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
        let text = |key| crate::language::text(language, key);
        ui.heading(
            text("threat_monitor_title").replace("{count}", &self.flagged_count().to_string()),
        );
        ui.label(text("threat_monitor_description"));
        ui.add_space(8.0);

        if !self.agent.threat_monitor_active() {
            let status = self.agent.status();
            let message = if status.state != KuduCloudConnectionState::Connected {
                text("threat_monitor_connect_first")
            } else {
                text("threat_monitor_inactive")
            };
            ui.colored_label(app_material::warning(), message);
            context.request_repaint_after(Duration::from_secs(1));
            return;
        }

        if let Some(message) = self.agent.latest_threat_notification() {
            crate::material_card(ui, theme, |ui| {
                ui.colored_label(app_material::error(), text("threat_monitor_latest_alert"));
                ui.label(message);
            });
            ui.add_space(8.0);
        }

        if let Some(snapshot) = self.agent.threat_snapshot() {
            render_summary(ui, &snapshot, language);
            ui.add_space(8.0);
            render_connections(ui, &snapshot.flagged_connections, language);
            ui.add_space(8.0);
            render_dns(ui, &snapshot.flagged_dns, language);
        } else {
            crate::loading(ui, text("threat_monitor_waiting"));
        }
        context.request_repaint_after(Duration::from_secs(1));
    }
}

fn render_summary(
    ui: &mut egui::Ui,
    snapshot: &ThreatSnapshot,
    language: crate::language::Language,
) {
    let text = |key| crate::language::text(language, key);
    ui.horizontal_wrapped(|ui| {
        ui.label(
            text("threat_monitor_blacklist_version").replace(
                "{version}",
                snapshot
                    .blacklist_version
                    .as_deref()
                    .unwrap_or(text("threat_monitor_unknown")),
            ),
        );
        ui.label(
            text("threat_monitor_connection_count")
                .replace("{}", &snapshot.flagged_connections.len().to_string()),
        );
        ui.label(
            text("threat_monitor_dns_count").replace("{}", &snapshot.flagged_dns.len().to_string()),
        );
    });
    ui.label(
        text("threat_monitor_last_tcp_scan").replace(
            "{time}",
            snapshot
                .last_connection_scan_at
                .as_deref()
                .unwrap_or(text("threat_monitor_not_scanned")),
        ),
    );
    ui.label(
        text("threat_monitor_last_dns_scan").replace(
            "{time}",
            snapshot
                .last_dns_scan_at
                .as_deref()
                .unwrap_or(text("threat_monitor_not_scanned")),
        ),
    );
}

fn render_connections(
    ui: &mut egui::Ui,
    connections: &[FlaggedConnection],
    language: crate::language::Language,
) {
    let text = |key| crate::language::text(language, key);
    ui.strong(text("threat_monitor_suspicious_connections"));
    if connections.is_empty() {
        ui.label(text("threat_monitor_no_connections"));
        return;
    }
    egui::ScrollArea::vertical()
        .max_height(250.0)
        .show(ui, |ui| {
            egui::Grid::new("unified_kudu_threat_connections")
                .striped(true)
                .show(ui, |ui| {
                    for key in [
                        "threat_monitor_remote_address",
                        "threat_monitor_port",
                        "threat_monitor_pid",
                        "threat_monitor_matched_rule",
                        "threat_monitor_type",
                        "threat_monitor_detected",
                    ] {
                        ui.strong(text(key));
                    }
                    ui.end_row();
                    for item in connections {
                        ui.monospace(&item.remote_address);
                        ui.label(item.remote_port.to_string());
                        ui.label(item.pid.map_or_else(
                            || text("threat_monitor_unknown").to_owned(),
                            |pid| pid.to_string(),
                        ));
                        ui.monospace(&item.matched_rule);
                        ui.label(match item.match_type {
                            app_core::kudu_threat_monitor::ThreatMatchType::Ip => {
                                text("threat_monitor_match_ip")
                            }
                            app_core::kudu_threat_monitor::ThreatMatchType::Cidr => {
                                text("threat_monitor_match_cidr")
                            }
                        });
                        ui.label(&item.detected_at);
                        ui.end_row();
                    }
                });
        });
}

fn render_dns(ui: &mut egui::Ui, entries: &[FlaggedDnsEntry], language: crate::language::Language) {
    let text = |key| crate::language::text(language, key);
    ui.strong(text("threat_monitor_suspicious_dns"));
    if entries.is_empty() {
        ui.label(text("threat_monitor_no_dns"));
        return;
    }
    egui::ScrollArea::vertical()
        .max_height(220.0)
        .show(ui, |ui| {
            egui::Grid::new("unified_kudu_threat_dns")
                .striped(true)
                .show(ui, |ui| {
                    for key in [
                        "threat_monitor_domain",
                        "threat_monitor_resolved_address",
                        "threat_monitor_matched_rule",
                        "threat_monitor_detected",
                    ] {
                        ui.strong(text(key));
                    }
                    ui.end_row();
                    for item in entries {
                        ui.monospace(&item.domain);
                        ui.monospace(
                            item.resolved_address
                                .as_deref()
                                .unwrap_or(text("threat_monitor_unknown")),
                        );
                        ui.monospace(&item.matched_rule);
                        ui.label(&item.detected_at);
                        ui.end_row();
                    }
                });
        });
}
