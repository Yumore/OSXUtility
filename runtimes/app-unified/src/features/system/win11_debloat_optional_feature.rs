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
) {
    let mut start_requested = false;
    let running = panel.optional_feature.running;
    let operation_available = !other_operations_busy && !panel.busy();
    let current_selection = (
        panel.optional_feature.feature_id.clone(),
        panel.optional_feature.enabling,
    );

    ui.separator();
    ui.heading("Windows optional features");
    ui.colored_label(
        app_material::warning(),
        "DISM changes require administrator access, can take a long time, and never restart Windows automatically. WSL disable runs the subsystem and VirtualMachinePlatform steps in sequence; a successful earlier step is not automatically rolled back if a later step fails.",
    );
    ui.add_enabled_ui(!running, |ui| {
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_label("Optional feature")
                .selected_text(match panel.optional_feature.feature_id.as_str() {
                    "EnableWindowsSubsystemForLinux" => "Windows Subsystem for Linux (WSL)",
                    _ => "Windows Sandbox",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut panel.optional_feature.feature_id,
                        "EnableWindowsSandbox".to_owned(),
                        "Windows Sandbox",
                    );
                    ui.selectable_value(
                        &mut panel.optional_feature.feature_id,
                        "EnableWindowsSubsystemForLinux".to_owned(),
                        "Windows Subsystem for Linux (WSL)",
                    );
                });
            ui.radio_value(
                &mut panel.optional_feature.enabling,
                true,
                "Enable selected feature",
            );
            ui.radio_value(
                &mut panel.optional_feature.enabling,
                false,
                "Disable selected feature",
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
            ui.label(format!(
                "Select {} in the profile before enabling it through DISM.",
                panel.optional_feature.feature_id
            ));
        }
    }

    if running {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("DISM is changing the selected Windows optional feature…");
        });
    } else {
        let expected_confirmation = if panel.optional_feature.enabling {
            WIN11_DEBLOAT_OPTIONAL_FEATURE_APPLY_CONFIRMATION
        } else {
            WIN11_DEBLOAT_OPTIONAL_FEATURE_UNDO_CONFIRMATION
        };
        ui.checkbox(
            &mut panel.optional_feature.confirmed,
            "I confirm the selected Windows optional feature change. Completed DISM steps are not automatically reversed if a later step fails.",
        );
        ui.horizontal_wrapped(|ui| {
            ui.label("Confirmation phrase:");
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
                        "Enable Windows optional feature"
                    } else {
                        "Disable Windows optional feature"
                    }),
                )
                .clicked();
        });
    }

    if let Some(result) = &panel.optional_feature.result {
        ui.label(format!(
            "{} · {} · {}/{} DISM steps completed",
            result.feature_id,
            if result.enabling { "Enable" } else { "Disable" },
            result.steps.len(),
            result.expected_steps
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
                        format!(
                            "{} · {} · exit {:?} · reboot required: {}",
                            step.feature_name,
                            if step.succeeded { "success" } else { "failed" },
                            step.exit_code,
                            step.reboot_required
                        ),
                    );
                }
                if result.cancelled {
                    ui.colored_label(
                        app_material::warning(),
                        "The operation stopped before all steps completed; completed steps were not rolled back.",
                    );
                } else if !result.succeeded() {
                    ui.colored_label(
                        app_material::warning(),
                        "The operation did not complete every step; completed steps were not rolled back.",
                    );
                }
                if result.steps.iter().any(|step| step.reboot_required) {
                    ui.colored_label(
                        app_material::warning(),
                        "Restart Windows to complete this change. The app will not restart it automatically.",
                    );
                }
            });
    }

    if start_requested {
        start(panel, other_operations_busy);
    }
}

fn start(panel: &mut Win11DebloatPanel, other_operations_busy: bool) {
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
        panel.error = Some(format!(
            "Select {feature_id} in the profile before enabling it through DISM."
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
            Err("The Windows optional-feature worker exited unexpectedly.".to_owned())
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
