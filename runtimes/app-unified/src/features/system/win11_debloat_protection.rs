use super::*;

pub(super) fn start_backup_listing(panel: &mut Win11DebloatPanel) {
    if panel.busy() {
        return;
    }
    let Some(resources) = panel.resources.clone() else {
        panel.error = Some("Load the catalog before listing local backups.".to_owned());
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
) -> String {
    if !outcome.telemetry_tasks_applicable {
        "Win11 Debloat registry backup restored.".to_owned()
    } else if outcome.telemetry_task_snapshot_available {
        format!(
            "Win11 Debloat registry backup restored; re-enabled {} scheduled tasks that were enabled in the backup.",
            outcome.telemetry_tasks_restored
        )
    } else {
        "Win11 Debloat registry backup restored. It has no telemetry task snapshot, so scheduled tasks were not changed.".to_owned()
    }
}

impl Win11DebloatPanel {
    pub(super) fn render_protected_registry_controls(
        &mut self,
        ui: &mut egui::Ui,
        other_operations_busy: bool,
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

        egui::CollapsingHeader::new("Protected registry backup, apply and restore")
            .default_open(true)
            .show(ui, |ui| {
                ui.label("Editing and previewing never writes registry values. Apply requires an operation-specific confirmation and a matching local backup; the Windows provider captures rollback state before writing.");
                if self.registry_protection.inspection_running
                    || self.registry_protection.delete_running
                    || self.registry_protection.apply_running
                    || self.registry_protection.restore_running
                {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(if self.registry_protection.inspection_running {
                            "Validating backup structure…"
                        } else if self.registry_protection.delete_running {
                            "Deleting backup file…"
                        } else if self.registry_protection.apply_running {
                            "Applying the confirmed registry preview…"
                        } else {
                            "Restoring the confirmed registry backup…"
                        });
                    });
                }
                if has_registry_operations {
                    ui.colored_label(
                        app_material::error(),
                        "The current preview contains registry changes. Create its local pre-change backup before applying it.",
                    );
                    if preview_requires_administrator {
                        ui.colored_label(
                            app_material::warning(),
                            "This preview includes HKLM settings and needs Windows administrator permission. Provider write-back and rollback checks still apply.",
                        );
                    }
                    if let Some(path) = &self.registry_protection.current_apply_backup {
                        ui.colored_label(
                            app_material::success(),
                            format!("Matching backup: {}", path.display()),
                        );
                    } else {
                        ui.label("Generate a fresh preview after profile edits, then create its backup. A backup from a different preview cannot authorize Apply.");
                    }
                    backup_requested = ui
                        .add_enabled(
                            enabled && has_preview && has_registry_operations,
                            egui::Button::new(if self.registry_protection.backup_running {
                                "Creating pre-change backup…"
                            } else {
                                "Create pre-change registry backup"
                            }),
                        )
                        .clicked();
                }
                if restore_point_selected {
                    ui.label("The selected profile asks Windows to create a system restore point before registry writes. Windows protection settings or frequency limits may reject it.");
                }
                if restart_explorer {
                    ui.colored_label(
                        app_material::warning(),
                        "After a successful apply, this profile requests an Explorer restart; open File Explorer windows can close briefly.",
                    );
                }
                if force_edge_selected {
                    ui.colored_label(
                        app_material::warning(),
                        "ForceRemoveEdge is a separate removal workflow and is not included in registry Apply.",
                    );
                }
                if has_preview && (has_registry_operations || restore_point_selected) {
                    ui.checkbox(
                        &mut self.registry_protection.apply_confirmed,
                        if has_registry_operations {
                            "I confirm applying the current registry preview."
                        } else {
                            "I confirm requesting a Windows system restore point."
                        },
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Apply confirmation phrase:");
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
                                egui::Button::new("Apply current registry preview"),
                            )
                            .clicked();
                    });
                }

                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(enabled, egui::Button::new("Refresh local backups"))
                        .clicked()
                    {
                        refresh_requested = true;
                    }
                    if ui
                        .add_enabled(enabled, egui::Button::new("Inspect backup file…"))
                        .clicked()
                    {
                        inspect_file_requested = true;
                    }
                    if self.registry_protection.listing_running {
                        ui.spinner();
                        ui.label("Reading local backup files…");
                    }
                });
                if !self.registry_protection.listing_loaded {
                    ui.label("The backup list is read only and loads only when requested.");
                } else if self.registry_protection.backup_entries.is_empty()
                    && !self.registry_protection.listing_running
                {
                    ui.label("No managed Win11 Debloat backups were found.");
                }
                if self.registry_protection.backup_entries.len() > 200 {
                    ui.label(format!(
                        "Showing 200 of {} local backups.",
                        self.registry_protection.backup_entries.len()
                    ));
                }
                egui::ScrollArea::vertical()
                    .id_salt("win11_debloat_registry_backups")
                    .max_height(260.0)
                    .show(ui, |ui| {
                        for entry in entries.iter().take(200) {
                            ui.group(|ui| {
                                ui.label(format!(
                                    "{} bytes · {} · {}",
                                    entry.byte_count,
                                    entry.created_at.as_deref().unwrap_or("date unavailable"),
                                    entry.target.as_deref().unwrap_or("invalid or incompatible backup")
                                ));
                                ui.monospace(entry.path.display().to_string());
                                if let Some(error) = &entry.error {
                                    ui.colored_label(app_material::error(), error);
                                } else {
                                    ui.label(format!(
                                        "{} selected features",
                                        entry.feature_count.unwrap_or_default()
                                    ));
                                }
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .add_enabled(
                                            enabled && entry.error.is_none(),
                                            egui::Button::new("Inspect"),
                                        )
                                        .clicked()
                                    {
                                        inspect_path = Some(entry.path.clone());
                                    }
                                    if ui
                                        .add_enabled(
                                            enabled,
                                            egui::Button::new("Delete backup file…"),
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
                            format!(
                                "Permanently delete this local backup file. Registry state will not change: {}",
                                path.display()
                            ),
                        );
                        ui.checkbox(
                            &mut self.registry_protection.delete_confirmed,
                            "I confirm permanent deletion of this backup file.",
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Delete confirmation phrase:");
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
                                    egui::Button::new("Confirm permanent deletion"),
                                )
                                .clicked();
                            if ui
                                .add_enabled(
                                    !self.registry_protection.delete_running,
                                    egui::Button::new("Cancel"),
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
                    ui.strong("Backup validated for restore");
                    ui.label(format!(
                        "Version {version} · target {target} · computer {} · created {}",
                        if computer.is_empty() { "not recorded" } else { computer },
                        if created.is_empty() { "not recorded" } else { created }
                    ));
                    ui.monospace(path);
                    ui.label(format!(
                        "{} selected features · {undo_count} undo features · {key_count} registry roots",
                        features.len()
                    ));
                    if features
                        .iter()
                        .any(|feature| feature.eq_ignore_ascii_case("DisableTelemetry"))
                    {
                        match telemetry {
                            Some((total, enabled, disabled)) => ui.label(format!(
                                "Telemetry task snapshot: {total}; originally enabled {enabled}, disabled {disabled}, unresolved {}.",
                                total.saturating_sub(enabled + disabled)
                            )),
                            None => ui.colored_label(
                                app_material::warning(),
                                "This older backup has no telemetry task snapshot; restore will not change those scheduled tasks.",
                            ),
                        };
                    }
                    egui::ScrollArea::vertical()
                        .id_salt("win11_debloat_backup_inspection")
                        .max_height(150.0)
                        .show(ui, |ui| {
                            ui.label(format!("Selected features: {}", features.join(", ")));
                            for (root, values, subkeys) in roots {
                                ui.monospace(format!("{root} · {values} values · {subkeys} direct subkeys"));
                            }
                            if *key_count > roots.len() {
                                ui.label(format!("{} additional registry roots omitted.", key_count - roots.len()));
                            }
                        });
                    ui.colored_label(
                        app_material::warning(),
                        "Inspection validates the backup structure and feature allowlist. It does not write registry values.",
                    );
                    ui.colored_label(
                        app_material::error(),
                        format!("Restore writes backed-up values to target {target}. Keys and values absent from the backup are preserved; the provider captures rollback state before writing. The preview can become stale if Windows changes afterward."),
                    );
                    ui.horizontal_wrapped(|ui| {
                        restore_preview_requested = ui
                            .add_enabled(
                                enabled,
                                egui::Button::new(if self.registry_protection.restore_preview_running {
                                    "Checking restore differences…"
                                } else {
                                    "Check restore differences"
                                }),
                            )
                            .clicked();
                        if self.registry_protection.restore_preview_running {
                            ui.spinner();
                        }
                    });
                    if let Some(diff) = &restore_preview {
                        ui.label(format!(
                            "Restore diff: create {} keys · delete {} keys · write {} values · delete {} values · already matching {}",
                            diff.registry_keys_to_create,
                            diff.registry_keys_to_delete,
                            diff.values_to_set,
                            diff.values_to_delete,
                            diff.values_already_matching
                        ));
                        if diff.telemetry_task_snapshot_available {
                            ui.label(format!("The restore would re-enable {} scheduled tasks that were enabled in the backup and are currently disabled.", diff.telemetry_tasks_to_enable));
                        } else if features.iter().any(|feature| feature.eq_ignore_ascii_case("DisableTelemetry")) {
                            ui.colored_label(app_material::warning(), "No telemetry task snapshot is available; scheduled tasks will not be changed.");
                        }
                        egui::CollapsingHeader::new(format!("Restore paths · {} changes", diff.total_changes()))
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
                            ui.label(format!(
                                "{} additional changes are omitted from the path list.",
                                diff.total_changes() - diff.changes.len()
                            ));
                        }
                        ui.checkbox(
                            &mut self.registry_protection.restore_confirmed,
                            format!("I confirm restoring this backup to {target}."),
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Restore confirmation phrase:");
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
                                    egui::Button::new("Restore this registry backup"),
                                )
                                .clicked();
                        });
                    } else {
                        ui.label("Run the read-only difference check before confirming restore.");
                    }
                }
            });

        if refresh_requested {
            start_backup_listing(self);
        }
        if backup_requested {
            self.start_registry_backup();
        }
        if apply_requested {
            self.start_registry_apply();
        }
        if inspect_file_requested {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Win11 Debloat registry backup", &["json"])
                .pick_file()
            {
                inspect_path = Some(path);
            }
        }
        if let Some(path) = inspect_path {
            self.start_backup_inspection(path);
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
            self.start_backup_delete();
        }
        if restore_preview_requested {
            self.start_restore_preview();
        }
        if restore_requested {
            self.start_registry_restore();
        }
    }

    fn start_registry_backup(&mut self) {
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
                Some("The current preview has no registry operations to back up.".to_owned());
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
                    return Err("The profile changed after preview. Generate a fresh preview before creating a backup.".to_owned());
                }
                app_platform_windows::capture_and_save_registry_backup(&resources, &profile)
                    .map(|path| (path, feature_count))
                    .map_err(|error| error.to_string())
            });
            let _ = sender.send(WorkerMessage::BackupCreated(result));
        });
    }

    fn start_backup_inspection(&mut self, path: PathBuf) {
        if self.busy() {
            return;
        }
        let Some(resources) = self.resources.clone() else {
            self.error = Some("Load the catalog before inspecting a backup.".to_owned());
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

    fn start_backup_delete(&mut self) {
        if self.busy() || !self.registry_protection.delete_confirmed {
            return;
        }
        let Some(path) = self.registry_protection.delete_target.clone() else {
            self.error = Some("Select a local backup file before deleting.".to_owned());
            return;
        };
        let confirmation = self.registry_protection.delete_confirmation.clone();
        if confirmation != app_platform_windows::DELETE_BACKUP_CONFIRMATION {
            self.error = Some("The backup deletion confirmation phrase does not match.".to_owned());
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

    fn start_registry_apply(&mut self) {
        if self.busy() || !self.registry_protection.apply_confirmed {
            return;
        }
        let (Some(resources), Some(profile), Some(preview)) =
            (&self.resources, &self.profile, &self.preview)
        else {
            self.error =
                Some("Generate a current registry preview before applying the profile.".to_owned());
            return;
        };
        if profile
            .feature_states
            .get("ForceRemoveEdge")
            .copied()
            .unwrap_or(false)
        {
            self.error = Some("ForceRemoveEdge is a separate removal workflow and cannot be included in registry Apply.".to_owned());
            return;
        }
        let confirmation = self.registry_protection.apply_confirmation.clone();
        if confirmation != app_platform_windows::WIN11_DEBLOAT_APPLY_CONFIRMATION {
            self.error = Some("The registry apply confirmation phrase does not match.".to_owned());
            return;
        }
        let resources = resources.clone();
        let profile = profile.clone();
        let preview = preview.clone();
        let backup_path = self.registry_protection.current_apply_backup.clone();
        if !preview.is_empty() && backup_path.is_none() {
            self.error = Some("Create a fresh local backup for the current preview before applying registry changes.".to_owned());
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
                    return Err("The current profile no longer matches the displayed preview. Generate a fresh preview and backup.".to_owned());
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
                        return Err(
                            "The selected registry apply requires a current-user backup."
                                .to_owned(),
                        );
                    }
                    if backup_features != expected_features {
                        return Err("The backup does not match the current preview features. Create a new backup.".to_owned());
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

    fn start_restore_preview(&mut self) {
        if self.busy() {
            return;
        }
        let (Some(resources), Some((_, backup))) =
            (&self.resources, &self.registry_protection.inspection)
        else {
            self.error =
                Some("Inspect a validated backup before checking restore differences.".to_owned());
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

    fn start_registry_restore(&mut self) {
        if self.busy() || !self.registry_protection.restore_confirmed {
            return;
        }
        let (Some(resources), Some((_, backup)), Some(preview)) = (
            &self.resources,
            &self.registry_protection.inspection,
            &self.registry_protection.restore_preview,
        ) else {
            self.error = Some(
                "Inspect a backup and check its current restore differences before restoring."
                    .to_owned(),
            );
            return;
        };
        let confirmation = self.registry_protection.restore_confirmation.clone();
        if confirmation != app_core::win11_debloat::WIN11_DEBLOAT_RESTORE_CONFIRMATION {
            self.error =
                Some("The registry restore confirmation phrase does not match.".to_owned());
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
            let result = app_platform_windows::preview_win11_debloat_registry_restore(
                &backup,
                &resources,
            )
            .map_err(|error| error.to_string())
            .and_then(|current| {
                if current != expected_preview {
                    return Err("The system changed after the displayed restore preview. Run the difference check again before restoring.".to_owned());
                }
                if !confirmed
                    || confirmation != app_core::win11_debloat::WIN11_DEBLOAT_RESTORE_CONFIRMATION
                {
                    return Err("The registry restore confirmation is incomplete.".to_owned());
                }
                app_platform_windows::restore_win11_debloat_registry_backup(&backup, &resources)
                    .map_err(|error| error.to_string())
            });
            let _ = sender.send(WorkerMessage::RegistryRestored(result));
        });
    }
}
