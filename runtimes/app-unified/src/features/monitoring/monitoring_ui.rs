use crate::{loading, material_card, UnifiedApp};
use eframe::egui;

impl UnifiedApp {
    pub(super) fn show_monitoring(&mut self, ui: &mut egui::Ui) {
        ui.heading("Monitoring");
        ui.label("Current CPU, memory, disk, network, and process usage.");
        if !self.monitor_loaded {
            self.refresh_monitoring();
        }
        if self.monitor_auto_refresh {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs(1));
            if self.pending_monitoring.is_none()
                && self
                    .monitor_last_refresh
                    .is_some_and(|last| last.elapsed() >= std::time::Duration::from_secs(5))
            {
                self.refresh_monitoring();
            }
        }
        let mut manual_refresh = false;
        ui.horizontal(|ui| {
            manual_refresh = ui
                .add_enabled(
                    self.pending_monitoring.is_none(),
                    egui::Button::new("Refresh snapshot"),
                )
                .clicked();
            ui.checkbox(&mut self.monitor_auto_refresh, "Refresh every 5 seconds");
        });
        if manual_refresh {
            self.refresh_monitoring();
        }
        if self.pending_monitoring.is_some() {
            loading(ui, "Sampling system metrics...");
        }
        if let Some(error) = &self.monitor_error {
            ui.colored_label(app_material::error(), error);
        }
        let Some(snapshot) = &self.monitor_snapshot else {
            return;
        };
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(12.0);
            material_card(ui, self.theme, |ui| {
                ui.strong(format!("CPU: {:.1}%", snapshot.cpu_percent));
                ui.label(format!(
                    "Memory: {:.1} / {:.1} GiB",
                    snapshot.used_memory as f64 / 1_073_741_824.0,
                    snapshot.total_memory as f64 / 1_073_741_824.0
                ));
                ui.small(format!("{} running processes", snapshot.process_count));
            });
            ui.add_space(12.0);
            if !snapshot.disks.is_empty() {
                ui.heading("Disks");
                for disk in &snapshot.disks {
                    material_card(ui, self.theme, |ui| {
                        ui.strong(&disk.mount);
                        ui.small(format!(
                            "{:.1} / {:.1} GiB available",
                            disk.available as f64 / 1_073_741_824.0,
                            disk.total as f64 / 1_073_741_824.0
                        ));
                    });
                    ui.add_space(8.0);
                }
            }
            if !snapshot.networks.is_empty() {
                ui.heading("Network interfaces");
                ui.small("Cumulative traffic reported by the system.");
                for network in &snapshot.networks {
                    material_card(ui, self.theme, |ui| {
                        ui.strong(&network.name);
                        ui.small(format!(
                            "Received {:.1} MiB · Sent {:.1} MiB",
                            network.received as f64 / 1_048_576.0,
                            network.transmitted as f64 / 1_048_576.0
                        ));
                        if let (Some(receive), Some(transmit)) =
                            (network.receive_rate, network.transmit_rate)
                        {
                            ui.small(format!(
                                "Rate: ↓ {:.2} MiB/s · ↑ {:.2} MiB/s",
                                receive / 1_048_576.0,
                                transmit / 1_048_576.0
                            ));
                        }
                    });
                    ui.add_space(8.0);
                }
            }
            ui.heading("Top processes by CPU");
            for process in &snapshot.processes {
                material_card(ui, self.theme, |ui| {
                    ui.strong(&process.name);
                    ui.small(format!(
                        "PID {} · CPU {:.1}% · Memory {:.1} MiB",
                        process.pid,
                        process.cpu_percent,
                        process.memory as f64 / 1_048_576.0
                    ));
                });
                ui.add_space(8.0);
            }
        });
    }
}
