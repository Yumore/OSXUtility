use super::*;
use std::panic::{catch_unwind, AssertUnwindSafe};

#[derive(Default)]
pub(super) struct StoreWorkflow {
    initialized: bool,
    pub(super) state_loading: bool,
    pub(super) state_loaded: bool,
    pub(super) state_path: Option<PathBuf>,
    pub(super) state_error: Option<String>,
    pub(super) action_running: bool,
    pub(super) apply_confirmed: bool,
    pub(super) apply_confirmation: String,
    pub(super) restore_confirmed: bool,
    pub(super) restore_confirmation: String,
    pub(super) last_action: Option<String>,
}

pub(super) enum StoreActionOutcome {
    Applied,
    Restored,
}

pub(super) fn render(
    panel: &mut Win11DebloatPanel,
    ui: &mut egui::Ui,
    other_operations_busy: bool,
) {
    let mut inspect_requested = false;
    if !panel.store_workflow.initialized && panel.profile.is_some() {
        panel.store_workflow.initialized = true;
        inspect_requested = true;
    }

    let feature_selected = panel
        .profile
        .as_ref()
        .and_then(|profile| profile.feature_states.get("DisableStoreSearchSuggestions"))
        .copied()
        .unwrap_or(false);
    let state_path = panel.store_workflow.state_path.clone();
    let state_error = panel.store_workflow.state_error.clone();
    let state_loaded = panel.store_workflow.state_loaded;
    let state_loading = panel.store_workflow.state_loading;
    let action_running = panel.store_workflow.action_running;
    let operation_available =
        !other_operations_busy && !panel.busy() && !state_loading && state_loaded;
    let refresh_available = !other_operations_busy && !panel.busy() && !state_loading;
    let mut apply_requested = false;
    let mut restore_requested = false;

    ui.separator();
    egui::CollapsingHeader::new("Store search suggestions ACL")
        .default_open(true)
        .show(ui, |ui| {
            ui.colored_label(
                app_material::warning(),
                "This changes the current user's Microsoft Store store.db DACL by adding an Everyone deny-full-control ACE. It may affect Store access. Apply saves the original ACL first; restore refuses to overwrite ACL changes made by another program.",
            );
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        refresh_available && !action_running,
                        egui::Button::new("Refresh Store ACL restore state"),
                    )
                    .clicked()
                {
                    inspect_requested = true;
                }
                if state_loading {
                    ui.spinner();
                    ui.label("Validating the local Store ACL restore state…");
                }
                if action_running {
                    ui.spinner();
                    ui.label("Applying or restoring the Store database ACL…");
                }
            });
            if let Some(error) = &state_error {
                ui.colored_label(app_material::error(), error);
            } else if state_loaded {
                if let Some(path) = &state_path {
                    ui.label(format!("Validated restore state: {}", path.display()));
                    ui.add_enabled_ui(operation_available, |ui| {
                        ui.checkbox(
                            &mut panel.store_workflow.restore_confirmed,
                            "I confirm restoring the Store database ACL to its saved pre-apply state.",
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Restore confirmation phrase:");
                            ui.add(
                                egui::TextEdit::singleline(
                                    &mut panel.store_workflow.restore_confirmation,
                                )
                                .desired_width(310.0)
                                .hint_text(
                                    app_platform_windows::WIN11_DEBLOAT_STORE_SUGGESTIONS_RESTORE_CONFIRMATION,
                                ),
                            );
                            restore_requested = ui
                                .add_enabled(
                                    panel.store_workflow.restore_confirmed
                                        && panel.store_workflow.restore_confirmation
                                            == app_platform_windows::WIN11_DEBLOAT_STORE_SUGGESTIONS_RESTORE_CONFIRMATION,
                                    egui::Button::new("Restore saved Store ACL"),
                                )
                                .clicked();
                        });
                    });
                } else if feature_selected {
                    ui.label("No Store ACL restore state exists. The selected profile feature is ready for an explicit apply.");
                    ui.add_enabled_ui(operation_available, |ui| {
                        ui.checkbox(
                            &mut panel.store_workflow.apply_confirmed,
                            "I confirm changing the current user's Store database ACL and saving a restore state.",
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Apply confirmation phrase:");
                            ui.add(
                                egui::TextEdit::singleline(
                                    &mut panel.store_workflow.apply_confirmation,
                                )
                                .desired_width(310.0)
                                .hint_text(
                                    app_platform_windows::WIN11_DEBLOAT_STORE_SUGGESTIONS_APPLY_CONFIRMATION,
                                ),
                            );
                            apply_requested = ui
                                .add_enabled(
                                    panel.store_workflow.apply_confirmed
                                        && panel.store_workflow.apply_confirmation
                                            == app_platform_windows::WIN11_DEBLOAT_STORE_SUGGESTIONS_APPLY_CONFIRMATION,
                                    egui::Button::new("Disable current-user Store suggestions"),
                                )
                                .clicked();
                        });
                    });
                } else {
                    ui.label("No ACL restore state exists. Select DisableStoreSearchSuggestions in the profile before applying this operation.");
                }
            } else if !state_loading {
                ui.label("Store ACL actions stay disabled until the local restore state has been validated.");
            }
            if let Some(message) = &panel.store_workflow.last_action {
                ui.colored_label(app_material::success(), message);
            }
        });

    if inspect_requested {
        refresh_state(panel);
    }
    if apply_requested {
        start_action(panel, false, other_operations_busy);
    } else if restore_requested {
        start_action(panel, true, other_operations_busy);
    }
}

