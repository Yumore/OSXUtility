use super::*;
use app_platform_windows::{
    Win11DebloatStartMenuAction, Win11DebloatStartMenuScope,
    WIN11_DEBLOAT_START_MENU_ALL_CONFIRMATION, WIN11_DEBLOAT_START_MENU_CURRENT_CONFIRMATION,
    WIN11_DEBLOAT_START_MENU_RESTORE_ALL_CONFIRMATION,
    WIN11_DEBLOAT_START_MENU_RESTORE_CURRENT_CONFIRMATION,
};
use std::panic::{catch_unwind, AssertUnwindSafe};

pub(super) struct StartMenuWorkflow {
    pub(super) running: bool,
    scope: Win11DebloatStartMenuScope,
    action: Win11DebloatStartMenuAction,
    template: Option<PathBuf>,
    pub(super) confirmed: bool,
    pub(super) confirmation: String,
    pub(super) results: Option<Vec<ProfileOutcome>>,
    pub(super) error: Option<String>,
}

#[derive(Clone)]
pub(super) struct ProfileOutcome {
    pub(super) number: usize,
    pub(super) succeeded: bool,
    pub(super) backup_created: bool,
}

impl Default for StartMenuWorkflow {
    fn default() -> Self {
        Self {
            running: false,
            scope: Win11DebloatStartMenuScope::CurrentUser,
            action: Win11DebloatStartMenuAction::Clear,
            template: None,
            confirmed: false,
            confirmation: String::new(),
            results: None,
            error: None,
        }
    }
}

