use super::*;

pub(super) fn text_with_values(
    language: crate::language::Language,
    key: &str,
    values: &[(&str, String)],
) -> String {
    let template = crate::language::text(language, key);
    let mut rendered = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        rendered.push_str(&rest[..open]);
        rest = &rest[open..];
        let Some(close) = rest.find('}') else {
            rendered.push_str(rest);
            return rendered;
        };
        let name = &rest[1..close];
        if let Some((_, replacement)) = values.iter().find(|(candidate, _)| *candidate == name) {
            rendered.push_str(replacement);
        } else {
            rendered.push_str(&rest[..=close]);
        }
        rest = &rest[close + 1..];
    }
    rendered.push_str(rest);
    rendered
}

pub(super) fn start_backup_listing(
    panel: &mut Win11DebloatPanel,
    language: crate::language::Language,
) {
    if panel.busy() {
        return;
    }
    let Some(resources) = panel.resources.clone() else {
        panel.error =
            Some(crate::language::text(language, "win11_protect_load_catalog").to_owned());
        return;
    };
    panel.registry_protection.listing_running = true;
    panel.error = None;
    let sender = panel.sender.clone();
    thread::spawn(move || {
        let result = app_platform_windows::list_registry_backups(&resources)
            .map_err(|error| error.to_string());
        let _ = sender.send(WorkerMessage::BackupList(result));
    });
}

pub(super) fn describe_restore_outcome(
    outcome: &app_platform_windows::Win11DebloatRegistryRestoreOutcome,
    language: crate::language::Language,
) -> String {
    if !outcome.telemetry_tasks_applicable {
        crate::language::text(language, "win11_protect_restore_outcome").to_owned()
    } else if outcome.telemetry_task_snapshot_available {
        text_with_values(
            language,
            "win11_protect_restore_outcome_tasks",
            &[("count", outcome.telemetry_tasks_restored.to_string())],
        )
    } else {
        crate::language::text(language, "win11_protect_restore_outcome_no_snapshot").to_owned()
    }
}

