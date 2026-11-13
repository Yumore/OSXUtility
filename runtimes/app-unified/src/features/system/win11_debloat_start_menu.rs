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
) {
    let selection_before = (
        panel.start_menu.scope,
        panel.start_menu.action,
        panel.start_menu.template.clone(),
    );
    let operation_available = !other_operations_busy && !panel.busy();
    let mut start_requested = false;
    ui.separator();
    ui.heading("Start Menu layout");
    ui.colored_label(
        app_material::warning(),
        "This changes start2.bin outside the registry workflow. Replacing or restoring creates a local safety backup when a current file exists; registry backups do not cover Start Menu files. All-user actions process profiles with Start Menu data plus Default where available; they may partially complete and do not roll back earlier profiles.",
    );
    ui.label("Clear writes the bundled empty layout. Replace uses a validated .bin template. Restore loads the latest per-profile backup; for Default, restore removes start2.bin so Windows can create its default layout.");

    ui.horizontal(|ui| {
        ui.radio_value(
            &mut panel.start_menu.scope,
            Win11DebloatStartMenuScope::CurrentUser,
            "Current user",
        );
        ui.radio_value(
            &mut panel.start_menu.scope,
            Win11DebloatStartMenuScope::AllUsers,
            "All profiles",
        );
    });
    if panel.start_menu.scope == Win11DebloatStartMenuScope::AllUsers {
        ui.colored_label(
            app_material::warning(),
        "All-profile actions process profiles with Start Menu data plus Default where available, and require administrator rights.",
        );
    }

    egui::ComboBox::from_label("Start Menu action")
        .selected_text(action_label(panel.start_menu.action))
        .show_ui(ui, |ui| {
            ui.selectable_value(
                &mut panel.start_menu.action,
                Win11DebloatStartMenuAction::Clear,
                "Clear pinned items",
            );
            ui.selectable_value(
                &mut panel.start_menu.action,
                Win11DebloatStartMenuAction::Replace,
                "Replace from .bin template",
            );
            ui.selectable_value(
                &mut panel.start_menu.action,
                Win11DebloatStartMenuAction::RestoreLatest,
                "Restore latest backup",
            );
        });

    if panel.start_menu.action == Win11DebloatStartMenuAction::Replace {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Choose .bin template…").clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Start Menu layout", &["bin"])
                    .pick_file()
                {
                    panel.start_menu.template = Some(path);
                }
            }
            if let Some(path) = &panel.start_menu.template {
                ui.label(format!(
                    "Selected template: {}",
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or("selected file")
                ));
            } else {
                ui.label("Select a .bin file; the provider rejects links, empty files, and files over 4 MiB.");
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
            format!("Select {feature_id} in the profile before applying this action."),
        );
    }

    if panel.start_menu.running {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Applying the Start Menu action to the selected profile scope…");
        });
        ui.colored_label(
            app_material::warning(),
            "The provider processes profiles sequentially. After starting, this action cannot be cancelled; completed profiles are not rolled back if a later profile fails.",
        );
    } else {
        let expected = confirmation_for(panel.start_menu.scope, panel.start_menu.action);
        ui.checkbox(
            &mut panel.start_menu.confirmed,
            match panel.start_menu.scope {
                Win11DebloatStartMenuScope::CurrentUser => {
                    "I confirm applying this action to the current user's Start Menu layout."
                }
                Win11DebloatStartMenuScope::AllUsers => {
                    "I confirm applying this action to all profiles with Start Menu data and the Default profile."
                }
            },
        );
        ui.horizontal_wrapped(|ui| {
            ui.label("Confirmation phrase:");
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
                    egui::Button::new("Apply Start Menu action"),
                )
                .clicked();
        });
    }

    if let Some(error) = &panel.start_menu.error {
        ui.colored_label(app_material::error(), error);
    }
    if let Some(results) = &panel.start_menu.results {
        ui.separator();
        ui.label("Per-profile outcome (profile names and backup paths are hidden):");
        for result in results {
            let status = if result.succeeded {
                "Succeeded"
            } else {
                "Failed"
            };
            let label = format!(
                "Profile {} · {} · {} · {}",
                result.number,
                status,
                if result.backup_created {
                    "safety backup created"
                } else {
                    "no new safety backup"
                }
            );
            let label = if result.succeeded {
                label
            } else {
                format!("{label} · check profile permissions and file state")
            };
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
        start(panel, other_operations_busy);
    }
}

fn action_label(action: Win11DebloatStartMenuAction) -> &'static str {
    match action {
        Win11DebloatStartMenuAction::Clear => "Clear pinned items",
        Win11DebloatStartMenuAction::Replace => "Replace from .bin template",
        Win11DebloatStartMenuAction::RestoreLatest => "Restore latest backup",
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

fn start(panel: &mut Win11DebloatPanel, other_operations_busy: bool) {
    if panel.start_menu.running || panel.busy() || other_operations_busy {
        return;
    }
    let Some(profile) = panel.profile.as_ref() else {
        panel.start_menu.error = Some("Load a Win11 Debloat profile before continuing.".to_owned());
        return;
    };
    if let Some(feature_id) = required_feature(panel.start_menu.scope, panel.start_menu.action) {
        let selected = profile
            .feature_states
            .iter()
            .find(|(id, _)| id.eq_ignore_ascii_case(feature_id))
            .is_some_and(|(_, selected)| *selected);
        if !selected {
            panel.start_menu.error = Some(format!(
                "Select {feature_id} in the profile before applying this action."
            ));
            return;
        }
    }
    let expected = confirmation_for(panel.start_menu.scope, panel.start_menu.action);
    if !panel.start_menu.confirmed || panel.start_menu.confirmation != expected {
        panel.start_menu.error = Some(
            "Check the consent box and enter the exact confirmation phrase for this scope and action."
                .to_owned(),
        );
        return;
    }
    if panel.start_menu.action == Win11DebloatStartMenuAction::Replace
        && panel.start_menu.template.is_none()
    {
        panel.start_menu.error =
            Some("Select a .bin template file before replacing the layout.".to_owned());
        return;
    }

    let scope = panel.start_menu.scope;
    let action = panel.start_menu.action;
    let template = panel.start_menu.template.clone();
    let confirmation = panel.start_menu.confirmation.clone();
    let sender = panel.sender.clone();
    thread::spawn(move || {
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
        .unwrap_or_else(|_| Err("The Start Menu worker exited unexpectedly.".to_owned()));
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