pub(super) fn render(
    panel: &mut Win11DebloatPanel,
    ui: &mut egui::Ui,
    other_operations_busy: bool,
    language: crate::language::Language,
) {
    let selection_before = (
        panel.start_menu.scope,
        panel.start_menu.action,
        panel.start_menu.template.clone(),
    );
    let operation_available = !other_operations_busy && !panel.busy();
    let mut start_requested = false;
    ui.separator();
    ui.heading(crate::language::text(language, "win11_start_heading"));
    ui.colored_label(
        app_material::warning(),
        crate::language::text(language, "win11_start_safety_warning"),
    );
    ui.label(crate::language::text(
        language,
        "win11_start_action_description",
    ));

    ui.horizontal(|ui| {
        ui.radio_value(
            &mut panel.start_menu.scope,
            Win11DebloatStartMenuScope::CurrentUser,
            crate::language::text(language, "win11_start_scope_current"),
        );
        ui.radio_value(
            &mut panel.start_menu.scope,
            Win11DebloatStartMenuScope::AllUsers,
            crate::language::text(language, "win11_start_scope_all"),
        );
    });
    if panel.start_menu.scope == Win11DebloatStartMenuScope::AllUsers {
        ui.colored_label(
            app_material::warning(),
            crate::language::text(language, "win11_start_all_profiles_warning"),
        );
    }

    egui::ComboBox::from_label(crate::language::text(language, "win11_start_action_label"))
        .selected_text(action_label(language, panel.start_menu.action))
        .show_ui(ui, |ui| {
            ui.selectable_value(
                &mut panel.start_menu.action,
                Win11DebloatStartMenuAction::Clear,
                crate::language::text(language, "win11_start_action_clear"),
            );
            ui.selectable_value(
                &mut panel.start_menu.action,
                Win11DebloatStartMenuAction::Replace,
                crate::language::text(language, "win11_start_action_replace"),
            );
            ui.selectable_value(
                &mut panel.start_menu.action,
                Win11DebloatStartMenuAction::RestoreLatest,
                crate::language::text(language, "win11_start_action_restore"),
            );
        });

    if panel.start_menu.action == Win11DebloatStartMenuAction::Replace {
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(crate::language::text(
                    language,
                    "win11_start_choose_template",
                ))
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter(
                        crate::language::text(language, "win11_start_file_filter"),
                        &["bin"],
                    )
                    .pick_file()
                {
                    panel.start_menu.template = Some(path);
                }
            }
            if let Some(path) = &panel.start_menu.template {
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(crate::language::text(language, "win11_start_selected_file"))
                    .to_owned();
                ui.label(crate::language::text_with_values(
                    language,
                    "win11_start_selected_template",
                    &[("name", name)],
                ));
            } else {
                ui.label(crate::language::text(language, "win11_start_template_hint"));
            }
        });
    }

    if selection_before
        != (
            panel.start_menu.scope,
            panel.start_menu.action,
            panel.start_menu.template.clone(),
        )
    {
        panel.start_menu.confirmed = false;
        panel.start_menu.confirmation.clear();
        panel.start_menu.results = None;
        panel.start_menu.error = None;
    }

    let feature_id = required_feature(panel.start_menu.scope, panel.start_menu.action);
    let feature_enabled = feature_id.map_or(true, |feature_id| {
        panel
            .profile
            .as_ref()
            .and_then(|profile| {
                profile
                    .feature_states
                    .iter()
                    .find(|(id, _)| id.eq_ignore_ascii_case(feature_id))
                    .map(|(_, selected)| *selected)
            })
            .unwrap_or(false)
    });
    if let Some(feature_id) = feature_id.filter(|_| !feature_enabled) {
        ui.colored_label(
            app_material::warning(),
            crate::language::text_with_values(
                language,
                "win11_start_select_feature",
                &[("feature", feature_id.to_owned())],
            ),
        );
    }

    if panel.start_menu.running {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(crate::language::text(language, "win11_start_running"));
        });
        ui.colored_label(
            app_material::warning(),
            crate::language::text(language, "win11_start_running_warning"),
        );
    } else {
        let expected = confirmation_for(panel.start_menu.scope, panel.start_menu.action);
        ui.checkbox(
            &mut panel.start_menu.confirmed,
            match panel.start_menu.scope {
                Win11DebloatStartMenuScope::CurrentUser => {
                    crate::language::text(language, "win11_start_confirm_current")
                }
                Win11DebloatStartMenuScope::AllUsers => {
                    crate::language::text(language, "win11_start_confirm_all")
                }
            },
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::language::text(
                language,
                "win11_start_confirmation_phrase",
            ));
            ui.add(
                egui::TextEdit::singleline(&mut panel.start_menu.confirmation)
                    .desired_width(350.0)
                    .hint_text(expected),
            );
            let template_ready = panel.start_menu.action != Win11DebloatStartMenuAction::Replace
                || panel.start_menu.template.as_deref().is_some_and(|path| {
                    path.extension()
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("bin"))
                });
            start_requested = ui
                .add_enabled(
                    operation_available
                        && feature_enabled
                        && template_ready
                        && panel.start_menu.confirmed
                        && panel.start_menu.confirmation == expected,
                    egui::Button::new(crate::language::text(language, "win11_start_apply_button")),
                )
                .clicked();
        });
    }

    if let Some(error) = &panel.start_menu.error {
        ui.colored_label(app_material::error(), error);
    }
    if let Some(results) = &panel.start_menu.results {
        ui.separator();
        ui.label(crate::language::text(
            language,
            "win11_start_outcome_heading",
        ));
        for result in results {
            let status = if result.succeeded {
                crate::language::text(language, "win11_start_status_success")
            } else {
                crate::language::text(language, "win11_start_status_failed")
            };
            let backup = if result.backup_created {
                crate::language::text(language, "win11_start_backup_created")
            } else {
                crate::language::text(language, "win11_start_backup_not_created")
            };
            let mut label = crate::language::text_with_values(
                language,
                "win11_start_profile_outcome",
                &[
                    ("number", result.number.to_string()),
                    ("status", status.to_owned()),
                    ("backup", backup.to_owned()),
                ],
            );
            if !result.succeeded {
                label.push_str(crate::language::text(
                    language,
                    "win11_start_outcome_failure_hint",
                ));
            }
            ui.colored_label(
                if result.succeeded {
                    app_material::success()
                } else {
                    app_material::error()
                },
                label,
            );
        }
    }

    if start_requested {
        start(panel, other_operations_busy, language);
    }
}

fn action_label(
    language: crate::language::Language,
    action: Win11DebloatStartMenuAction,
) -> &'static str {
    match action {
        Win11DebloatStartMenuAction::Clear => {
            crate::language::text(language, "win11_start_action_clear")
        }
        Win11DebloatStartMenuAction::Replace => {
            crate::language::text(language, "win11_start_action_replace")
        }
        Win11DebloatStartMenuAction::RestoreLatest => {
            crate::language::text(language, "win11_start_action_restore")
        }
    }
}

