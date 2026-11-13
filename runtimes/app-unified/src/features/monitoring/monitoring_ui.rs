use crate::{loading, material_card, menu_bar_settings, monitoring, UnifiedApp};
use eframe::egui;

#[cfg(target_os = "macos")]
use crate::service_management;

impl UnifiedApp {
    pub(super) fn show_monitoring(&mut self, ui: &mut egui::Ui) {
        ui.heading("Monitoring");
        ui.label("Current CPU, memory, disk, network, and process usage.");
        #[cfg(target_os = "macos")]
        self.show_menu_bar_settings(ui);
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
        if let Some(notice) = &self.process_notice {
            match notice {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(message) => {
                    ui.colored_label(app_material::error(), message);
                }
            }
        }
        if self.pending_process_termination.is_some() {
            loading(ui, "Sending process termination request...");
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
            material_card(ui, self.theme, |ui| {
                ui.strong("Memory breakdown");
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!(
                        "Active: {}",
                        format_bytes(snapshot.memory_active_bytes)
                    ));
                    ui.label(format!(
                        "Wired: {}",
                        format_bytes(snapshot.memory_wired_bytes)
                    ));
                    ui.label(format!(
                        "Compressed: {}",
                        format_bytes(snapshot.memory_compressed_bytes)
                    ));
                    ui.label(format!(
                        "Available: {}",
                        format_bytes(snapshot.memory_free_bytes)
                    ));
                });
                ui.horizontal_wrapped(|ui| {
                    if let Some(pressure) = snapshot.memory_pressure {
                        ui.label(format!("Pressure: {}", pressure.label()));
                    }
                    ui.label(format!(
                        "Swap in: {}/s",
                        format_rate(snapshot.swap_in_bytes_per_second)
                    ));
                    ui.label(format!(
                        "Swap out: {}/s",
                        format_rate(snapshot.swap_out_bytes_per_second)
                    ));
                });
            });
            if let Some(battery) = snapshot.battery {
                ui.add_space(12.0);
                material_card(ui, self.theme, |ui| {
                    ui.strong("Battery");
                    ui.horizontal(|ui| {
                        ui.label(format!("{:.0}%", battery.capacity_percent));
                        ui.label(if battery.is_charging {
                            "Charging"
                        } else if battery.is_plugged_in {
                            "Connected to power"
                        } else {
                            "On battery"
                        });
                    });
                    ui.add(
                        egui::ProgressBar::new((battery.capacity_percent / 100.0) as f32)
                            .desired_width(ui.available_width()),
                    );
                    ui.horizontal_wrapped(|ui| {
                        if let Some(health) = battery.health_percent {
                            ui.label(format!("Health: {health:.0}%"));
                        }
                        if let Some(cycles) = battery.cycle_count {
                            ui.label(format!("Cycle count: {cycles}"));
                        }
                        if let Some(minutes) = battery.estimated_time_minutes {
                            let hours = minutes / 60;
                            let remaining_minutes = minutes % 60;
                            let label = if battery.is_charging {
                                "Time to full"
                            } else {
                                "Time remaining"
                            };
                            ui.label(format!("{label}: {hours}h {remaining_minutes}m"));
                        }
                    });
                });
            }
            ui.add_space(12.0);
            material_card(ui, self.theme, |ui| {
                ui.strong("CPU details");
                ui.small(format!("{} logical cores", snapshot.logical_core_count));
                ui.small(
                    snapshot
                        .processor_name
                        .as_deref()
                        .filter(|name| !name.is_empty())
                        .unwrap_or("Processor name unavailable"),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!(
                        "User: {}",
                        snapshot
                            .cpu_user_percent
                            .map(|value| format!("{value:.0}%"))
                            .unwrap_or_else(|| "--".to_owned())
                    ));
                    ui.label(format!(
                        "System: {}",
                        snapshot
                            .cpu_system_percent
                            .map(|value| format!("{value:.0}%"))
                            .unwrap_or_else(|| "--".to_owned())
                    ));
                    if let Some(thermal) = snapshot.thermal_condition {
                        ui.label(format!("Thermal condition: {}", thermal.label()));
                    }
                });
                let load_average = snapshot
                    .load_average
                    .map(|values| format!("{:.2} / {:.2} / {:.2}", values[0], values[1], values[2]))
                    .unwrap_or_else(|| "-- / -- / --".to_owned());
                ui.label(format!("Load average · 1 / 5 / 15 min: {load_average}"));
                ui.add_space(8.0);
                if snapshot.per_core_cpu_percent.is_empty() {
                    ui.label("Collecting per-core CPU statistics…");
                } else {
                    let column_count = (ui.available_width() / 150.0).floor() as usize;
                    let column_count = column_count.clamp(1, 6);
                    egui::Grid::new("monitor-per-core-cpu")
                        .num_columns(column_count)
                        .spacing([12.0, 8.0])
                        .show(ui, |ui| {
                            for (index, usage) in snapshot.per_core_cpu_percent.iter().enumerate() {
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.small(format!("Core {}", index + 1));
                                        ui.add_space(4.0);
                                        ui.small(format!("{usage:.0}%"));
                                    });
                                    ui.add(
                                        egui::ProgressBar::new(usage / 100.0).desired_width(128.0),
                                    );
                                });
                                if (index + 1) % column_count == 0 {
                                    ui.end_row();
                                }
                            }
                            if snapshot.per_core_cpu_percent.len() % column_count != 0 {
                                ui.end_row();
                            }
                        });
                }
            });
            #[cfg(target_os = "macos")]
            {
                ui.add_space(12.0);
                material_card(ui, self.theme, |ui| {
                    ui.strong("Graphics and cooling");
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!(
                            "GPU: {}",
                            snapshot
                                .gpu_usage_percent
                                .map(|value| format!("{value:.1}%"))
                                .unwrap_or_else(|| "--".to_owned())
                        ));
                        ui.label(format!(
                            "Temperature: {}",
                            snapshot
                                .temperature_celsius
                                .map(|value| format!("{value:.0}°C"))
                                .unwrap_or_else(|| "--".to_owned())
                        ));
                        ui.label(format!(
                            "Fan: {}",
                            snapshot
                                .fan_speed_rpm
                                .map(|value| format!("{value:.0} RPM"))
                                .unwrap_or_else(|| "--".to_owned())
                        ));
                    });
                    ui.small("Readings depend on values exposed by the graphics driver.");
                });
            }
            ui.add_space(12.0);
            material_card(ui, self.theme, |ui| {
                ui.strong(format!(
                    "Recent CPU usage · last {} readings",
                    monitoring::RECENT_CPU_HISTORY_LIMIT
                ));
                ui.add_space(8.0);
                draw_cpu_history(ui, &self.monitor_cpu_history);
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
            ui.horizontal(|ui| {
                ui.heading(format!(
                    "Top processes by {}",
                    self.monitor_process_sort.label()
                ));
                ui.selectable_value(
                    &mut self.monitor_process_sort,
                    monitoring::ProcessSort::Memory,
                    "Memory",
                );
                ui.selectable_value(
                    &mut self.monitor_process_sort,
                    monitoring::ProcessSort::Cpu,
                    "CPU",
                );
            });
            let processes = match self.monitor_process_sort {
                monitoring::ProcessSort::Memory => &snapshot.processes_by_memory,
                monitoring::ProcessSort::Cpu => &snapshot.processes,
            };
            let mut selected_process = None;
            for process in processes {
                material_card(ui, self.theme, |ui| {
                    ui.strong(&process.name);
                    ui.small(format!(
                        "PID {} · CPU {:.1}% · Memory {:.1} MiB",
                        process.pid,
                        process.cpu_percent,
                        process.memory as f64 / 1_048_576.0
                    ));
                    if ui
                        .add_enabled(
                            process.owned_by_current_user
                                && self.pending_process_termination.is_none()
                                && process
                                    .pid
                                    .parse::<u32>()
                                    .ok()
                                    .is_some_and(|pid| pid > 1 && pid != std::process::id()),
                            egui::Button::new(if cfg!(windows) {
                                "Force stop"
                            } else {
                                "Terminate"
                            }),
                        )
                        .clicked()
                    {
                        selected_process = Some(process.clone());
                    }
                });
                ui.add_space(8.0);
            }
            if let Some(process) = selected_process {
                self.confirm_process_termination = Some(process);
            }
        });
    }

    #[cfg(target_os = "macos")]
    fn show_menu_bar_settings(&mut self, ui: &mut egui::Ui) {
        if let Some(error) = &self.main_app_login_item_error {
            ui.colored_label(app_material::error(), error);
        }

        let mut login_item_action = None;
        let mut open_login_items_settings = false;
        let mut refresh_login_item_status = false;
        material_card(ui, self.theme, |ui| {
            ui.strong("Start OSXUtility at login");
            ui.small(
                "This opens the main app when you log in. It is separate from the menu bar helper.",
            );
            let status = self.main_app_login_item_status;
            let status_text = match status {
                Some(value) if value == objc2_service_management::SMAppServiceStatus::Enabled => {
                    "OSXUtility is registered and enabled."
                }
                Some(value)
                    if value == objc2_service_management::SMAppServiceStatus::RequiresApproval =>
                {
                    "Approve OSXUtility in System Settings → General → Login Items."
                }
                Some(value)
                    if value == objc2_service_management::SMAppServiceStatus::NotRegistered =>
                {
                    "OSXUtility will not start when you log in."
                }
                Some(value) if value == objc2_service_management::SMAppServiceStatus::NotFound => {
                    "macOS cannot register this app from its current bundle."
                }
                None if self.pending_main_app_login_item.is_some() => {
                    if self.main_app_login_item_changing {
                        "Updating login item..."
                    } else {
                        "Checking login item status..."
                    }
                }
                None => "Login item status is unavailable.",
                Some(_) => "macOS returned an unknown login item status.",
            };
            ui.label(status_text);
            ui.horizontal(|ui| {
                let busy = self.pending_main_app_login_item.is_some();
                let registered = matches!(
                    status,
                    Some(objc2_service_management::SMAppServiceStatus::Enabled)
                        | Some(objc2_service_management::SMAppServiceStatus::RequiresApproval)
                );
                if status == Some(objc2_service_management::SMAppServiceStatus::RequiresApproval) {
                    if ui
                        .add_enabled(!busy, egui::Button::new("Open Login Items Settings"))
                        .clicked()
                    {
                        open_login_items_settings = true;
                    }
                }
                let can_change = matches!(
                    status,
                    Some(objc2_service_management::SMAppServiceStatus::NotRegistered)
                        | Some(objc2_service_management::SMAppServiceStatus::Enabled)
                        | Some(objc2_service_management::SMAppServiceStatus::RequiresApproval)
                );
                if ui
                    .add_enabled(
                        !busy && can_change,
                        egui::Button::new(if registered {
                            "Remove from login items"
                        } else {
                            "Start at login"
                        }),
                    )
                    .clicked()
                {
                    login_item_action = Some(!registered);
                }
                if ui
                    .add_enabled(!busy, egui::Button::new("Refresh status"))
                    .clicked()
                {
                    refresh_login_item_status = true;
                }
            });
        });
        if open_login_items_settings {
            self.main_app_login_item_error = service_management::open_login_items_settings().err();
        }
        if let Some(enabled) = login_item_action {
            self.queue_main_app_login_item_change(enabled);
        }
        if refresh_login_item_status {
            self.queue_main_app_login_item_status();
        }

        if let Some(error) = &self.menu_bar_tray_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(notice) = &self.menu_bar_settings_notice {
            ui.colored_label(app_material::success(), notice);
        }
        if let Some(error) = &self.menu_bar_settings_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(error) = &self.menu_bar_agent_error {
            ui.colored_label(app_material::error(), error);
        }

        let mut updated = self.menu_bar_settings.clone();
        let mut changed = false;
        let mut agent_action = None;
        material_card(ui, self.theme, |ui| {
            ui.strong("Menu bar monitoring");
            changed |= ui
                .add_enabled(
                    self.menu_bar_settings_available,
                    egui::Checkbox::new(&mut updated.enabled, "Show metrics in the menu bar"),
                )
                .changed();
            ui.small("The Rust helper can keep monitoring after the main window closes and start when you log in.");
            ui.horizontal(|ui| {
                let status_text = match self.menu_bar_agent_status {
                    Some(status) if status.stale => "Installed, but the helper bundle is missing",
                    Some(status) if status.running => "Running in the background",
                    Some(status) if status.installed => "Installed for the current user",
                    Some(_) => "Not installed",
                    None if self.menu_bar_agent_error.is_some() => "Login item status unavailable",
                    None => "Checking login item status...",
                };
                ui.small(status_text);
                let is_installed = self
                    .menu_bar_agent_status
                    .is_some_and(|status| status.installed);
                let button = if is_installed {
                    "Remove from login items"
                } else {
                    "Start at login"
                };
                if ui
                    .add_enabled(
                        self.pending_menu_bar_agent.is_none(),
                        egui::Button::new(button),
                    )
                    .clicked()
                {
                    agent_action = Some(!is_installed);
                }
            });
            ui.separator();
            for (key, label, supported) in menu_bar_settings::METRICS {
                let mut enabled = updated.metrics.contains(*key);
                let response = ui.add_enabled(
                    self.menu_bar_settings_available && updated.enabled && *supported,
                    egui::Checkbox::new(&mut enabled, *label),
                );
                if response.changed() {
                    changed = true;
                    if enabled {
                        updated.metrics.insert((*key).to_owned());
                    } else {
                        updated.metrics.remove(*key);
                    }
                }
                if !supported {
                    ui.small(format!("{label}: unavailable in the current monitor."));
                }
            }
        });

        if changed {
            match menu_bar_settings::save(&updated) {
                Ok(()) => {
                    self.menu_bar_settings = updated;
                    self.menu_bar_settings_notice = None;
                    self.menu_bar_settings_error = None;
                    if self.menu_bar_settings.enabled
                        && self.menu_bar_settings_available
                        && !self
                            .menu_bar_agent_status
                            .is_some_and(|status| status.installed && !status.stale)
                    {
                        if self.pending_menu_bar_agent.is_some() {
                            self.menu_bar_agent_start_after_check = true;
                        } else {
                            self.queue_menu_bar_agent_change(true);
                        }
                    }
                }
                Err(error) => self.menu_bar_settings_error = Some(error),
            }
        }
        if let Some(enabled) = agent_action {
            self.queue_menu_bar_agent_change(enabled);
        }
    }

    pub(super) fn show_process_confirmation(&mut self, context: &egui::Context) {
        let Some(process) = self.confirm_process_termination.clone() else {
            return;
        };
        let mut open = true;
        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new("Confirm process action").collapsible(false).resizable(false).open(&mut open).show(context, |ui| {
            ui.label(format!("{} {} (PID {})?", if cfg!(windows) { "Force stop" } else { "Send a termination signal to" }, process.name, process.pid));
            ui.label("Unsaved work in this process may be lost. The process identity and owner will be checked again.");
            ui.horizontal(|ui| {
                cancel = ui.button("Cancel").clicked();
                confirm = ui.add_enabled(self.pending_process_termination.is_none(), egui::Button::new("Confirm")).clicked();
            });
        });
        if cancel || !open {
            self.confirm_process_termination = None;
        }
        if confirm {
            self.confirm_process_termination = None;
            self.process_notice = None;
            self.process_termination_target = Some(process.clone());
            let (sender, receiver) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = sender.send(crate::monitoring::terminate(&process));
            });
            self.pending_process_termination = Some(receiver);
        }
    }

    pub(super) fn poll_process_termination(&mut self, context: &egui::Context) {
        let Some(receiver) = &self.pending_process_termination else {
            return;
        };
        match receiver.try_recv() {
            Ok(result) => {
                let process = self.process_termination_target.take();
                if let Some(process) = process {
                    let detail = result
                        .as_ref()
                        .map(String::as_str)
                        .unwrap_or_else(|error| error.as_str());
                    self.record_automation_action("Terminate Process", &process.name, detail);
                }
                self.process_notice = Some(result);
                self.pending_process_termination = None;
                if self.pending_monitoring.is_none() {
                    self.refresh_monitoring();
                }
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                if let Some(process) = self.process_termination_target.take() {
                    self.record_automation_action(
                        "Terminate Process",
                        &process.name,
                        "Process action stopped unexpectedly.",
                    );
                }
                self.process_notice = Some(Err("Process action stopped unexpectedly.".into()));
                self.pending_process_termination = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                context.request_repaint_after(std::time::Duration::from_millis(100))
            }
        }
    }
}

