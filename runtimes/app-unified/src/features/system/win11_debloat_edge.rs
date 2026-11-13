use super::*;
use app_core::win11_debloat::{
    win11_debloat_edge_force_remove_pending, Win11DebloatAppRemovalStatus,
    WIN11_DEBLOAT_EDGE_APP_IDS,
};
use std::panic::{catch_unwind, AssertUnwindSafe};

#[derive(Default)]
pub(super) struct EdgeRemoval {
    pub(super) running: bool,
    pub(super) confirmed: bool,
    pub(super) confirmation: String,
    pub(super) result: Option<String>,
}

pub(super) fn render(
    panel: &mut Win11DebloatPanel,
    ui: &mut egui::Ui,
    other_operations_busy: bool,
) {
    let pending = edge_removal_pending(panel);
    let feature_selected = panel
        .profile
        .as_ref()
        .and_then(|profile| profile.feature_states.get("ForceRemoveEdge"))
        .copied()
        .unwrap_or(false);
    if !pending && !feature_selected {
        return;
    }

    let running = panel.edge_removal.running;
    let operation_available = !other_operations_busy && !panel.busy();
    let mut start_requested = false;
    ui.separator();
    ui.heading("Force remove Microsoft Edge");
    ui.colored_label(
        app_material::error(),
        "This removes system-level Edge and may affect Windows features and apps that depend on Edge WebView. The Windows provider must create a system restore point successfully before it starts. Registry backups cannot undo this operation; restart Windows after completion.",
    );
    if pending {
        ui.label("WinGet removal was verified as unsuccessful; the provider will now run its fixed Edge uninstaller flow.");
    } else {
        ui.label("ForceRemoveEdge is selected in the profile. Use this only after reviewing the system-level impact and preparing a recovery plan.");
    }
    if running {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Creating a system restore point and removing Microsoft Edge…");
        });
    } else {
        ui.checkbox(
            &mut panel.edge_removal.confirmed,
            "I confirm permanently removing system-level Microsoft Edge and accept the possible Windows and application impact.",
        );
        ui.horizontal_wrapped(|ui| {
            ui.label("Edge confirmation phrase:");
            ui.add(
                egui::TextEdit::singleline(&mut panel.edge_removal.confirmation)
                    .desired_width(330.0)
                    .hint_text(app_platform_windows::WIN11_DEBLOAT_EDGE_REMOVE_CONFIRMATION),
            );
            start_requested = ui
                .add_enabled(
                    operation_available
                        && panel.edge_removal.confirmed
                        && panel.edge_removal.confirmation
                            == app_platform_windows::WIN11_DEBLOAT_EDGE_REMOVE_CONFIRMATION,
                    egui::Button::new("Force remove Microsoft Edge"),
                )
                .clicked();
        });
    }
    if let Some(result) = &panel.edge_removal.result {
        ui.colored_label(app_material::warning(), result);
    }
    if start_requested {
        start(panel, other_operations_busy);
    }
}

pub(super) fn edge_removal_pending(panel: &Win11DebloatPanel) -> bool {
    panel
        .app_removal
        .results
        .as_ref()
        .is_some_and(|results| win11_debloat_edge_force_remove_pending(results))
}

fn start(panel: &mut Win11DebloatPanel, other_operations_busy: bool) {
    if panel.edge_removal.running || panel.busy() || other_operations_busy {
        return;
    }
    let feature_selected = panel
        .profile
        .as_ref()
        .and_then(|profile| profile.feature_states.get("ForceRemoveEdge"))
        .copied()
        .unwrap_or(false);
    if !feature_selected && !edge_removal_pending(panel) {
        panel.error = Some(
            "ForceRemoveEdge must be selected or a failed Edge WinGet removal must be verified before force removal.".to_owned(),
        );
        return;
    }
    if !panel.edge_removal.confirmed
        || panel.edge_removal.confirmation
            != app_platform_windows::WIN11_DEBLOAT_EDGE_REMOVE_CONFIRMATION
    {
        return;
    }

    let confirmation = panel.edge_removal.confirmation.clone();
    let sender = panel.sender.clone();
    thread::spawn(move || {
        let result = catch_unwind(AssertUnwindSafe(|| {
            app_platform_windows::force_remove_microsoft_edge(true, &confirmation)
                .map_err(|error| error.to_string())
        }))
        .unwrap_or_else(|_| {
            Err("The Microsoft Edge removal worker exited unexpectedly.".to_owned())
        });
        let _ = sender.send(WorkerMessage::EdgeRemoved(result));
    });

    panel.edge_removal.running = true;
    panel.edge_removal.confirmed = false;
    panel.edge_removal.confirmation.clear();
    panel.edge_removal.result = None;
    panel.preview = None;
    panel.state_snapshot = None;
    panel.error = None;
    panel.notice = None;
}

pub(super) fn apply_force_removal_to_pending_results(panel: &mut Win11DebloatPanel) {
    let Some(results) = panel.app_removal.results.as_mut() else {
        return;
    };
    for result in results.iter_mut().filter(|result| {
        WIN11_DEBLOAT_EDGE_APP_IDS
            .iter()
            .any(|app_id| result.app_id.eq_ignore_ascii_case(app_id))
            && win11_debloat_edge_force_remove_pending(std::slice::from_ref(*result))
    }) {
        result.status = Win11DebloatAppRemovalStatus::Removed;
        result.removed_packages = 1;
        result.message =
            "WinGet removal failed; the user confirmed the separate Edge force-removal flow."
                .to_owned();
    }
}