fn required_feature(
    scope: Win11DebloatStartMenuScope,
    action: Win11DebloatStartMenuAction,
) -> Option<&'static str> {
    match (scope, action) {
        (Win11DebloatStartMenuScope::CurrentUser, Win11DebloatStartMenuAction::Clear) => {
            Some("ClearStart")
        }
        (Win11DebloatStartMenuScope::CurrentUser, Win11DebloatStartMenuAction::Replace) => {
            Some("ReplaceStart")
        }
        (Win11DebloatStartMenuScope::AllUsers, Win11DebloatStartMenuAction::Clear) => {
            Some("ClearStartAllUsers")
        }
        (Win11DebloatStartMenuScope::AllUsers, Win11DebloatStartMenuAction::Replace) => {
            Some("ReplaceStartAllUsers")
        }
        (_, Win11DebloatStartMenuAction::RestoreLatest) => None,
    }
}

fn confirmation_for(
    scope: Win11DebloatStartMenuScope,
    action: Win11DebloatStartMenuAction,
) -> &'static str {
    match (scope, action) {
        (Win11DebloatStartMenuScope::CurrentUser, Win11DebloatStartMenuAction::RestoreLatest) => {
            WIN11_DEBLOAT_START_MENU_RESTORE_CURRENT_CONFIRMATION
        }
        (Win11DebloatStartMenuScope::AllUsers, Win11DebloatStartMenuAction::RestoreLatest) => {
            WIN11_DEBLOAT_START_MENU_RESTORE_ALL_CONFIRMATION
        }
        (Win11DebloatStartMenuScope::CurrentUser, _) => {
            WIN11_DEBLOAT_START_MENU_CURRENT_CONFIRMATION
        }
        (Win11DebloatStartMenuScope::AllUsers, _) => WIN11_DEBLOAT_START_MENU_ALL_CONFIRMATION,
    }
}

fn start(
    panel: &mut Win11DebloatPanel,
    other_operations_busy: bool,
    language: crate::language::Language,
) {
    if panel.start_menu.running || panel.busy() || other_operations_busy {
        return;
    }
    let Some(profile) = panel.profile.as_ref() else {
        panel.start_menu.error =
            Some(crate::language::text(language, "win11_start_load_profile").to_owned());
        return;
    };
    if let Some(feature_id) = required_feature(panel.start_menu.scope, panel.start_menu.action) {
        let selected = profile
            .feature_states
            .iter()
            .find(|(id, _)| id.eq_ignore_ascii_case(feature_id))
            .is_some_and(|(_, selected)| *selected);
        if !selected {
            panel.start_menu.error = Some(crate::language::text_with_values(
                language,
                "win11_start_select_feature",
                &[("feature", feature_id.to_owned())],
            ));
            return;
        }
    }
    let expected = confirmation_for(panel.start_menu.scope, panel.start_menu.action);
    if !panel.start_menu.confirmed || panel.start_menu.confirmation != expected {
        panel.start_menu.error =
            Some(crate::language::text(language, "win11_start_confirmation_required").to_owned());
        return;
    }
    if panel.start_menu.action == Win11DebloatStartMenuAction::Replace
        && panel.start_menu.template.is_none()
    {
        panel.start_menu.error =
            Some(crate::language::text(language, "win11_start_template_required").to_owned());
        return;
    }

    let scope = panel.start_menu.scope;
    let action = panel.start_menu.action;
    let template = panel.start_menu.template.clone();
    let confirmation = panel.start_menu.confirmation.clone();
    let sender = panel.sender.clone();
    thread::spawn(move || {
        let worker_failed = crate::language::text(language, "win11_start_worker_failed").to_owned();
        let result = catch_unwind(AssertUnwindSafe(|| {
            app_platform_windows::apply_win11_debloat_start_menu(
                scope,
                action,
                template.as_deref(),
                true,
                &confirmation,
            )
            .map_err(|error| error.to_string())
        }))
        .unwrap_or_else(|_| Err(worker_failed));
        let _ = sender.send(WorkerMessage::StartMenuApplied(result));
    });

    panel.start_menu.running = true;
    panel.start_menu.confirmed = false;
    panel.start_menu.confirmation.clear();
    panel.start_menu.results = None;
    panel.start_menu.error = None;
    panel.state_snapshot = None;
    panel.error = None;
    panel.notice = None;
}
