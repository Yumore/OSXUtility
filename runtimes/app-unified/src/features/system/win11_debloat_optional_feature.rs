use super::*;
use app_integration::{
    Win11DebloatOptionalFeatureResult, WIN11_DEBLOAT_OPTIONAL_FEATURE_APPLY_CONFIRMATION,
    WIN11_DEBLOAT_OPTIONAL_FEATURE_UNDO_CONFIRMATION,
};
use std::panic::{catch_unwind, AssertUnwindSafe};

pub(super) struct OptionalFeatureWorkflow {
    pub(super) running: bool,
    pub(super) feature_id: String,
    pub(super) enabling: bool,
    pub(super) confirmed: bool,
    pub(super) confirmation: String,
    pub(super) result: Option<Win11DebloatOptionalFeatureResult>,
}

impl Default for OptionalFeatureWorkflow {
    fn default() -> Self {
        Self {
            running: false,
            feature_id: "EnableWindowsSandbox".to_owned(),
            enabling: true,
            confirmed: false,
            confirmation: String::new(),
            result: None,
        }
    }
}

pub(super) fn render(
    panel: &mut Win11DebloatPanel,
    ui: &mut egui::Ui,
    other_operations_busy: bool,
    language: crate::language::Language,
) {
    let mut start_requested = false;
    let running = panel.optional_feature.running;
    let operation_available = !other_operations_busy && !panel.busy();
    let current_selection = (
        panel.optional_feature.feature_id.clone(),
        panel.optional_feature.enabling,
    );

    ui.separator();
    ui.heading(crate::language::text(language, "win11_optional_heading"));
    ui.colored_label(
        app_material::warning(),
        crate::language::text(language, "win11_optional_warning"),
    );
    ui.add_enabled_ui(!running, |ui| {
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_label(crate::language::text(
                language,
                "win11_optional_feature_label",
            ))
            .selected_text(feature_label(language, &panel.optional_feature.feature_id))
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut panel.optional_feature.feature_id,
                    "EnableWindowsSandbox".to_owned(),
                    crate::language::text(language, "win11_optional_feature_sandbox"),
                );
                ui.selectable_value(
                    &mut panel.optional_feature.feature_id,
                    "EnableWindowsSubsystemForLinux".to_owned(),
                    crate::language::text(language, "win11_optional_feature_wsl"),
                );
            });
            ui.radio_value(
                &mut panel.optional_feature.enabling,
                true,
                crate::language::text(language, "win11_optional_enable"),
            );
            ui.radio_value(
                &mut panel.optional_feature.enabling,
                false,
                crate::language::text(language, "win11_optional_disable"),
            );
        });
    });
    let selection_changed = current_selection
        != (
            panel.optional_feature.feature_id.clone(),
            panel.optional_feature.enabling,
        );
    if selection_changed {
        panel.optional_feature.confirmed = false;
        panel.optional_feature.confirmation.clear();
        panel.optional_feature.result = None;
    }

    if panel.optional_feature.enabling {
        let feature_selected = panel
            .profile
            .as_ref()
            .and_then(|profile| {
                profile
                    .feature_states
                    .get(&panel.optional_feature.feature_id)
            })
            .copied()
            .unwrap_or(false);
        if !feature_selected {
            ui.label(crate::language::text_with_values(
                language,
                "win11_optional_select_profile",
                &[(
                    "feature",
                    feature_label(language, &panel.optional_feature.feature_id).to_owned(),
                )],
            ));
        }
    }

    if running {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(crate::language::text(language, "win11_optional_running"));
        });
    } else {
        let expected_confirmation = if panel.optional_feature.enabling {
            WIN11_DEBLOAT_OPTIONAL_FEATURE_APPLY_CONFIRMATION
        } else {
            WIN11_DEBLOAT_OPTIONAL_FEATURE_UNDO_CONFIRMATION
        };
        ui.checkbox(
            &mut panel.optional_feature.confirmed,
            crate::language::text(language, "win11_optional_confirm"),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::language::text(
                language,
                "win11_optional_confirmation_phrase",
            ));
            ui.add(
                egui::TextEdit::singleline(&mut panel.optional_feature.confirmation)
                    .desired_width(330.0)
                    .hint_text(expected_confirmation),
            );
            let feature_selected = panel
                .profile
                .as_ref()
                .and_then(|profile| {
                    profile
                        .feature_states
                        .get(&panel.optional_feature.feature_id)
                })
                .copied()
                .unwrap_or(false);
            start_requested = ui
                .add_enabled(
                    operation_available
                        && panel.optional_feature.confirmed
                        && panel.optional_feature.confirmation == expected_confirmation
                        && (!panel.optional_feature.enabling || feature_selected),
                    egui::Button::new(if panel.optional_feature.enabling {
                        crate::language::text(language, "win11_optional_enable_button")
                    } else {
                        crate::language::text(language, "win11_optional_disable_button")
                    }),
                )
                .clicked();
        });
    }

    if let Some(result) = &panel.optional_feature.result {
        ui.label(crate::language::text_with_values(
            language,
            "win11_optional_result_summary",
            &[
                (
                    "feature",
                    feature_label(language, &result.feature_id).to_owned(),
                ),
                (
                    "action",
                    crate::language::text(
                        language,
                        if result.enabling {
                            "win11_optional_action_enable"
                        } else {
                            "win11_optional_action_disable"
                        },
                    )
                    .to_owned(),
                ),
                ("completed", result.steps.len().to_string()),
                ("expected", result.expected_steps.to_string()),
            ],
        ));
        egui::ScrollArea::vertical()
            .id_salt("win11_debloat_optional_feature_results")
            .max_height(180.0)
            .show(ui, |ui| {
                for step in &result.steps {
                    let color = if step.succeeded {
                        app_material::success()
                    } else if step.cancelled || step.timed_out {
                        app_material::warning()
                    } else {
                        app_material::error()
                    };
                    ui.colored_label(
                        color,
                        crate::language::text_with_values(
                            language,
                            "win11_optional_step_summary",
                            &[
                                ("feature", step.feature_name.clone()),
                                (
                                    "status",
                                    crate::language::text(
                                        language,
                                        if step.succeeded {
                                            "win11_optional_status_success"
                                        } else {
                                            "win11_optional_status_failed"
                                        },
                                    )
                                    .to_owned(),
                                ),
                                ("exit", format!("{:?}", step.exit_code)),
                                (
                                    "reboot",
                                    crate::language::text(
                                        language,
                                        if step.reboot_required {
                                            "win11_optional_yes"
                                        } else {
                                            "win11_optional_no"
                                        },
                                    )
                                    .to_owned(),
                                ),
                            ],
                        ),
                    );
                }
                if result.cancelled {
                    ui.colored_label(
                        app_material::warning(),
                        crate::language::text(language, "win11_optional_cancelled_warning"),
                    );
                } else if !result.succeeded() {
                    ui.colored_label(
                        app_material::warning(),
                        crate::language::text(language, "win11_optional_incomplete_warning"),
                    );
                }
                if result.steps.iter().any(|step| step.reboot_required) {
                    ui.colored_label(
                        app_material::warning(),
                        crate::language::text(language, "win11_optional_reboot_warning"),
                    );
                }
            });
    }

    if start_requested {
        start(panel, other_operations_busy, language);
    }
}

