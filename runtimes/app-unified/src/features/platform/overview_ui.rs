use crate::{material_card, UnifiedApp};
use app_material::palette;
use eframe::egui::{self, RichText};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum OverviewMode {
    Overview,
    KuduDashboard,
}

impl UnifiedApp {
    pub(super) fn show_overview(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(
                    self.overview_mode == OverviewMode::Overview,
                    crate::language::text(language, "overview"),
                )
                .clicked()
            {
                self.overview_mode = OverviewMode::Overview;
            }
            let entered_dashboard = ui
                .selectable_label(
                    self.overview_mode == OverviewMode::KuduDashboard,
                    crate::language::text(language, "kudu_dashboard"),
                )
                .clicked();
            if entered_dashboard {
                self.overview_mode = OverviewMode::KuduDashboard;
                if self.dashboard_counts.is_none() && self.pending_dashboard_counts.is_none() {
                    self.refresh_dashboard_counts();
                }
                if self.monitor_snapshot.is_none() && self.pending_monitoring.is_none() {
                    self.refresh_monitoring();
                }
                if !self.defender_loaded {
                    self.refresh_defender_status();
                }
            }
        });
        ui.add_space(12.0);

        match self.overview_mode {
            OverviewMode::Overview => self.show_system_overview(ui),
            OverviewMode::KuduDashboard => self.show_kudu_dashboard(ui),
        }
    }

    fn show_system_overview(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let theme = self.theme;
        ui.heading(crate::language::text(language, "system_overview"));
        ui.horizontal(|ui| {
            ui.label(format!("{} ·", self.platform.snapshot.name));
            if self.pending_scan.is_some() && self.applications.is_empty() {
                ui.spinner();
                ui.label(crate::language::text(language, "apps_scanning"));
            } else {
                ui.label(format!(
                    "{} {}",
                    self.applications.len(),
                    crate::language::text(language, "installed_applications")
                ));
            }
        });
        ui.add_space(16.0);
        ui.heading(crate::language::text(language, "available_integrations"));
        ui.add_space(8.0);
        for capability in &self.platform.capabilities {
            material_card(ui, self.theme, |ui| {
                ui.horizontal(|ui| {
                    let color = if capability.available {
                        app_material::success()
                    } else {
                        app_material::warning()
                    };
                    ui.label(RichText::new("●").color(color));
                    ui.strong(capability.name);
                    ui.label(
                        RichText::new(capability.detail).color(palette(self.theme).text_secondary),
                    );
                });
            });
            ui.add_space(8.0);
        }
        if let Some(panel) = &mut self.windows_system_audit_panel {
            let context = ui.ctx().clone();
            panel.show(ui, &context, language, theme);
        }
    }

    fn show_kudu_dashboard(&mut self, ui: &mut egui::Ui) {
        self.poll_dashboard_counts(ui.ctx());
        let language = self.preferences.language;
        ui.heading(crate::language::text(language, "kudu_dashboard"));
        ui.label(crate::language::text(language, "read_only_dashboard"));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.pending_monitoring.is_none(),
                    egui::Button::new(crate::language::text(language, "refresh_resources")),
                )
                .clicked()
            {
                self.refresh_monitoring();
            }
            if ui
                .add_enabled(
                    self.pending_defender_status.is_none(),
                    egui::Button::new(crate::language::text(language, "refresh_protection")),
                )
                .clicked()
            {
                self.refresh_defender_status();
            }
            if ui
                .add_enabled(
                    self.pending_dashboard_counts.is_none(),
                    egui::Button::new(crate::language::text(language, "refresh_dashboard_counts")),
                )
                .clicked()
            {
                self.dashboard_counts = None;
                self.refresh_dashboard_counts();
            }
        });
        ui.add_space(8.0);

        let hostname = std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .unwrap_or_else(|_| crate::language::text(language, "unavailable").to_owned());
        material_card(ui, self.theme, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(crate::language::text(language, "device"));
                ui.label(hostname);
                ui.separator();
                ui.strong(crate::language::text(language, "system"));
                ui.label(&self.platform.snapshot.name);
            });
        });
        ui.add_space(8.0);

        match self.monitor_snapshot.as_ref() {
            Some(snapshot) => {
                let cpu_percent = finite_percent(f64::from(snapshot.cpu_percent));
                let memory_percent = percentage(snapshot.used_memory, snapshot.total_memory);
                let system_disk = find_system_disk(&snapshot.disks);

                ui.columns(3, |columns| {
                    show_metric_card(
                        &mut columns[0],
                        self.theme,
                        language,
                        crate::language::text(language, "cpu_usage"),
                        cpu_percent.map(|value| format!("{value}%")),
                        cpu_percent,
                    );
                    show_metric_card(
                        &mut columns[1],
                        self.theme,
                        language,
                        crate::language::text(language, "memory"),
                        Some(format!(
                            "{} / {}",
                            format_bytes(snapshot.used_memory),
                            format_bytes(snapshot.total_memory)
                        )),
                        memory_percent,
                    );
                    show_metric_card(
                        &mut columns[2],
                        self.theme,
                        language,
                        crate::language::text(language, "system_disk_available"),
                        system_disk.map(|disk| {
                            format!("{} · {}", disk.mount, format_bytes(disk.available))
                        }),
                        system_disk.and_then(|disk| {
                            disk.total
                                .checked_sub(disk.available)
                                .and_then(|used| percentage(used, disk.total))
                        }),
                    );
                });
                if let Some(error) = self.monitor_error.as_deref() {
                    ui.colored_label(app_material::warning(), error);
                }
            }
            None if self.pending_monitoring.is_some() => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::language::text(language, "loading_resources"));
                });
            }
            None => {
                ui.label(
                    self.monitor_error
                        .as_deref()
                        .unwrap_or(crate::language::text(
                            language,
                            "resource_not_available_yet",
                        )),
                );
            }
        }

        ui.add_space(8.0);
        show_defender_status(ui, self.theme, language, self.defender_status.as_ref());

        ui.add_space(12.0);
        ui.heading(crate::language::text(language, "dashboard_activity"));
        let counts = self.dashboard_counts.as_ref();
        let loading = counts.is_none() && self.pending_dashboard_counts.is_some();
        if loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::language::text(language, "loading_dashboard_counts"));
            });
        }
        let value = |value: Option<String>| {
            if loading {
                Some(crate::language::text(language, "loading_dashboard_counts").to_owned())
            } else {
                value
            }
        };
        ui.columns(4, |columns| {
            show_metric_card(
                &mut columns[0],
                self.theme,
                language,
                crate::language::text(language, "startup_attention"),
                value(
                    counts
                        .and_then(|counts| counts.startup_attention.map(|count| count.to_string())),
                ),
                None,
            );
            show_metric_card(
                &mut columns[1],
                self.theme,
                language,
                crate::language::text(language, "lifetime_items_cleaned"),
                value(counts.and_then(|counts| {
                    counts.lifetime_items_cleaned.map(|count| count.to_string())
                })),
                None,
            );
            show_metric_card(
                &mut columns[2],
                self.theme,
                language,
                crate::language::text(language, "lifetime_space_saved"),
                value(counts.and_then(|counts| counts.lifetime_space_saved.map(format_bytes))),
                None,
            );
            show_metric_card(
                &mut columns[3],
                self.theme,
                language,
                crate::language::text(language, "lifetime_scans"),
                value(
                    counts.and_then(|counts| counts.lifetime_scans.map(|count| count.to_string())),
                ),
                None,
            );
        });
    }
}

