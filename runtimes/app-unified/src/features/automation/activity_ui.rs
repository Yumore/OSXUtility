use crate::{language, material_card, UnifiedApp};
use eframe::egui::{self, RichText};

impl UnifiedApp {
    pub(super) fn show_activity(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let mut export_requested = false;
        ui.horizontal(|ui| {
            ui.heading(language::text(language, "activity_title"));
            if ui
                .button(language::text(language, "activity_export_diagnostics"))
                .clicked()
            {
                export_requested = true;
            }
        });
        ui.label(language::text(language, "activity_description"));
        ui.small(language::text(language, "activity_export_privacy_note"));
        if export_requested {
            if let Some(result) = self.export_diagnostics() {
                match result {
                    Ok(path) => {
                        ui.colored_label(
                            app_material::success(),
                            language::text_with_values(
                                language,
                                "activity_export_succeeded",
                                &[("path", path)],
                            ),
                        );
                    }
                    Err(error) => {
                        self.activity_task_handle.record_sampled_session_error(
                            "Diagnostic report export",
                            "The diagnostic report could not be saved; details remain visible in Activity.",
                            3,
                        );
                        ui.colored_label(
                            app_material::error(),
                            language::text_with_values(
                                language,
                                "activity_export_failed",
                                &[("error", error)],
                            ),
                        );
                    }
                };
            }
        }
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
            let mut categories = tasks
                .iter()
                .map(|task| task.metadata.category.clone())
                .collect::<Vec<_>>();
            categories.sort();
            categories.dedup();
            if self
                .activity_task_category_filter
                .as_ref()
                .is_some_and(|selected| !categories.contains(selected))
            {
                self.activity_task_category_filter = None;
            }
            ui.horizontal(|ui| {
                ui.label(language::text(language, "activity_filter_category"));
                egui::ComboBox::from_id_salt("activity_task_category_filter")
                    .selected_text(
                        self.activity_task_category_filter
                            .as_deref()
                            .unwrap_or(language::text(language, "activity_all_categories")),
                    )
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.activity_task_category_filter,
                            None,
                            language::text(language, "activity_all_categories"),
                        );
                        for category in &categories {
                            ui.selectable_value(
                                &mut self.activity_task_category_filter,
                                Some(category.clone()),
                                category,
                            );
                        }
                    });
            });
            let visible_tasks = tasks
                .iter()
                .filter(|task| {
                    self.activity_task_category_filter
                        .as_ref()
                        .map_or(true, |category| task.metadata.category == *category)
                })
                .take(crate::activity_task_center::MAX_RECENT_TASKS)
                .collect::<Vec<_>>();
            if visible_tasks.is_empty() {
                ui.label(language::text(language, "activity_tasks_empty"));
                return;
            }
            egui::ScrollArea::vertical()
                .id_salt("activity_running_and_recent_tasks")
                .max_height(320.0)
                .show(ui, |ui| {
                    for task in visible_tasks {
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

    fn export_diagnostics(&self) -> Option<Result<String, String>> {
        let epoch_millis = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_millis())
            .unwrap_or_default();
        let file_name = format!("osxutility-diagnostics-{epoch_millis}.txt");
        let path = rfd::FileDialog::new()
            .add_filter("Text report", &["txt"])
            .set_file_name(&file_name)
            .save_file()?;
        let report = self.build_diagnostics_report();
        let result =
            write_diagnostics_report(&path, &report).map(|()| path.to_string_lossy().into_owned());
        Some(result)
    }

    fn build_diagnostics_report(&self) -> String {
        let mut report = vec![
            "OSXUtility diagnostic export".to_owned(),
            format!("Application version: {}", env!("CARGO_PKG_VERSION")),
            format!("Operating system: {}", std::env::consts::OS),
            format!("Architecture: {}", std::env::consts::ARCH),
            format!("Update channel: {:?}", self.preferences.update_channel),
            format!("Exported at Unix milliseconds: {}", unix_millis()),
        ];
        if let Ok(executable) = std::env::current_exe() {
            report.push(format!(
                "Executable: {}",
                redact_diagnostic_text(&executable.to_string_lossy())
            ));
        }

        report.push(String::new());
        report.push("===== Current session log =====".to_owned());
        let session_log = self.activity_task_center.session_log();
        if session_log.is_empty() {
            report.push("(no recorded session events)".to_owned());
        } else {
            report.extend(session_log.iter().map(|line| redact_diagnostic_text(line)));
        }

        report.push(String::new());
        report.push("===== Recent task logs by category =====".to_owned());
        let mut tasks_by_category = std::collections::BTreeMap::new();
        for task in self
            .activity_task_center
            .snapshots()
            .into_iter()
            .take(crate::activity_task_center::MAX_RECENT_TASKS)
        {
            tasks_by_category
                .entry(task.metadata.category.clone())
                .or_insert_with(Vec::new)
                .push(task);
        }
        if tasks_by_category.is_empty() {
            report.push("(no recorded tasks)".to_owned());
        }
        for (category, tasks) in tasks_by_category {
            report.push(format!("--- {} ---", redact_diagnostic_text(&category)));
            for task in tasks {
                let status = task
                    .status
                    .map(|status| format!("{status:?}"))
                    .unwrap_or_else(|| "Running".to_owned());
                report.push(format!(
                    "[{}] {} | status={} | elapsed_ms={}",
                    task.started_at_unix_millis,
                    redact_diagnostic_text(&task.metadata.title),
                    status,
                    task.elapsed_milliseconds
                ));
                if !task.stage.is_empty() {
                    report.push(format!("Stage: {}", redact_diagnostic_text(&task.stage)));
                }
                if !task.message.is_empty() {
                    report.push(format!(
                        "Message: {}",
                        redact_diagnostic_text(&task.message)
                    ));
                }
                if !task.summary.is_empty() && task.summary != task.message {
                    report.push(format!(
                        "Summary: {}",
                        redact_diagnostic_text(&task.summary)
                    ));
                }
                for line in task.logs {
                    report.push(redact_diagnostic_text(&line));
                }
            }
        }

        report.push(String::new());
        report.push("===== Recent automation actions =====".to_owned());
        for event in self.automation.actions.iter().take(40) {
            report.push(format!(
                "[{}] {} | {} | {}",
                crate::memory_automation::format_timestamp(event.captured_at_millis),
                redact_diagnostic_text(&event.action),
                redact_diagnostic_text(&event.target),
                redact_diagnostic_text(&event.detail)
            ));
        }

        report.push(String::new());
        report.push("===== Cleaner Plus workflow action history =====".to_owned());
        for (page, target_key) in [
            ("Rule cleanup", "rule_execution_history_target"),
            ("Scheduled cleanup", "scheduled_cleanup_history_target"),
            ("Download organizer", "download_organizer_history_target"),
            ("Soft-link", "softlink_history_target"),
            ("Cache migration", "cache_migration_history_target"),
        ] {
            report.push(format!("--- {page} ---"));
            let events = self
                .automation
                .actions
                .iter()
                .filter(|event| {
                    matches_localized_value(&event.target, target_key)
                        || (target_key == "rule_execution_history_target"
                            && matches_localized_value(
                                &event.action,
                                "rule_execution_history_action",
                            ))
                })
                .take(200)
                .collect::<Vec<_>>();
            if events.is_empty() {
                report.push("(no recorded actions)".to_owned());
                continue;
            }
            for event in events {
                report.push(format!(
                    "[{}] {} | {}",
                    crate::memory_automation::format_timestamp(event.captured_at_millis),
                    redact_diagnostic_text(&event.action),
                    redact_diagnostic_text(&event.detail)
                ));
            }
        }
        report.join("\n") + "\n"
    }
}

fn matches_localized_value(value: &str, key: &str) -> bool {
    [
        crate::language::Language::SimplifiedChinese,
        crate::language::Language::TraditionalChinese,
        crate::language::Language::English,
    ]
    .into_iter()
    .any(|language| crate::language::text(language, key) == value)
}

fn write_diagnostics_report(path: &std::path::Path, report: &str) -> Result<(), String> {
    if path.as_os_str().is_empty() {
        return Err("The export path is empty.".to_owned());
    }
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err("The export target must be a regular file.".to_owned());
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("Could not inspect the export target: {error}")),
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
        .map_err(|error| format!("Could not open the export target: {error}"))?;
    use std::io::Write;
    file.write_all(report.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|error| format!("Could not write the diagnostic report: {error}"))
}

fn redact_diagnostic_text(value: &str) -> String {
    static USER_PATHS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    let user_paths = USER_PATHS.get_or_init(|| {
        let mut paths = ["LOCALAPPDATA", "APPDATA", "USERPROFILE", "HOME"]
            .into_iter()
            .filter_map(|name| std::env::var(name).ok())
            .filter(|path| !path.is_empty())
            .collect::<Vec<_>>();
        paths.sort_by_key(|path| std::cmp::Reverse(path.len()));
        paths
    });
    let mut redacted = value
        .chars()
        .take(4_096)
        .filter(|character| !character.is_control() || *character == '\t')
        .collect::<String>();
    for path in user_paths {
        redacted = redacted.replace(path.as_str(), "~");
    }
    redacted
}

fn unix_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or_default()
}