pub(super) fn refresh_state(panel: &mut Win11DebloatPanel) {
    if panel.store_workflow.state_loading || panel.store_workflow.action_running {
        return;
    }
    panel.store_workflow.state_loading = true;
    panel.store_workflow.state_loaded = false;
    panel.store_workflow.state_path = None;
    panel.store_workflow.state_error = None;
    let sender = panel.sender.clone();
    thread::spawn(move || {
        let result = catch_unwind(AssertUnwindSafe(|| {
            app_platform_windows::inspect_win11_debloat_store_suggestions_state()
        }))
        .unwrap_or_else(|_| {
            Err(app_core::error::AppError::new(
                "Store restore-state inspection worker exited unexpectedly.",
            ))
        })
        .map_err(|error| error.to_string());
        let _ = sender.send(WorkerMessage::StoreState(result));
    });
}

fn start_action(panel: &mut Win11DebloatPanel, restore: bool, other_operations_busy: bool) {
    if panel.store_workflow.action_running
        || panel.store_workflow.state_loading
        || !panel.store_workflow.state_loaded
        || panel.busy()
        || other_operations_busy
    {
        return;
    }
    if restore {
        if panel.store_workflow.state_path.is_none()
            || !panel.store_workflow.restore_confirmed
            || panel.store_workflow.restore_confirmation
                != app_platform_windows::WIN11_DEBLOAT_STORE_SUGGESTIONS_RESTORE_CONFIRMATION
        {
            return;
        }
    } else {
        let feature_selected = panel
            .profile
            .as_ref()
            .and_then(|profile| profile.feature_states.get("DisableStoreSearchSuggestions"))
            .copied()
            .unwrap_or(false);
        if !feature_selected {
            panel.error = Some(
                "Select DisableStoreSearchSuggestions in the profile before applying the Store ACL operation.".to_owned(),
            );
            return;
        }
        if panel.store_workflow.state_path.is_some()
            || !panel.store_workflow.apply_confirmed
            || panel.store_workflow.apply_confirmation
                != app_platform_windows::WIN11_DEBLOAT_STORE_SUGGESTIONS_APPLY_CONFIRMATION
        {
            return;
        }
    }

    let confirmed = if restore {
        panel.store_workflow.restore_confirmed
    } else {
        panel.store_workflow.apply_confirmed
    };
    let confirmation = if restore {
        panel.store_workflow.restore_confirmation.clone()
    } else {
        panel.store_workflow.apply_confirmation.clone()
    };
    let sender = panel.sender.clone();
    thread::spawn(move || {
        let result = catch_unwind(AssertUnwindSafe(|| {
            if restore {
                app_platform_windows::restore_win11_debloat_store_suggestions(
                    confirmed,
                    &confirmation,
                )
                .map(|()| StoreActionOutcome::Restored)
            } else {
                app_platform_windows::apply_win11_debloat_store_suggestions(
                    confirmed,
                    &confirmation,
                )
                .map(|_| StoreActionOutcome::Applied)
            }
            .map_err(|error| error.to_string())
        }))
        .unwrap_or_else(|_| Err("The Store ACL action worker exited unexpectedly.".to_owned()));
        let _ = sender.send(WorkerMessage::StoreAction(result));
    });

    panel.store_workflow.action_running = true;
    panel.store_workflow.apply_confirmed = false;
    panel.store_workflow.apply_confirmation.clear();
    panel.store_workflow.restore_confirmed = false;
    panel.store_workflow.restore_confirmation.clear();
    panel.store_workflow.last_action = None;
    panel.error = None;
    panel.notice = None;
}
