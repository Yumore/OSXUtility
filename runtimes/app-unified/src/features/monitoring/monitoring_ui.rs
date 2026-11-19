use crate::{loading, material_card, menu_bar_settings, monitoring, UnifiedApp};
use eframe::egui;

fn format_uptime(language: crate::language::Language, seconds: u64) -> String {
    let total_minutes = seconds / 60;
    let days = total_minutes / (24 * 60);
    let hours = total_minutes % (24 * 60) / 60;
    let minutes = total_minutes % 60;
    let hours_unit = crate::language::text(language, "uptime_hours");
    let minutes_unit = crate::language::text(language, "uptime_minutes");
    if days > 0 {
        format!(
            "{days}{} {hours}{hours_unit} {minutes}{minutes_unit}",
            crate::language::text(language, "uptime_days")
        )
    } else {
        format!("{hours}{hours_unit} {minutes}{minutes_unit}")
    }
}

#[cfg(target_os = "macos")]
use crate::service_management;

impl UnifiedApp {
    pub(super) fn show_monitoring(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let process_termination_allowed = !self.security_operation_running();
        ui.heading(crate::language::text(language, "monitoring_title"));
        ui.label(crate::language::text(language, "monitoring_description"));
        let overlay_changed = ui.checkbox(
            &mut self.preferences.desktop_overlay_enabled,
            crate::language::text(language, "desktop_overlay_enabled"),
        );
        ui.small(crate::language::text(
            language,
            "desktop_overlay_description",
        ));
        if overlay_changed.changed() {
            self.preferences_error = self.preferences.save().err();
            if let Some(error) = self.preferences_error.as_deref() {
                self.record_preferences_save_error(error);
            }
            if self.preferences.desktop_overlay_enabled && self.monitor_snapshot.is_none() {
                self.refresh_monitoring();
            }
        }
        #[cfg(target_os = "macos")]
        self.show_menu_bar_settings(ui, language);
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
                    egui::Button::new(crate::language::text(language, "refresh_snapshot")),
                )
                .clicked();
            ui.checkbox(
                &mut self.monitor_auto_refresh,
                crate::language::text(language, "refresh_every_five_seconds"),
            );
        });
        if manual_refresh {
            self.refresh_monitoring();
        }
        if self.pending_monitoring.is_some() {
            loading(
                ui,
                crate::language::text(language, "sampling_system_metrics"),
            );
        }
        if let Some(error) = &self.monitor_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(notice) = &self.process_notice {
            match notice {
                Ok(message) => {
                    ui.colored_label(
                        app_material::success(),
                        crate::language::text(language, "process_action_succeeded"),
                    );
                    ui.small(message.as_str());
                }
                Err(message) => {
                    ui.colored_label(
                        app_material::error(),
                        localized_process_error(language, message),
                    );
                    ui.small(message.as_str());
                }
            }
        }
        if self.pending_process_termination.is_some() {
            loading(
                ui,
                crate::language::text(language, "sending_process_termination"),
            );
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(12.0);
            #[cfg(windows)]
            self.windows_kudu_performance_panel
                .show(ui, self.theme, language);
            let Some(snapshot) = &self.monitor_snapshot else {
                return;
            };
            material_card(ui, self.theme, |ui| {
                ui.strong(format!(
                    "{}: {:.1}%",
                    crate::language::text(language, "cpu_usage"),
                    snapshot.cpu_percent
                ));
                ui.label(format!(
                    "{}: {:.1} / {:.1} GiB",
                    crate::language::text(language, "memory"),
                    snapshot.used_memory as f64 / 1_073_741_824.0,
                    snapshot.total_memory as f64 / 1_073_741_824.0
                ));
                ui.small(format!(
                    "{} {}",
                    snapshot.process_count,
                    crate::language::text(language, "running_processes")
                ));
            });
            ui.add_space(12.0);
            material_card(ui, self.theme, |ui| {
                ui.strong(crate::language::text(language, "memory_breakdown"));
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!(
                        "{}: {}",
                        crate::language::text(language, "active_memory"),
                        format_bytes(snapshot.memory_active_bytes)
                    ));
                    ui.label(format!(
                        "{}: {}",
                        crate::language::text(language, "wired_memory"),
                        format_bytes(snapshot.memory_wired_bytes)
                    ));
                    ui.label(format!(
                        "{}: {}",
                        crate::language::text(language, "compressed_memory"),
                        format_bytes(snapshot.memory_compressed_bytes)
                    ));
                    ui.label(format!(
                        "{}: {}",
                        crate::language::text(language, "available_memory"),
                        format_bytes(snapshot.memory_free_bytes)
                    ));
                    #[cfg(target_os = "windows")]
                    ui.label(format!(
                        "{}: {}",
                        crate::language::text(language, "windows_nonpaged_pool"),
                        format_bytes(snapshot.memory_nonpaged_pool_bytes)
                    ));
                });
                ui.horizontal_wrapped(|ui| {
                    if let Some(pressure) = snapshot.memory_pressure {
                        ui.label(format!(
                            "{}: {}",
                            crate::language::text(language, "memory_pressure"),
                            localized_pressure(language, pressure.label())
                        ));
                    }
                    ui.label(format!(
                        "{}: {}/s",
                        crate::language::text(language, "swap_in"),
                        format_rate(snapshot.swap_in_bytes_per_second)
                    ));
                    ui.label(format!(
                        "{}: {}/s",
                        crate::language::text(language, "swap_out"),
                        format_rate(snapshot.swap_out_bytes_per_second)
                    ));
                });
            });
            if let Some(battery) = snapshot.battery {
                ui.add_space(12.0);
                material_card(ui, self.theme, |ui| {
                    ui.strong(crate::language::text(language, "battery"));
                    ui.horizontal(|ui| {
                        ui.label(format!("{:.0}%", battery.capacity_percent));
                        ui.label(if battery.is_charging {
                            crate::language::text(language, "charging")
                        } else if battery.is_plugged_in {
                            crate::language::text(language, "connected_to_power")
                        } else {
                            crate::language::text(language, "on_battery")
                        });
                    });
                    ui.add(
                        egui::ProgressBar::new((battery.capacity_percent / 100.0) as f32)
                            .desired_width(ui.available_width()),
                    );
                    ui.horizontal_wrapped(|ui| {
                        if let Some(health) = battery.health_percent {
                            ui.label(format!(
                                "{}: {health:.0}%",
                                crate::language::text(language, "battery_health")
                            ));
                        }
                        if let Some(cycles) = battery.cycle_count {
                            ui.label(format!(
                                "{}: {cycles}",
                                crate::language::text(language, "cycle_count")
                            ));
                        }
                        if let Some(minutes) = battery.estimated_time_minutes {
                            let hours = minutes / 60;
                            let remaining_minutes = minutes % 60;
                            let label = if battery.is_charging {
                                crate::language::text(language, "time_to_full")
                            } else {
                                crate::language::text(language, "time_remaining")
                            };
                            ui.label(format!("{label}: {hours}h {remaining_minutes}m"));
                        }
                    });
                });
            }
            ui.add_space(12.0);
            material_card(ui, self.theme, |ui| {
                ui.strong(crate::language::text(language, "cpu_details"));
                ui.small(format!(
                    "{}: {}",
                    crate::language::text(language, "logical_cores"),
                    snapshot.logical_core_count
                ));
                ui.small(
                    snapshot
                        .processor_name
                        .as_deref()
                        .filter(|name| !name.is_empty())
                        .unwrap_or(crate::language::text(
                            language,
                            "processor_name_unavailable",
                        )),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!(
                        "{}: {}",
                        crate::language::text(language, "user_cpu"),
                        snapshot
                            .cpu_user_percent
                            .map(|value| format!("{value:.0}%"))
                            .unwrap_or_else(|| "--".to_owned())
                    ));
                    ui.label(format!(
                        "{}: {}",
                        crate::language::text(language, "system_cpu"),
                        snapshot
                            .cpu_system_percent
                            .map(|value| format!("{value:.0}%"))
                            .unwrap_or_else(|| "--".to_owned())
                    ));
                    if let Some(thermal) = snapshot.thermal_condition {
                        ui.label(format!(
                            "{}: {}",
                            crate::language::text(language, "thermal_condition"),
                            localized_thermal(language, thermal.label())
                        ));
                    }
                });
                let load_average = snapshot
                    .load_average
                    .map(|values| format!("{:.2} / {:.2} / {:.2}", values[0], values[1], values[2]))
                    .unwrap_or_else(|| "-- / -- / --".to_owned());
                ui.label(format!(
                    "{}: {load_average}",
                    crate::language::text(language, "load_average")
                ));
                ui.add_space(8.0);
                if snapshot.per_core_cpu_percent.is_empty() {
                    ui.label(crate::language::text(language, "collecting_per_core_cpu"));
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
                                        ui.small(format!(
                                            "{} {}",
                                            crate::language::text(language, "core"),
                                            index + 1
                                        ));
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
            ui.add_space(12.0);
            material_card(ui, self.theme, |ui| {
                ui.strong(crate::language::text(language, "system_information"));
                ui.small(format!(
                    "{}: {}",
                    crate::language::text(language, "model"),
                    snapshot
                        .system_information
                        .model_identifier
                        .as_deref()
                        .unwrap_or(crate::language::text(language, "unavailable"))
                ));
                ui.small(format!(
                    "{}: {}",
                    crate::language::text(language, "processor"),
                    snapshot
                        .processor_name
                        .as_deref()
                        .filter(|name| !name.is_empty())
                        .unwrap_or(crate::language::text(
                            language,
                            "processor_name_unavailable",
                        ))
                ));
                ui.small(format!(
                    "{}: {}",
                    crate::language::text(language, "logical_cores"),
                    snapshot.logical_core_count
                ));
                ui.small(format!(
                    "{}: {}",
                    crate::language::text(language, "operating_system"),
                    snapshot
                        .system_information
                        .operating_system_version
                        .as_deref()
                        .unwrap_or(crate::language::text(language, "unavailable"))
                ));
                ui.small(format!(
                    "{}: {}",
                    crate::language::text(language, "uptime"),
                    snapshot
                        .system_information
                        .uptime_seconds
                        .map(|seconds| format_uptime(language, seconds))
                        .unwrap_or_else(
                            || crate::language::text(language, "unavailable").to_owned()
                        )
                ));
            });
            #[cfg(target_os = "macos")]
            {
                ui.add_space(12.0);
                material_card(ui, self.theme, |ui| {
                    ui.strong(crate::language::text(language, "graphics_and_cooling"));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!(
                            "{}: {}",
                            crate::language::text(language, "gpu"),
                            snapshot
                                .gpu_usage_percent
                                .map(|value| format!("{value:.1}%"))
                                .unwrap_or_else(|| "--".to_owned())
                        ));
                        ui.label(format!(
                            "{}: {}",
                            crate::language::text(language, "temperature"),
                            snapshot
                                .temperature_celsius
                                .map(|value| format!("{value:.0}°C"))
                                .unwrap_or_else(|| "--".to_owned())
                        ));
                        ui.label(format!(
                            "{}: {}",
                            crate::language::text(language, "fan"),
                            snapshot
                                .fan_speed_rpm
                                .map(|value| format!("{value:.0} RPM"))
                                .unwrap_or_else(|| "--".to_owned())
                        ));
                    });
                    ui.small(crate::language::text(
                        language,
                        "graphics_driver_readings_note",
                    ));
                });
            }
            ui.add_space(12.0);
            material_card(ui, self.theme, |ui| {
                ui.strong(format!(
                    "{} · {} {}",
                    crate::language::text(language, "recent_cpu_usage"),
                    monitoring::RECENT_CPU_HISTORY_LIMIT,
                    crate::language::text(language, "readings")
                ));
                ui.add_space(8.0);
                draw_cpu_history(ui, language, &self.monitor_cpu_history);
            });
            ui.add_space(12.0);
            if !snapshot.disks.is_empty() {
                ui.heading(crate::language::text(language, "disks"));
                for disk in &snapshot.disks {
                    material_card(ui, self.theme, |ui| {
                        ui.strong(&disk.mount);
                        ui.small(format!(
                            "{:.1} / {:.1} GiB {}",
                            disk.available as f64 / 1_073_741_824.0,
                            disk.total as f64 / 1_073_741_824.0,
                            crate::language::text(language, "disk_available_capacity")
                        ));
                    });
                    ui.add_space(8.0);
                }
            }
            if !snapshot.networks.is_empty() {
                ui.heading(crate::language::text(language, "network_interfaces"));
                ui.small(crate::language::text(language, "cumulative_system_traffic"));
                for network in &snapshot.networks {
                    material_card(ui, self.theme, |ui| {
                        ui.strong(&network.name);
                        ui.small(format!(
                            "{} {:.1} MiB · {} {:.1} MiB",
                            crate::language::text(language, "received"),
                            network.received as f64 / 1_048_576.0,
                            crate::language::text(language, "sent"),
                            network.transmitted as f64 / 1_048_576.0
                        ));
                        if let (Some(receive), Some(transmit)) =
                            (network.receive_rate, network.transmit_rate)
                        {
                            ui.small(format!(
                                "{}: ↓ {:.2} MiB/s · ↑ {:.2} MiB/s",
                                crate::language::text(language, "rate"),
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
                    "{} {}",
                    crate::language::text(language, "top_processes_by"),
                    localized_process_sort(language, self.monitor_process_sort)
                ));
                ui.selectable_value(
                    &mut self.monitor_process_sort,
                    monitoring::ProcessSort::Memory,
                    crate::language::text(language, "memory"),
                );
                ui.selectable_value(
                    &mut self.monitor_process_sort,
                    monitoring::ProcessSort::Cpu,
                    crate::language::text(language, "cpu_usage"),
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
                        "{} {} · {} {:.1}% · {} {:.1} MiB",
                        crate::language::text(language, "pid"),
                        process.pid,
                        crate::language::text(language, "cpu_usage"),
                        process.cpu_percent,
                        crate::language::text(language, "memory"),
                        process.memory as f64 / 1_048_576.0
                    ));
                    if ui
                        .add_enabled(
                            process_termination_allowed
                                && process.owned_by_current_user
                                && self.pending_process_termination.is_none()
                                && process
                                    .pid
                                    .parse::<u32>()
                                    .ok()
                                    .is_some_and(|pid| pid > 1 && pid != std::process::id()),
                            egui::Button::new(if cfg!(windows) {
                                crate::language::text(language, "force_stop")
                            } else {
                                crate::language::text(language, "terminate")
                            }),
                        )
                        .clicked()
                    {
                        selected_process = Some(process.clone());
                    }
                });
                ui.add_space(8.0);
            }
            ui.add_space(12.0);
            material_card(ui, self.theme, |ui| {
                ui.strong(crate::language::text(language, "smart_process_suggestions"));
                if snapshot.smart_kill_candidates.is_empty() {
                    ui.small(crate::language::text(
                        language,
                        "smart_process_suggestions_empty",
                    ));
                } else {
                    for process in &snapshot.smart_kill_candidates {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.strong(&process.name);
                                ui.small(format!(
                                    "{} {} · {:.0} MiB · {:.1}% {}",
                                    crate::language::text(language, "pid"),
                                    process.pid,
                                    process.memory as f64 / 1_048_576.0,
                                    process.cpu_percent,
                                    crate::language::text(language, "cpu_usage")
                                ));
                            });
                            if ui
                                .add_enabled(
                                    self.pending_process_termination.is_none()
                                        && process_termination_allowed
                                        && process.pid.parse::<u32>().ok().is_some_and(|pid| {
                                            pid > 1 && pid != std::process::id()
                                        }),
                                    egui::Button::new(crate::language::text(
                                        language,
                                        "smart_process_stop",
                                    )),
                                )
                                .clicked()
                            {
                                selected_process = Some(process.clone());
                            }
                        });
                        ui.separator();
                    }
                }
                ui.small(crate::language::text(
                    language,
                    "smart_process_suggestions_note",
                ));
            });
            if let Some(process) = selected_process {
                self.confirm_process_termination = Some(process);
            }
        });
    }

    #[cfg(target_os = "macos")]
    fn show_menu_bar_settings(&mut self, ui: &mut egui::Ui, language: crate::language::Language) {
        if let Some(error) = &self.main_app_login_item_error {
            ui.colored_label(app_material::error(), error);
        }

        let mut login_item_action = None;
        let mut open_login_items_settings = false;
        let mut refresh_login_item_status = false;
        material_card(ui, self.theme, |ui| {
            ui.strong(crate::language::text(language, "start_app_at_login"));
            ui.small(crate::language::text(language, "main_app_login_item_note"));
            let status = self.main_app_login_item_status;
            let status_text = match status {
                Some(value) if value == objc2_service_management::SMAppServiceStatus::Enabled => {
                    crate::language::text(language, "login_item_enabled")
                }
                Some(value)
                    if value == objc2_service_management::SMAppServiceStatus::RequiresApproval =>
                {
                    crate::language::text(language, "login_item_requires_approval")
                }
                Some(value)
                    if value == objc2_service_management::SMAppServiceStatus::NotRegistered =>
                {
                    crate::language::text(language, "login_item_disabled")
                }
                Some(value) if value == objc2_service_management::SMAppServiceStatus::NotFound => {
                    crate::language::text(language, "login_item_bundle_unavailable")
                }
                None if self.pending_main_app_login_item.is_some() => {
                    if self.main_app_login_item_changing {
                        crate::language::text(language, "updating_login_item")
                    } else {
                        crate::language::text(language, "checking_login_item")
                    }
                }
                None => crate::language::text(language, "login_item_unavailable"),
                Some(_) => crate::language::text(language, "login_item_unknown"),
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
                        .add_enabled(
                            !busy,
                            egui::Button::new(crate::language::text(
                                language,
                                "open_login_items_settings",
                            )),
                        )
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
                            crate::language::text(language, "remove_from_login_items")
                        } else {
                            crate::language::text(language, "start_app_at_login")
                        }),
                    )
                    .clicked()
                {
                    login_item_action = Some(!registered);
                }
                if ui
                    .add_enabled(
                        !busy,
                        egui::Button::new(crate::language::text(language, "refresh_status")),
                    )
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
            let notice = if notice == "Imported menu bar preferences from the previous macOS app." {
                crate::language::text(language, "legacy_menu_bar_preferences_imported")
            } else {
                notice.as_str()
            };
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
            ui.strong(crate::language::text(language, "menu_bar_monitoring"));
            changed |= ui
                .add_enabled(
                    self.menu_bar_settings_available,
                    egui::Checkbox::new(
                        &mut updated.enabled,
                        crate::language::text(language, "show_menu_bar_metrics"),
                    ),
                )
                .changed();
            ui.small(crate::language::text(language, "menu_bar_helper_note"));
            ui.horizontal(|ui| {
                let status_text = match self.menu_bar_agent_status {
                    Some(status) if status.stale => {
                        crate::language::text(language, "helper_bundle_missing")
                    }
                    Some(status) if status.running => {
                        crate::language::text(language, "running_in_background")
                    }
                    Some(status) if status.installed => {
                        crate::language::text(language, "installed_for_current_user")
                    }
                    Some(_) => crate::language::text(language, "not_installed"),
                    None if self.menu_bar_agent_error.is_some() => {
                        crate::language::text(language, "login_item_unavailable")
                    }
                    None => crate::language::text(language, "checking_login_item"),
                };
                ui.small(status_text);
                let is_installed = self
                    .menu_bar_agent_status
                    .is_some_and(|status| status.installed);
                let button = if is_installed {
                    crate::language::text(language, "remove_from_login_items")
                } else {
                    crate::language::text(language, "start_app_at_login")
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
            for (key, _label, supported) in menu_bar_settings::METRICS {
                let label = localized_metric_label(language, key);
                let mut enabled = updated.metrics.contains(*key);
                let response = ui.add_enabled(
                    self.menu_bar_settings_available && updated.enabled && *supported,
                    egui::Checkbox::new(&mut enabled, label),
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
                    ui.small(format!(
                        "{label}: {}",
                        crate::language::text(language, "metric_unavailable_in_monitor")
                    ));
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
        let language = self.preferences.language;
        let mut open = true;
        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new(crate::language::text(language, "confirm_process_action"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                ui.label(format!(
                    "{} {} (PID {})?",
                    if cfg!(windows) {
                        crate::language::text(language, "force_stop")
                    } else {
                        crate::language::text(language, "send_termination_signal")
                    },
                    process.name,
                    process.pid
                ));
                ui.label(crate::language::text(
                    language,
                    "process_termination_warning",
                ));
                ui.horizontal(|ui| {
                    cancel = ui
                        .button(crate::language::text(language, "cancel"))
                        .clicked();
                    confirm = ui
                        .add_enabled(
                            self.pending_process_termination.is_none(),
                            egui::Button::new(crate::language::text(language, "confirm")),
                        )
                        .clicked();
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

fn localized_process_sort(
    language: crate::language::Language,
    sort: monitoring::ProcessSort,
) -> &'static str {
    match sort.label() {
        "Memory" => crate::language::text(language, "memory"),
        "CPU" => crate::language::text(language, "cpu_usage"),
        _ => crate::language::text(language, "unavailable"),
    }
}

fn localized_pressure(language: crate::language::Language, label: &str) -> &'static str {
    let key = match label {
        "Normal" => "pressure_normal",
        "Elevated" => "pressure_warning",
        "Critical" => "pressure_critical",
        _ => return crate::language::text(language, "unavailable"),
    };
    crate::language::text(language, key)
}

fn localized_thermal(language: crate::language::Language, label: &str) -> &'static str {
    let key = match label {
        "Normal" => "thermal_normal",
        "Fair" => "thermal_fair",
        "Serious" => "thermal_serious",
        "Critical" => "thermal_critical",
        _ => return crate::language::text(language, "unavailable"),
    };
    crate::language::text(language, key)
}

fn localized_metric_label(language: crate::language::Language, key: &str) -> &'static str {
    let key = match key {
        "cpu" => "metric_cpu_usage",
        "gpu" => "metric_gpu_usage",
        "memory" => "metric_memory_usage",
        "storage" => "metric_disk_usage",
        "sensor" => "metric_temperature_sensors",
        "fan" => "metric_fan_speed",
        "network" => "metric_network_speed",
        _ => return crate::language::text(language, "unavailable"),
    };
    crate::language::text(language, key)
}

fn localized_process_error(language: crate::language::Language, error: &str) -> &'static str {
    let key = match error {
        "Invalid process ID." => "process_error_invalid_pid",
        "System and OSXUtility processes cannot be stopped here." => {
            "process_error_protected_process"
        }
        "Could not check the current user." => "process_error_current_user_unavailable",
        "Process has already exited; refresh the list." => "process_error_already_exited",
        "Process identity changed; refresh the list before retrying." => {
            "process_error_identity_changed"
        }
        "Only processes owned by the current user can be stopped here." => {
            "process_error_not_owned"
        }
        "The process rejected the termination signal." => "process_error_rejected",
        "Termination signal is unavailable on this platform." => "process_error_signal_unavailable",
        "Could not stop the process." => "process_error_stop_failed",
        "Process termination is unavailable on this platform." => {
            "process_error_unsupported_platform"
        }
        "Process action stopped unexpectedly." => "process_error_unexpected_stop",
        _ => return crate::language::text(language, "process_action_failed"),
    };
    crate::language::text(language, key)
}

fn draw_cpu_history(
    ui: &mut egui::Ui,
    language: crate::language::Language,
    points: &std::collections::VecDeque<(std::time::Instant, f32)>,
) {
    if points.len() < 2 {
        ui.label(crate::language::text(language, "cpu_history_waiting"));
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
        crate::language::text(language, "oldest"),
        egui::FontId::proportional(10.0),
        palette.text_secondary,
    );
    painter.text(
        egui::Pos2::new(plot.right(), rect.bottom() - 4.0),
        egui::Align2::RIGHT_BOTTOM,
        crate::language::text(language, "latest"),
        egui::FontId::proportional(10.0),
        palette.text_secondary,
    );
}
