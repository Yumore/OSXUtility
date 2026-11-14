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
    language: crate::language::Language,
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
    egui::CollapsingHeader::new(crate::language::text(language, "win11_store_heading"))
        .default_open(true)
        .show(ui, |ui| {
            ui.colored_label(
                app_material::warning(),
                crate::language::text(language, "win11_store_warning"),
            );
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        refresh_available && !action_running,
                        egui::Button::new(crate::language::text(language, "win11_store_refresh")),
                    )
                    .clicked()
                {
                    inspect_requested = true;
                }
                if state_loading {
                    ui.spinner();
                    ui.label(crate::language::text(language, "win11_store_validating"));
                }
                if action_running {
                    ui.spinner();
                    ui.label(crate::language::text(language, "win11_store_action_running"));
                }
            });
            if let Some(error) = &state_error {
                ui.colored_label(app_material::error(), error);
            } else if state_loaded {
                if let Some(path) = &state_path {
                    ui.label(crate::language::text_with_values(
                        language,
                        "win11_store_validated_path",
                        &[("path", path.display().to_string())],
                    ));
                    ui.add_enabled_ui(operation_available, |ui| {
                        ui.checkbox(
                            &mut panel.store_workflow.restore_confirmed,
                            crate::language::text(language, "win11_store_confirm_restore"),
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.label(crate::language::text(
                                language,
                                "win11_store_confirmation_phrase_restore",
                            ));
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
                                    egui::Button::new(crate::language::text(
                                        language,
                                        "win11_store_restore_button",
                                    )),
                                )
                                .clicked();
                        });
                    });
                } else if feature_selected {
                    ui.label(crate::language::text(language, "win11_store_no_state_ready"));
                    ui.add_enabled_ui(operation_available, |ui| {
                        ui.checkbox(
                            &mut panel.store_workflow.apply_confirmed,
                            crate::language::text(language, "win11_store_confirm_apply"),
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.label(crate::language::text(
                                language,
                                "win11_store_confirmation_phrase_apply",
                            ));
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
                                    egui::Button::new(crate::language::text(
                                        language,
                                        "win11_store_apply_button",
                                    )),
                                )
                                .clicked();
                        });
                    });
                } else {
                    ui.label(crate::language::text(
                        language,
                        "win11_store_no_state_select_feature",
                    ));
                }
            } else if !state_loading {
                ui.label(crate::language::text(
                    language,
                    "win11_store_disabled_until_validated",
                ));
            }
            if let Some(message) = &panel.store_workflow.last_action {
                ui.colored_label(app_material::success(), message);
            }
        });

    if inspect_requested {
        refresh_state(panel, language);
    }
    if apply_requested {
        start_action(panel, false, other_operations_busy, language);
    } else if restore_requested {
        start_action(panel, true, other_operations_busy, language);
    }
}

pub(super) fn refresh_state(panel: &mut Win11DebloatPanel, language: crate::language::Language) {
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
            Err(app_core::error::AppError::new(crate::language::text(
                language,
                "win11_store_inspection_worker_stopped",
            )))
        })
        .map_err(|error| error.to_string());
        let _ = sender.send(WorkerMessage::StoreState(result));
    });
}

fn start_action(
    panel: &mut Win11DebloatPanel,
    restore: bool,
    other_operations_busy: bool,
    language: crate::language::Language,
) {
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
                crate::language::text(language, "win11_store_select_feature_error").to_owned(),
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
        .unwrap_or_else(|_| {
            Err(crate::language::text(language, "win11_store_action_worker_stopped").to_owned())
        });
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
