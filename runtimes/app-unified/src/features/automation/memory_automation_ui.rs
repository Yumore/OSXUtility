use crate::memory_automation::{self, AlertEvent, MemoryPoint, ProcessPoint};
use crate::{material_card, UnifiedApp};
use eframe::egui::{self, Pos2, Rect, Sense, Shape, Stroke, Vec2};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PurgeOrigin {
    Automatic,
    Manual,
}

impl UnifiedApp {
    pub(super) fn show_automation(&mut self, ui: &mut egui::Ui) {
        ui.heading("Automation");
        ui.label("Memory pressure rules, recent process history, alerts, and user actions.");
        ui.add_space(12.0);
        if let Some(error) = &self.automation_notice {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(result) = &self.memory_purge_notice {
            match result {
                Ok(()) => {
                    ui.colored_label(app_material::success(), "Memory purge completed.");
                }
                Err(error) => {
                    ui.colored_label(app_material::error(), error);
                }
            }
        }
        self.show_threshold_settings(ui);
        ui.add_space(12.0);
        self.show_memory_history(ui);
        ui.add_space(12.0);
        self.show_process_history(ui);
        ui.add_space(12.0);
        self.show_alert_history(ui);
        ui.add_space(12.0);
        self.show_action_history(ui);
        #[cfg(windows)]
        {
            ui.add_space(16.0);
            let other_operations_busy = self.cleanup_busy() || self.security_operation_running();
            self.scheduled_cleanup_panel
                .show(ui, self.theme, other_operations_busy);
            ui.add_space(16.0);
            let other_operations_busy = self.cleanup_busy()
                || self.security_operation_running()
                || self.windows_software_operations_busy();
            self.kudu_game_mode_panel
                .show(ui, self.theme, other_operations_busy);
        }
    }

    fn show_threshold_settings(&mut self, ui: &mut egui::Ui) {
        let old_settings = self.automation.settings.clone();
        material_card(ui, self.theme, |ui| {
            ui.strong("Memory pressure rules");
            ui.add_space(8.0);
            let settings = &mut self.automation.settings;
            ui.add(
                egui::Slider::new(&mut settings.warning_percent, 50.0..=95.0)
                    .text("Warning threshold (%)"),
            );
            settings.critical_percent = settings
                .critical_percent
                .max(settings.warning_percent + 1.0);
            ui.add(
                egui::Slider::new(
                    &mut settings.critical_percent,
                    (settings.warning_percent + 1.0).max(60.0)..=99.0,
                )
                .text("Critical threshold (%)"),
            );
            settings.emergency_percent = settings
                .emergency_percent
                .max(settings.critical_percent + 1.0);
            ui.add(
                egui::Slider::new(
                    &mut settings.emergency_percent,
                    (settings.critical_percent + 1.0).max(70.0)..=100.0,
                )
                .text("Emergency threshold (%)"),
            );
            ui.add(
                egui::Slider::new(&mut settings.warning_hold_seconds, 5..=300)
                    .text("Warning hold time (sec)"),
            );
            ui.add(
                egui::Slider::new(&mut settings.critical_hold_seconds, 5..=180)
                    .text("Critical hold time (sec)"),
            );
            ui.add(
                egui::Slider::new(&mut settings.emergency_hold_seconds, 5..=60)
                    .text("Emergency hold time (sec)"),
            );
            ui.add_space(4.0);
            if cfg!(target_os = "macos") {
                let mut requested = settings.auto_purge_enabled;
                if ui
                    .checkbox(&mut requested, "Automatically purge at critical pressure")
                    .changed()
                {
                    self.memory_purge_notice = None;
                    if requested {
                        self.confirm_auto_purge = true;
                    } else {
                        settings.auto_purge_enabled = false;
                    }
                }
                ui.small("Automatic purge is off by default. A macOS administrator prompt may appear when it runs.");
                if ui
                    .add_enabled(
                        self.pending_memory_purge.is_none(),
                        egui::Button::new("Purge memory now…"),
                    )
                    .clicked()
                {
                    self.confirm_manual_purge = true;
                }
            } else {
                ui.label("Automatic memory cache purge is available on macOS only.");
            }
            ui.small("Alert monitoring follows the 5 second refresh setting and runs while the application is open.");
        });
        self.automation.normalise();
        if self.automation.settings != old_settings {
            self.persist_automation();
        }
    }

    fn show_memory_history(&self, ui: &mut egui::Ui) {
        material_card(ui, self.theme, |ui| {
            ui.strong("Memory history · last 24 hours");
            ui.add_space(8.0);
            if self.automation.memory_history.is_empty() {
                ui.label("History starts after the monitor collects its first readings.");
            } else {
                draw_memory_chart(ui, &self.automation.memory_history);
                if let Some(latest) = self.automation.memory_history.last() {
                    ui.small(format!(
                        "Latest: {:.1}% used · {:.1} GiB available · {}",
                        latest.used_percent,
                        latest.free_bytes as f64 / 1_073_741_824.0,
                        memory_automation::format_timestamp(latest.captured_at_millis),
                    ));
                }
            }
        });
    }

    fn show_process_history(&mut self, ui: &mut egui::Ui) {
        material_card(ui, self.theme, |ui| {
            ui.horizontal(|ui| {
                ui.strong("Process history · last 24 hours");
                let names = self.automation.process_names();
                if !names.is_empty() {
                    if !names.contains(&self.automation_process_name) {
                        self.automation_process_name = names[0].clone();
                    }
                    egui::ComboBox::from_id_salt("automation_process_history")
                        .selected_text(&self.automation_process_name)
                        .show_ui(ui, |ui| {
                            for name in &names {
                                ui.selectable_value(
                                    &mut self.automation_process_name,
                                    name.clone(),
                                    name,
                                );
                            }
                        });
                }
            });
            ui.add_space(8.0);
            let points = self
                .automation
                .process_history_for(&self.automation_process_name);
            if points.is_empty() {
                ui.label("Top process readings are collected once per minute.");
            } else {
                draw_process_chart(ui, &points);
                if let Some(latest) = points.last() {
                    ui.small(format!(
                        "Latest: {:.1} MiB · {:.1}% CPU · {}",
                        latest.memory_bytes as f64 / 1_048_576.0,
                        latest.cpu_percent,
                        memory_automation::format_timestamp(latest.captured_at_millis),
                    ));
                }
            }
        });
    }

    fn show_alert_history(&mut self, ui: &mut egui::Ui) {
        material_card(ui, self.theme, |ui| {
            ui.horizontal(|ui| {
                ui.strong("Alert history");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            !self.automation.alerts.is_empty(),
                            egui::Button::new("Clear"),
                        )
                        .clicked()
                    {
                        self.automation.clear_alerts();
                        self.persist_automation();
                    }
                });
            });
            if self.automation.alerts.is_empty() {
                ui.label("Alerts appear here after memory pressure stays above a threshold.");
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("automation_alerts")
                    .max_height(260.0)
                    .show(ui, |ui| {
                        for alert in &self.automation.alerts {
                            show_alert(ui, alert);
                        }
                    });
            }
        });
    }

    fn show_action_history(&self, ui: &mut egui::Ui) {
        material_card(ui, self.theme, |ui| {
            ui.strong("User action history");
            if self.automation.actions.is_empty() {
                ui.label("Memory cleanup, process actions, and startup changes will appear here.");
            } else {
                egui::ScrollArea::vertical()
                    .id_salt("automation_actions")
                    .max_height(360.0)
                    .show(ui, |ui| {
                        for event in &self.automation.actions {
                            ui.horizontal(|ui| {
                                ui.label("•");
                                ui.vertical(|ui| {
                                    ui.strong(format!("{} · {}", event.action, event.target));
                                    ui.label(&event.detail);
                                    ui.small(memory_automation::format_timestamp(
                                        event.captured_at_millis,
                                    ));
                                });
                            });
                            ui.separator();
                        }
                    });
            }
        });
    }

    pub(super) fn show_automation_confirmation(&mut self, context: &egui::Context) {
        if self.confirm_auto_purge {
            let mut open = true;
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new("Enable automatic memory purge")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(context, |ui| {
                    ui.label("At critical or emergency memory pressure, OSXUtility will request macOS administrator authorization and run the system purge command.");
                    ui.label("This can interrupt your work if the authorization prompt appears while another app is in use.");
                    ui.horizontal(|ui| {
                        cancel = ui.button("Cancel").clicked();
                        confirm = ui.button("Enable").clicked();
                    });
                });
            if confirm {
                self.automation.settings.auto_purge_enabled = true;
                self.persist_automation();
                self.confirm_auto_purge = false;
            } else if cancel || !open {
                self.confirm_auto_purge = false;
            }
        }
        if self.confirm_manual_purge {
            let mut open = true;
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new("Confirm memory purge")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(context, |ui| {
                    ui.label("macOS will ask for administrator authorization to clear system memory caches.");
                    ui.horizontal(|ui| {
                        cancel = ui.button("Cancel").clicked();
                        confirm = ui
                            .add_enabled(
                                self.pending_memory_purge.is_none(),
                                egui::Button::new("Continue"),
                            )
                            .clicked();
                    });
                });
            if confirm {
                self.confirm_manual_purge = false;
                self.start_memory_purge(PurgeOrigin::Manual);
            } else if cancel || !open {
                self.confirm_manual_purge = false;
            }
        }
    }
}