impl Win11DebloatPanel {
    pub(super) fn render_protected_registry_controls(
        &mut self,
        ui: &mut egui::Ui,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        let enabled = !self.busy() && !other_operations_busy;
        let preview_count = self.preview.as_ref().map_or(0, Vec::len);
        let has_preview = self.preview.is_some();
        let has_registry_operations = preview_count > 0;
        let restore_point_selected = self
            .profile
            .as_ref()
            .and_then(|profile| profile.feature_states.get("CreateRestorePoint"))
            .copied()
            .unwrap_or(false);
        let force_edge_selected = self
            .profile
            .as_ref()
            .and_then(|profile| profile.feature_states.get("ForceRemoveEdge"))
            .copied()
            .unwrap_or(false);
        let restart_explorer = self
            .profile
            .as_ref()
            .is_some_and(|profile| profile.restart_explorer);
        let preview_requires_administrator = self.preview.as_ref().is_some_and(|preview| {
            preview.iter().any(|planned| {
                planned
                    .operation
                    .key_path
                    .split_once('\\')
                    .is_some_and(|(hive, _)| hive.eq_ignore_ascii_case("HKEY_LOCAL_MACHINE"))
            })
        });
        let entries = self
            .registry_protection
            .backup_entries
            .iter()
            .take(201)
            .cloned()
            .collect::<Vec<_>>();
        let inspection = self
            .registry_protection
            .inspection
            .as_ref()
            .map(|(path, backup)| {
                let roots = backup
                    .registry_keys
                    .iter()
                    .take(40)
                    .map(|root| (root.path.clone(), root.values.len(), root.sub_keys.len()))
                    .collect::<Vec<_>>();
                let task_counts = backup.telemetry_task_states.as_ref().map(|states| {
                    let enabled = states
                        .iter()
                        .filter(|task| {
                            task.status
                                == app_core::win11_debloat_telemetry_tasks::
                                    Win11DebloatTelemetryTaskStatus::Enabled
                        })
                        .count();
                    let disabled = states
                        .iter()
                        .filter(|task| {
                            task.status
                                == app_core::win11_debloat_telemetry_tasks::
                                    Win11DebloatTelemetryTaskStatus::Disabled
                        })
                        .count();
                    (states.len(), enabled, disabled)
                });
                (
                    path.display().to_string(),
                    backup.version.clone(),
                    backup.target.clone(),
                    backup.computer_name.clone(),
                    backup.created_at.clone(),
                    backup.selected_features.clone(),
                    backup.selected_undo_features.len(),
                    backup.registry_keys.len(),
                    roots,
                    task_counts,
                )
            });
        let restore_preview = self.registry_protection.restore_preview.clone();
        let mut refresh_requested = false;
        let mut backup_requested = false;
        let mut apply_requested = false;
        let mut inspect_path = None;
        let mut inspect_file_requested = false;
        let mut delete_target = None;
        let mut delete_requested = false;
        let mut cancel_delete = false;
        let mut restore_preview_requested = false;
        let mut restore_requested = false;

        egui::CollapsingHeader::new(crate::language::text(language, "win11_protect_heading"))
            .default_open(true)
            .show(ui, |ui| {
                ui.label(crate::language::text(language, "win11_protect_safety"));
                if self.registry_protection.inspection_running
                    || self.registry_protection.delete_running
                    || self.registry_protection.apply_running
                    || self.registry_protection.restore_running
                {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(if self.registry_protection.inspection_running {
                            crate::language::text(language, "win11_protect_validating")
                        } else if self.registry_protection.delete_running {
                            crate::language::text(language, "win11_protect_deleting")
                        } else if self.registry_protection.apply_running {
                            crate::language::text(language, "win11_protect_applying")
                        } else {
                            crate::language::text(language, "win11_protect_restoring")
                        });
                    });
                }
                if has_registry_operations {
                    ui.colored_label(
                        app_material::error(),
                        crate::language::text(language, "win11_protect_preview_changes"),
                    );
                    if preview_requires_administrator {
                        ui.colored_label(
                            app_material::warning(),
                            crate::language::text(language, "win11_protect_admin_warning"),
                        );
                    }
                    if let Some(path) = &self.registry_protection.current_apply_backup {
                        ui.colored_label(
                            app_material::success(),
                            text_with_values(language, "win11_protect_matching_backup", &[("path", path.display().to_string())]),
                        );
                    } else {
                        ui.label(crate::language::text(language, "win11_protect_fresh_preview"));
                    }
                    backup_requested = ui
                        .add_enabled(
                            enabled && has_preview && has_registry_operations,
                            egui::Button::new(if self.registry_protection.backup_running {
                                crate::language::text(language, "win11_protect_create_backup_busy")
                            } else {
                                crate::language::text(language, "win11_protect_create_backup")
                            }),
                        )
                        .clicked();
                }
                if restore_point_selected {
                    ui.label(crate::language::text(language, "win11_protect_restore_point_note"));
                }
                if restart_explorer {
                    ui.colored_label(
                        app_material::warning(),
                        crate::language::text(language, "win11_protect_explorer_warning"),
                    );
                }
                if force_edge_selected {
                    ui.colored_label(
                        app_material::warning(),
                        crate::language::text(language, "win11_protect_edge_separate"),
                    );
                }
                if has_preview && (has_registry_operations || restore_point_selected) {
                    ui.checkbox(
                        &mut self.registry_protection.apply_confirmed,
                        if has_registry_operations {
                            crate::language::text(language, "win11_protect_confirm_apply")
                        } else {
                            crate::language::text(language, "win11_protect_confirm_restore_point")
                        },
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.label(crate::language::text(language, "win11_protect_apply_phrase"));
                        ui.add(
                            egui::TextEdit::singleline(
                                &mut self.registry_protection.apply_confirmation,
                            )
                            .desired_width(250.0)
                            .hint_text(app_platform_windows::WIN11_DEBLOAT_APPLY_CONFIRMATION),
                        );
                        apply_requested = ui
                            .add_enabled(
                                enabled
                                    && !force_edge_selected
                                    && (!has_registry_operations
                                        || self
                                            .registry_protection
                                            .current_apply_backup
                                            .is_some())
                                    && self.registry_protection.apply_confirmed
                                    && self.registry_protection.apply_confirmation
                                        == app_platform_windows::WIN11_DEBLOAT_APPLY_CONFIRMATION,
                                egui::Button::new(crate::language::text(language, "win11_protect_apply_button")),
                            )
                            .clicked();
                    });
                }

                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(enabled, egui::Button::new(crate::language::text(language, "win11_protect_refresh_backups")))
                        .clicked()
                    {
                        refresh_requested = true;
                    }
                    if ui
                        .add_enabled(enabled, egui::Button::new(crate::language::text(language, "win11_protect_inspect_file")))
                        .clicked()
                    {
                        inspect_file_requested = true;
                    }
                    if self.registry_protection.listing_running {
                        ui.spinner();
                        ui.label(crate::language::text(language, "win11_protect_reading_backups"));
                    }
                });
                if !self.registry_protection.listing_loaded {
                    ui.label(crate::language::text(language, "win11_protect_backup_read_only"));
                } else if self.registry_protection.backup_entries.is_empty()
                    && !self.registry_protection.listing_running
                {
                    ui.label(crate::language::text(language, "win11_protect_no_backups"));
                }
                if self.registry_protection.backup_entries.len() > 200 {
                    ui.label(text_with_values(language, "win11_protect_showing_backups", &[("shown", "200".to_owned()), ("total", self.registry_protection.backup_entries.len().to_string())]));
                }
                egui::ScrollArea::vertical()
                    .id_salt("win11_debloat_registry_backups")
                    .max_height(260.0)
                    .show(ui, |ui| {
                        for entry in entries.iter().take(200) {
                            ui.group(|ui| {
                                ui.label(text_with_values(language, "win11_protect_bytes_date_target", &[("bytes", entry.byte_count.to_string()), ("date", entry.created_at.as_deref().map(str::to_owned).unwrap_or_else(|| crate::language::text(language, "win11_protect_date_unavailable").to_owned())), ("target", entry.target.as_deref().map(str::to_owned).unwrap_or_else(|| crate::language::text(language, "win11_protect_invalid_backup").to_owned()))]));
                                ui.monospace(entry.path.display().to_string());
                                if let Some(error) = &entry.error {
                                    ui.colored_label(app_material::error(), error);
                                } else {
                                    ui.label(text_with_values(language, "win11_protect_selected_features_count", &[("count", entry.feature_count.unwrap_or_default().to_string())]));
                                }
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .add_enabled(
                                            enabled && entry.error.is_none(),
                                            egui::Button::new(crate::language::text(language, "win11_protect_inspect")),
                                        )
                                        .clicked()
                                    {
                                        inspect_path = Some(entry.path.clone());
                                    }
                                    if ui
                                        .add_enabled(
                                            enabled,
                                            egui::Button::new(crate::language::text(language, "win11_protect_delete_backup")),
                                        )
                                        .clicked()
                                    {
                                        delete_target = Some(entry.path.clone());
                                    }
                                });
                            });
                        }
                    });

                let delete_path = delete_target
                    .as_ref()
                    .or(self.registry_protection.delete_target.as_ref());
                if let Some(path) = delete_path {
                    ui.group(|ui| {
                        ui.colored_label(
                            app_material::error(),
                            text_with_values(language, "win11_protect_delete_warning", &[("path", path.display().to_string())]),
                        );
                        ui.checkbox(
                            &mut self.registry_protection.delete_confirmed,
                            crate::language::text(language, "win11_protect_confirm_delete"),
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.label(crate::language::text(language, "win11_protect_delete_phrase"));
                            ui.add(
                                egui::TextEdit::singleline(
                                    &mut self.registry_protection.delete_confirmation,
                                )
                                .desired_width(270.0)
                                .hint_text(app_platform_windows::DELETE_BACKUP_CONFIRMATION),
                            );
                            delete_requested = ui
                                .add_enabled(
                                    enabled
                                        && self.registry_protection.delete_confirmed
                                        && self.registry_protection.delete_confirmation
                                            == app_platform_windows::DELETE_BACKUP_CONFIRMATION,
                                    egui::Button::new(crate::language::text(language, "win11_protect_confirm_delete_button")),
                                )
                                .clicked();
                            if ui
                                .add_enabled(
                                    !self.registry_protection.delete_running,
                                    egui::Button::new(crate::language::text(language, "win11_protect_cancel")),
                                )
                                .clicked()
                            {
                                cancel_delete = true;
                            }
                        });
                    });
                }

                if let Some((path, version, target, computer, created, features, undo_count, key_count, roots, telemetry)) = &inspection {
                    ui.separator();
                    ui.strong(crate::language::text(language, "win11_protect_backup_validated"));
                    ui.label(text_with_values(language, "win11_protect_backup_metadata", &[("version", version.clone()), ("target", target.clone()), ("computer", if computer.is_empty() { crate::language::text(language, "win11_protect_not_recorded").to_owned() } else { computer.clone() }), ("created", if created.is_empty() { crate::language::text(language, "win11_protect_not_recorded").to_owned() } else { created.clone() })]));
                    ui.monospace(path);
                    ui.label(text_with_values(language, "win11_protect_feature_root_counts", &[("features", features.len().to_string()), ("undo", undo_count.to_string()), ("roots", key_count.to_string())]));
                    if features
                        .iter()
                        .any(|feature| feature.eq_ignore_ascii_case("DisableTelemetry"))
                    {
                        match telemetry {
                            Some((total, enabled, disabled)) => ui.label(text_with_values(language, "win11_protect_telemetry_snapshot", &[("total", total.to_string()), ("enabled", enabled.to_string()), ("disabled", disabled.to_string()), ("unresolved", total.saturating_sub(enabled + disabled).to_string())])),
                            None => ui.colored_label(
                                app_material::warning(),
                                crate::language::text(language, "win11_protect_old_backup_no_snapshot"),
                            ),
                        };
                    }
                    egui::ScrollArea::vertical()
                        .id_salt("win11_debloat_backup_inspection")
                        .max_height(150.0)
                        .show(ui, |ui| {
                            ui.label(text_with_values(language, "win11_protect_selected_features", &[("features", features.join(", "))]));
                            for (root, values, subkeys) in roots {
                                ui.monospace(text_with_values(language, "win11_protect_root_summary", &[("root", root.clone()), ("values", values.to_string()), ("subkeys", subkeys.to_string())]));
                            }
                            if *key_count > roots.len() {
                                ui.label(text_with_values(language, "win11_protect_more_roots", &[("count", (key_count - roots.len()).to_string())]));
                            }
                        });
                    ui.colored_label(
                        app_material::warning(),
                        crate::language::text(language, "win11_protect_inspection_safety"),
                    );
                    ui.colored_label(
                        app_material::error(),
                        text_with_values(language, "win11_protect_restore_warning", &[("target", target.clone())]),
                    );
                    ui.horizontal_wrapped(|ui| {
                        restore_preview_requested = ui
                            .add_enabled(
                                enabled,
                                egui::Button::new(if self.registry_protection.restore_preview_running {
                                    crate::language::text(language, "win11_protect_checking_restore")
                                } else {
                                    crate::language::text(language, "win11_protect_check_restore")
                                }),
                            )
                            .clicked();
                        if self.registry_protection.restore_preview_running {
                            ui.spinner();
                        }
                    });
                    if let Some(diff) = &restore_preview {
                        ui.label(text_with_values(language, "win11_protect_restore_diff", &[("create_keys", diff.registry_keys_to_create.to_string()), ("delete_keys", diff.registry_keys_to_delete.to_string()), ("write_values", diff.values_to_set.to_string()), ("delete_values", diff.values_to_delete.to_string()), ("matching", diff.values_already_matching.to_string())]));
                        if diff.telemetry_task_snapshot_available {
                            ui.label(text_with_values(language, "win11_protect_restore_tasks", &[("count", diff.telemetry_tasks_to_enable.to_string())]));
                        } else if features.iter().any(|feature| feature.eq_ignore_ascii_case("DisableTelemetry")) {
                            ui.colored_label(app_material::warning(), crate::language::text(language, "win11_protect_no_task_snapshot"));
                        }
                        egui::CollapsingHeader::new(text_with_values(language, "win11_protect_restore_paths", &[("count", diff.total_changes().to_string())]))
                            .show(ui, |ui| {
                                egui::ScrollArea::vertical()
                                    .id_salt("win11_debloat_restore_diff")
                                    .max_height(190.0)
                                    .show(ui, |ui| {
                                        for change in &diff.changes {
                                            ui.monospace(format!("{} · {} · {}", change.action, change.path, change.item));
                                        }
                                    });
                            });
                        if diff.total_changes() > diff.changes.len() {
                            ui.label(text_with_values(language, "win11_protect_more_changes", &[("count", (diff.total_changes() - diff.changes.len()).to_string())]));
                        }
                        ui.checkbox(
                            &mut self.registry_protection.restore_confirmed,
                            text_with_values(language, "win11_protect_confirm_restore", &[("target", target.clone())]),
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.label(crate::language::text(language, "win11_protect_restore_phrase"));
                            ui.add(
                                egui::TextEdit::singleline(
                                    &mut self.registry_protection.restore_confirmation,
                                )
                                .desired_width(270.0)
                                .hint_text(app_core::win11_debloat::WIN11_DEBLOAT_RESTORE_CONFIRMATION),
                            );
                            restore_requested = ui
                                .add_enabled(
                                    enabled
                                        && self.registry_protection.restore_confirmed
                                        && self.registry_protection.restore_confirmation
                                            == app_core::win11_debloat::WIN11_DEBLOAT_RESTORE_CONFIRMATION,
                                    egui::Button::new(crate::language::text(language, "win11_protect_restore_button")),
                                )
                                .clicked();
                        });
                    } else {
                        ui.label(crate::language::text(language, "win11_protect_run_diff_first"));
                    }
                }
            });

        if refresh_requested {
            start_backup_listing(self, language);
        }
        if backup_requested {
            self.start_registry_backup(language);
        }
        if apply_requested {
            self.start_registry_apply(language);
        }
        if inspect_file_requested {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter(
                    crate::language::text(language, "win11_protect_file_filter"),
                    &["json"],
                )
                .pick_file()
            {
                inspect_path = Some(path);
            }
        }
        if let Some(path) = inspect_path {
            self.start_backup_inspection(path, language);
        }
        if let Some(path) = delete_target {
            self.registry_protection.delete_target = Some(path);
            self.registry_protection.delete_confirmed = false;
            self.registry_protection.delete_confirmation.clear();
        }
        if cancel_delete {
            self.registry_protection.delete_target = None;
            self.registry_protection.delete_confirmed = false;
            self.registry_protection.delete_confirmation.clear();
        }
        if delete_requested {
            self.start_backup_delete(language);
        }
        if restore_preview_requested {
            self.start_restore_preview(language);
        }
        if restore_requested {
            self.start_registry_restore(language);
        }
    }

    fn start_registry_backup(&mut self, language: crate::language::Language) {
        if self.busy() {
            return;
        }
        let (Some(resources), Some(profile), Some(preview)) =
            (&self.resources, &self.profile, &self.preview)
        else {
            return;
        };
        if preview.is_empty() {
            self.error =
                Some(crate::language::text(language, "win11_protect_no_registry_ops").to_owned());
            return;
        }
        let resources = resources.clone();
        let profile = profile.clone();
        let expected_preview = preview.clone();
        let feature_count = preview
            .iter()
            .map(|planned| planned.feature_id.to_ascii_lowercase())
            .collect::<BTreeSet<_>>()
            .len();
        let sender = self.sender.clone();
        self.registry_protection.backup_running = true;
        self.error = None;
        self.notice = None;
        thread::spawn(move || {
            let result = build_win11_debloat_registry_preview(
                &profile,
                &resources.catalog,
                &resources.apps,
                &resources.registry_files,
            )
            .map_err(|error| error.to_string())
            .and_then(|current| {
                if current != expected_preview {
                    return Err(crate::language::text(
                        language,
                        "win11_protect_profile_changed_before_backup",
                    )
                    .to_owned());
                }
                app_platform_windows::capture_and_save_registry_backup(&resources, &profile)
                    .map(|path| (path, feature_count))
                    .map_err(|error| error.to_string())
            });
            let _ = sender.send(WorkerMessage::BackupCreated(result));
        });
    }

    fn start_backup_inspection(&mut self, path: PathBuf, language: crate::language::Language) {
        if self.busy() {
            return;
        }
        let Some(resources) = self.resources.clone() else {
            self.error =
                Some(crate::language::text(language, "win11_protect_load_catalog").to_owned());
            return;
        };
        self.registry_protection.inspection_running = true;
        self.registry_protection.inspection = None;
        self.registry_protection.restore_preview = None;
        self.registry_protection.restore_confirmed = false;
        self.registry_protection.restore_confirmation.clear();
        self.error = None;
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = app_platform_windows::inspect_registry_backup(&path, &resources)
                .map(|backup| (path, backup))
                .map_err(|error| error.to_string());
            let _ = sender.send(WorkerMessage::BackupInspected(result));
        });
    }

    fn start_backup_delete(&mut self, language: crate::language::Language) {
        if self.busy() || !self.registry_protection.delete_confirmed {
            return;
        }
        let Some(path) = self.registry_protection.delete_target.clone() else {
            self.error =
                Some(crate::language::text(language, "win11_protect_delete_select").to_owned());
            return;
        };
        let confirmation = self.registry_protection.delete_confirmation.clone();
        if confirmation != app_platform_windows::DELETE_BACKUP_CONFIRMATION {
            self.error = Some(
                crate::language::text(language, "win11_protect_delete_phrase_mismatch").to_owned(),
            );
            return;
        }
        self.registry_protection.delete_running = true;
        self.error = None;
        self.notice = None;
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = app_platform_windows::delete_registry_backup(&path, &confirmation)
                .map(|()| path)
                .map_err(|error| error.to_string());
            let _ = sender.send(WorkerMessage::BackupDeleted(result));
        });
    }

    fn start_registry_apply(&mut self, language: crate::language::Language) {
        if self.busy() || !self.registry_protection.apply_confirmed {
            return;
        }
        let (Some(resources), Some(profile), Some(preview)) =
            (&self.resources, &self.profile, &self.preview)
        else {
            self.error = Some(
                crate::language::text(language, "win11_protect_preview_required_apply").to_owned(),
            );
            return;
        };
        if profile
            .feature_states
            .get("ForceRemoveEdge")
            .copied()
            .unwrap_or(false)
        {
            self.error = Some(
                crate::language::text(language, "win11_protect_apply_edge_separate").to_owned(),
            );
            return;
        }
        let confirmation = self.registry_protection.apply_confirmation.clone();
        if confirmation != app_platform_windows::WIN11_DEBLOAT_APPLY_CONFIRMATION {
            self.error = Some(
                crate::language::text(language, "win11_protect_apply_phrase_mismatch").to_owned(),
            );
            return;
        }
        let resources = resources.clone();
        let profile = profile.clone();
        let preview = preview.clone();
        let backup_path = self.registry_protection.current_apply_backup.clone();
        if !preview.is_empty() && backup_path.is_none() {
            self.error = Some(
                crate::language::text(language, "win11_protect_backup_required_apply").to_owned(),
            );
            return;
        }
        let confirmed = self.registry_protection.apply_confirmed;
        let create_restore_point = profile
            .feature_states
            .get("CreateRestorePoint")
            .copied()
            .unwrap_or(false);
        let restart_explorer = profile.restart_explorer;
        let operation_count = preview.len();
        let expected_features = preview
            .iter()
            .map(|planned| planned.feature_id.to_ascii_lowercase())
            .collect::<BTreeSet<_>>();
        let selected_feature_ids = expected_features.iter().cloned().collect::<Vec<_>>();
        self.registry_protection.apply_running = true;
        self.state_snapshot = None;
        self.error = None;
        self.notice = None;
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result = (|| {
                let current_preview = build_win11_debloat_registry_preview(
                    &profile,
                    &resources.catalog,
                    &resources.apps,
                    &resources.registry_files,
                )
                .map_err(|error| error.to_string())?;
                if current_preview != preview {
                    return Err(crate::language::text(
                        language,
                        "win11_protect_preview_changed_apply",
                    )
                    .to_owned());
                }
                let mut telemetry_task_snapshot = None;
                if let Some(path) = backup_path {
                    let backup = app_platform_windows::inspect_registry_backup(&path, &resources)
                        .map_err(|error| error.to_string())?;
                    let backup_features = backup
                        .selected_features
                        .iter()
                        .map(|feature_id| feature_id.to_ascii_lowercase())
                        .collect::<BTreeSet<_>>();
                    if !backup.target.starts_with("CurrentUser:") {
                        return Err(crate::language::text(
                            language,
                            "win11_protect_current_user_backup_required",
                        )
                        .to_owned());
                    }
                    if backup_features != expected_features {
                        return Err(crate::language::text(
                            language,
                            "win11_protect_backup_mismatch",
                        )
                        .to_owned());
                    }
                    telemetry_task_snapshot = backup.telemetry_task_states.clone();
                }
                let selected_features = selected_feature_ids
                    .iter()
                    .map(|id| {
                        resources
                            .catalog
                            .features
                            .iter()
                            .find(|feature| feature.id.eq_ignore_ascii_case(id))
                            .map(|feature| feature.id.clone())
                            .unwrap_or_else(|| id.clone())
                    })
                    .collect::<Vec<_>>();
                let operations = preview
                    .iter()
                    .map(|planned| planned.operation.clone())
                    .collect::<Vec<_>>();
                app_platform_windows::apply_win11_debloat_registry_operations_with_telemetry(
                    &operations,
                    &selected_features,
                    telemetry_task_snapshot.as_deref(),
                    create_restore_point,
                    confirmed,
                    &confirmation,
                )
                .map_err(|error| error.to_string())?;
                let explorer_restart_error = if restart_explorer {
                    app_platform_windows::restart_windows_explorer()
                        .err()
                        .map(|error| error.to_string())
                } else {
                    None
                };
                Ok(RegistryApplySummary {
                    operation_count,
                    restore_point_created: create_restore_point,
                    telemetry_selected: selected_features
                        .iter()
                        .any(|id| id.eq_ignore_ascii_case("DisableTelemetry")),
                    explorer_restart_error,
                })
            })();
            let _ = sender.send(WorkerMessage::RegistryApplied(result));
        });
    }

    fn start_restore_preview(&mut self, language: crate::language::Language) {
        if self.busy() {
            return;
        }
        let (Some(resources), Some((_, backup))) =
            (&self.resources, &self.registry_protection.inspection)
        else {
            self.error = Some(
                crate::language::text(language, "win11_protect_inspect_before_diff").to_owned(),
            );
            return;
        };
        let resources = resources.clone();
        let backup = backup.clone();
        self.registry_protection.restore_preview_running = true;
        self.registry_protection.restore_preview = None;
        self.registry_protection.restore_confirmed = false;
        self.registry_protection.restore_confirmation.clear();
        self.error = None;
        self.notice = None;
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result =
                app_platform_windows::preview_win11_debloat_registry_restore(&backup, &resources)
                    .map_err(|error| error.to_string());
            let _ = sender.send(WorkerMessage::RestorePreview(result));
        });
    }

    fn start_registry_restore(&mut self, language: crate::language::Language) {
        if self.busy() || !self.registry_protection.restore_confirmed {
            return;
        }
        let (Some(resources), Some((_, backup)), Some(preview)) = (
            &self.resources,
            &self.registry_protection.inspection,
            &self.registry_protection.restore_preview,
        ) else {
            self.error = Some(
                crate::language::text(language, "win11_protect_backup_and_diff_required")
                    .to_owned(),
            );
            return;
        };
        let confirmation = self.registry_protection.restore_confirmation.clone();
        if confirmation != app_core::win11_debloat::WIN11_DEBLOAT_RESTORE_CONFIRMATION {
            self.error = Some(
                crate::language::text(language, "win11_protect_restore_phrase_mismatch").to_owned(),
            );
            return;
        }
        let resources = resources.clone();
        let backup = backup.clone();
        let expected_preview = preview.clone();
        let confirmed = self.registry_protection.restore_confirmed;
        self.registry_protection.restore_running = true;
        self.registry_protection.restore_confirmed = false;
        self.registry_protection.restore_confirmation.clear();
        self.state_snapshot = None;
        self.error = None;
        self.notice = None;
        let sender = self.sender.clone();
        thread::spawn(move || {
            let result =
                app_platform_windows::preview_win11_debloat_registry_restore(&backup, &resources)
                    .map_err(|error| error.to_string())
                    .and_then(|current| {
                        if current != expected_preview {
                            return Err(crate::language::text(
                                language,
                                "win11_protect_restore_preview_stale",
                            )
                            .to_owned());
                        }
                        if !confirmed
                            || confirmation
                                != app_core::win11_debloat::WIN11_DEBLOAT_RESTORE_CONFIRMATION
                        {
                            return Err(crate::language::text(
                                language,
                                "win11_protect_restore_confirm_incomplete",
                            )
                            .to_owned());
                        }
                        app_platform_windows::restore_win11_debloat_registry_backup(
                            &backup, &resources,
                        )
                        .map_err(|error| error.to_string())
                    });
            let _ = sender.send(WorkerMessage::RegistryRestored(result));
        });
    }
}