fn show_metric_card(
    ui: &mut egui::Ui,
    theme: app_material::ThemeMode,
    language: crate::language::Language,
    title: &str,
    value: Option<String>,
    percent: Option<u8>,
) {
    material_card(ui, theme, |ui| {
        ui.strong(title);
        ui.add_space(4.0);
        ui.label(
            RichText::new(
                value
                    .as_deref()
                    .unwrap_or(crate::language::text(language, "unavailable")),
            )
            .size(18.0),
        );
        if let Some(percent) = percent {
            ui.add(
                egui::ProgressBar::new(f32::from(percent) / 100.0).text(format!(
                    "{} {percent}%",
                    crate::language::text(language, "usage")
                )),
            );
        }
    });
}

fn show_defender_status(
    ui: &mut egui::Ui,
    theme: app_material::ThemeMode,
    language: crate::language::Language,
    status: Option<&app_core::defender_status::DefenderStatus>,
) {
    use app_core::defender_status::DefenderStatus;

    ui.heading(crate::language::text(language, "protection_status"));
    material_card(ui, theme, |ui| match status {
        Some(DefenderStatus::Available(status)) => {
            let protection = if status.real_time_protection_enabled {
                crate::language::text(language, "enabled")
            } else {
                crate::language::text(language, "disabled")
            };
            ui.label(format!(
                "Microsoft Defender {}: {protection}",
                crate::language::text(language, "real_time_protection")
            ));
            ui.label(format!(
                "{}: {} · {}: {}",
                crate::language::text(language, "quick_scan"),
                age_label(language, status.quick_scan_age_days),
                crate::language::text(language, "full_scan"),
                age_label(language, status.full_scan_age_days)
            ));
            ui.small(crate::language::text(
                language,
                "defender_active_count_unknown",
            ));
        }
        Some(DefenderStatus::Unavailable { reason }) => {
            ui.label(crate::language::text(language, "defender_unavailable"));
            ui.small(reason);
        }
        None => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::language::text(language, "loading_protection"));
            });
        }
    });
}

fn age_label(language: crate::language::Language, days: Option<u32>) -> String {
    days.map(|days| format!("{days} {}", crate::language::text(language, "days_ago")))
        .unwrap_or_else(|| crate::language::text(language, "unavailable").to_owned())
}

fn finite_percent(value: f64) -> Option<u8> {
    (value.is_finite() && (0.0..=100.0).contains(&value)).then(|| value.round() as u8)
}

fn percentage(used: u64, total: u64) -> Option<u8> {
    (total > 0 && used <= total)
        .then(|| ((u128::from(used) * 100 + u128::from(total) / 2) / u128::from(total)) as u8)
}

fn find_system_disk(disks: &[crate::monitoring::DiskRow]) -> Option<&crate::monitoring::DiskRow> {
    #[cfg(windows)]
    {
        let system_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
        let root = system_drive.trim_end_matches(['\\', '/']);
        disks.iter().find(|disk| {
            disk.mount
                .trim_end_matches(['\\', '/'])
                .eq_ignore_ascii_case(root)
        })
    }
    #[cfg(not(windows))]
    {
        disks.iter().find(|disk| disk.mount == "/")
    }
}

fn format_bytes(bytes: u64) -> String {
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
