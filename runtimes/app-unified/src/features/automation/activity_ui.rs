use crate::{UnifiedApp, language, material_card};
use eframe::egui::{self, RichText};

impl UnifiedApp {
    pub(super) fn show_activity(&self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        ui.heading(language::text(language, "activity_title"));
        ui.label(language::text(language, "activity_description"));
        ui.add_space(12.0);
        if let Some(error) = &self.automation_notice {
            ui.colored_label(app_material::error(), error);
        }

        material_card(ui, self.theme, |ui| {
            ui.strong(language::text(language, "activity_tasks_title"));
            let tasks = self.activity_task_center.snapshots();
            if tasks.is_empty() {
                ui.label(language::text(language, "activity_tasks_empty"));
                return;
            }
            egui::ScrollArea::vertical()
                .id_salt("activity_running_and_recent_tasks")
                .max_height(320.0)
                .show(ui, |ui| {
                    for task in tasks.iter().take(40) {
                        let status = match task.status {
                            None => language::text(language, "activity_task_running"),
                            Some(status) => {
                                let key = match status {
                                    app_core::status::OperationStatus::Success => {
                                        "activity_task_status_success"
                                    }
                                    app_core::status::OperationStatus::Preview => {
                                        "activity_task_status_preview"
                                    }
                                    app_core::status::OperationStatus::Partial => {
                                        "activity_task_status_partial"
                                    }
                                    app_core::status::OperationStatus::Skipped => {
                                        "activity_task_status_skipped"
                                    }
                                    app_core::status::OperationStatus::Failure => {
                                        "activity_task_status_failure"
                                    }
                                    app_core::status::OperationStatus::Cancelled => {
                                        "activity_task_status_cancelled"
                                    }
                                    app_core::status::OperationStatus::Unknown => {
                                        "activity_task_status_unknown"
                                    }
                                };
                                language::text(language, key)
                            }
                        };
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(RichText::new(status));
                            ui.label(format!(
                                "{} / {}",
                                task.metadata.category, task.metadata.title
                            ));
                            if task.status.is_none() && task.metadata.cancellable {
                                if self
                                    .activity_task_handle
                                    .cancellation_requested(&task.metadata.id)
                                {
                                    ui.colored_label(
                                        app_material::warning(),
                                        language::text(language, "activity_task_cancel_requested"),
                                    );
                                } else if ui
                                    .button(language::text(language, "activity_task_cancel"))
                                    .clicked()
                                    && self.activity_task_handle.cancel(&task.metadata.id)
                                {
                                    ui.ctx().request_repaint();
                                }
                            }
                        });
                        if !task.stage.is_empty() {
                            ui.label(format!(
                                "{}: {}",
                                language::text(language, "activity_task_stage"),
                                task.stage
                            ));
                        }
                        if let Some(total) = task.total {
                            ui.label(language::text_with_values(
                                language,
                                "activity_task_progress",
                                &[
                                    ("completed", task.completed.unwrap_or_default().to_string()),
                                    ("total", total.to_string()),
                                ],
                            ));
                        }
                        if !task.message.is_empty() {
                            ui.label(&task.message);
                        }
                        if !task.summary.is_empty() && task.summary != task.message {
                            ui.label(&task.summary);
                        }
                        if !task.logs.is_empty() {
                            ui.push_id(&task.metadata.id, |ui| {
                                egui::CollapsingHeader::new(language::text(
                                    language,
                                    "activity_task_output",
                                ))
                                .default_open(task.status.is_none())
                                .show(ui, |ui| {
                                    egui::ScrollArea::vertical()
                                        .max_height(160.0)
                                        .show(ui, |ui| {
                                            for line in &task.logs {
                                                ui.monospace(line);
                                            }
                                        });
                                });
                            });
                        }
                        let seconds = (task.elapsed_milliseconds / 1_000) as u64;
                        let elapsed = if seconds < 60 {
                            language::text_with_values(
                                language,
                                "activity_task_elapsed_seconds",
                                &[("seconds", seconds.to_string())],
                            )
                        } else {
                            language::text_with_values(
                                language,
                                "activity_task_elapsed_minutes",
                                &[
                                    ("minutes", (seconds / 60).to_string()),
                                    ("seconds", (seconds % 60).to_string()),
                                ],
                            )
                        };
                        ui.small(elapsed);
                        ui.separator();
                    }
                });
        });

        material_card(ui, self.theme, |ui| {
            if self.automation.actions.is_empty() {
                ui.label(language::text(language, "activity_empty"));
                return;
            }

            egui::ScrollArea::vertical()
                .id_salt("activity_recent_operations")
                .max_height(620.0)
                .show(ui, |ui| {
                    for event in self.automation.actions.iter().take(40) {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(RichText::new(&event.action));
                            if !event.target.is_empty() {
                                ui.label(&event.target);
                            }
                        });
                        if !event.detail.is_empty() {
                            ui.label(&event.detail);
                        }
                        ui.small(crate::memory_automation::format_timestamp(
                            event.captured_at_millis,
                        ));
                        ui.separator();
                    }
                });
        });
    }
}