fn format_bytes(bytes: Option<u64>) -> String {
    let Some(bytes) = bytes else {
        return "--".to_owned();
    };
    const GIB: f64 = 1_073_741_824.0;
    const MIB: f64 = 1_048_576.0;
    if bytes >= 1_073_741_824 {
        format!("{:.2} GiB", bytes as f64 / GIB)
    } else if bytes >= 1_048_576 {
        format!("{:.1} MiB", bytes as f64 / MIB)
    } else {
        format!("{bytes} B")
    }
}

fn format_rate(bytes_per_second: Option<f64>) -> String {
    let Some(bytes_per_second) = bytes_per_second.filter(|value| value.is_finite()) else {
        return "--".to_owned();
    };
    if bytes_per_second >= 1_048_576.0 {
        format!("{:.1} MiB", bytes_per_second / 1_048_576.0)
    } else if bytes_per_second >= 1024.0 {
        format!("{:.1} KiB", bytes_per_second / 1024.0)
    } else {
        format!("{bytes_per_second:.0} B")
    }
}

fn draw_cpu_history(
    ui: &mut egui::Ui,
    points: &std::collections::VecDeque<(std::time::Instant, f32)>,
) {
    if points.len() < 2 {
        ui.label("CPU history appears as the monitor collects readings.");
        ui.add_space(86.0);
        return;
    }

    let width = ui.available_width().max(160.0);
    let (response, painter) =
        ui.allocate_painter(egui::Vec2::new(width, 150.0), egui::Sense::hover());
    let rect = response.rect.shrink(8.0);
    let palette = app_material::palette(if ui.visuals().dark_mode {
        app_material::ThemeMode::Dark
    } else {
        app_material::ThemeMode::Light
    });
    painter.rect_filled(rect, 8.0, palette.surface);
    let plot = egui::Rect::from_min_max(
        egui::Pos2::new(rect.left() + 34.0, rect.top() + 10.0),
        egui::Pos2::new(rect.right() - 8.0, rect.bottom() - 22.0),
    );
    for (fraction, label) in [(0.0, "0%"), (0.5, "50%"), (1.0, "100%")] {
        let y = egui::lerp(plot.bottom()..=plot.top(), fraction);
        painter.line_segment(
            [
                egui::Pos2::new(plot.left(), y),
                egui::Pos2::new(plot.right(), y),
            ],
            egui::Stroke::new(1.0_f32, palette.outline_variant),
        );
        painter.text(
            egui::Pos2::new(rect.left() + 4.0, y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(10.0),
            palette.text_secondary,
        );
    }
    let first = points.front().map(|(at, _)| *at).unwrap();
    let last = points.back().map(|(at, _)| *at).unwrap();
    let duration = last.saturating_duration_since(first).as_secs_f32();
    let last_index = (points.len() - 1) as f32;
    let line = points
        .iter()
        .enumerate()
        .map(|(index, (captured_at, usage))| {
            let elapsed = captured_at.saturating_duration_since(first).as_secs_f32();
            let x_fraction = if duration > 0.0 {
                elapsed / duration
            } else {
                index as f32 / last_index
            };
            let y_fraction = usage.clamp(0.0, 100.0) / 100.0;
            egui::Pos2::new(
                plot.left() + plot.width() * x_fraction,
                plot.bottom() - plot.height() * y_fraction,
            )
        })
        .collect::<Vec<_>>();
    painter.add(egui::Shape::line(
        line,
        egui::Stroke::new(2.0_f32, palette.primary),
    ));
    painter.text(
        egui::Pos2::new(plot.left(), rect.bottom() - 4.0),
        egui::Align2::LEFT_BOTTOM,
        "Oldest",
        egui::FontId::proportional(10.0),
        palette.text_secondary,
    );
    painter.text(
        egui::Pos2::new(plot.right(), rect.bottom() - 4.0),
        egui::Align2::RIGHT_BOTTOM,
        "Latest",
        egui::FontId::proportional(10.0),
        palette.text_secondary,
    );
}