pub(super) fn feature_label(language: crate::language::Language, feature_id: &str) -> &str {
    crate::language::text(
        language,
        match feature_id {
            "EnableWindowsSandbox" => "win11_optional_feature_sandbox",
            "EnableWindowsSubsystemForLinux" => "win11_optional_feature_wsl",
            _ => return feature_id,
        },
    )
}

fn start(
    panel: &mut Win11DebloatPanel,
    other_operations_busy: bool,
    language: crate::language::Language,
) {
    if panel.optional_feature.running || panel.busy() || other_operations_busy {
        return;
    }
    let feature_id = panel.optional_feature.feature_id.clone();
    let enabling = panel.optional_feature.enabling;
    let feature_selected = panel
        .profile
        .as_ref()
        .and_then(|profile| profile.feature_states.get(&feature_id))
        .copied()
        .unwrap_or(false);
    if enabling && !feature_selected {
        panel.error = Some(crate::language::text_with_values(
            language,
            "win11_optional_select_profile",
            &[("feature", feature_label(language, &feature_id).to_owned())],
        ));
        return;
    }
    let expected_confirmation = if enabling {
        WIN11_DEBLOAT_OPTIONAL_FEATURE_APPLY_CONFIRMATION
    } else {
        WIN11_DEBLOAT_OPTIONAL_FEATURE_UNDO_CONFIRMATION
    };
    if !panel.optional_feature.confirmed
        || panel.optional_feature.confirmation != expected_confirmation
    {
        return;
    }

    let confirmation = panel.optional_feature.confirmation.clone();
    let sender = panel.sender.clone();
    thread::spawn(move || {
        let result = catch_unwind(AssertUnwindSafe(|| {
            app_integration::run_win11_debloat_optional_feature(
                &feature_id,
                enabling,
                true,
                &confirmation,
                &app_core::cancellation::CancellationToken::default(),
            )
            .map_err(|error| error.to_string())
        }))
        .unwrap_or_else(|_| {
            Err(crate::language::text(language, "win11_optional_worker_stopped").to_owned())
        });
        let _ = sender.send(WorkerMessage::OptionalFeature(result));
    });

    panel.optional_feature.running = true;
    panel.optional_feature.confirmed = false;
    panel.optional_feature.confirmation.clear();
    panel.optional_feature.result = None;
    panel.state_snapshot = None;
    panel.error = None;
    panel.notice = None;
}