fn show_alert(ui: &mut egui::Ui, alert: &AlertEvent) {
    let color = match alert.level {
        memory_automation::AlertLevel::Warning => app_material::warning(),
        memory_automation::AlertLevel::Critical | memory_automation::AlertLevel::Emergency => {
            app_material::error()
        }
    };
    ui.horizontal(|ui| {
        ui.colored_label(color, alert.level.label());
        ui.vertical(|ui| {
            ui.strong(&alert.message);
            ui.small(memory_automation::format_timestamp(
                alert.captured_at_millis,
            ));
        });
    });
}

fn draw_memory_chart(ui: &mut egui::Ui, points: &[MemoryPoint]) {
    draw_chart(
        ui,
        points.iter().map(|point| point.used_percent).collect(),
        0.0,
        100.0,
        "Memory used (%)",
    );
}

fn draw_process_chart(ui: &mut egui::Ui, points: &[&ProcessPoint]) {
    let maximum = points
        .iter()
        .map(|point| point.memory_bytes as f32 / 1_048_576.0)
        .fold(1.0_f32, f32::max);
    draw_chart(
        ui,
        points
            .iter()
            .map(|point| point.memory_bytes as f32 / 1_048_576.0)
            .collect(),
        0.0,
        maximum,
        "Process memory (MiB)",
    );
}

fn draw_chart(ui: &mut egui::Ui, mut values: Vec<f32>, minimum: f32, maximum: f32, label: &str) {
    if values.len() > 600 {
        let stride = values.len().div_ceil(600);
        values = values.into_iter().step_by(stride).collect();
    }
    let width = ui.available_width().max(160.0);
    let (response, painter) = ui.allocate_painter(Vec2::new(width, 150.0), Sense::hover());
    let rect = response.rect.shrink(8.0);
    let color = app_material::palette(if ui.visuals().dark_mode {
        app_material::ThemeMode::Dark
    } else {
        app_material::ThemeMode::Light
    });
    painter.rect_filled(rect, 8.0, color.surface);
    painter.text(
        rect.left_top() + Vec2::new(8.0, 8.0),
        egui::Align2::LEFT_TOP,
        label,
        egui::FontId::proportional(11.0),
        color.text_secondary,
    );
    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + 8.0, rect.top() + 28.0),
        Pos2::new(rect.right() - 8.0, rect.bottom() - 8.0),
    );
    for fraction in [0.0, 0.5, 1.0] {
        let y = egui::lerp(plot.bottom()..=plot.top(), fraction);
        painter.line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            Stroke::new(1.0_f32, color.outline_variant),
        );
    }
    if values.len() < 2 {
        return;
    }
    let range = (maximum - minimum).max(0.001);
    let last_index = (values.len() - 1) as f32;
    let line = values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let x = plot.left() + plot.width() * index as f32 / last_index;
            let y = plot.bottom() - plot.height() * ((*value - minimum) / range).clamp(0.0, 1.0);
            Pos2::new(x, y)
        })
        .collect::<Vec<_>>();
    painter.add(Shape::line(line, Stroke::new(2.0_f32, color.primary)));
}
