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
    language: crate::language::Language,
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
    ui.heading(crate::language::text(language, "win11_edge_heading"));
    ui.colored_label(
        app_material::error(),
        crate::language::text(language, "win11_edge_impact_warning"),
    );
    if pending {
        ui.label(crate::language::text(language, "win11_edge_pending_notice"));
    } else {
        ui.label(crate::language::text(language, "win11_edge_profile_notice"));
    }
    if running {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(crate::language::text(language, "win11_edge_running"));
        });
    } else {
        ui.checkbox(
            &mut panel.edge_removal.confirmed,
            crate::language::text(language, "win11_edge_confirm"),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::language::text(
                language,
                "win11_edge_confirmation_phrase",
            ));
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
                    egui::Button::new(crate::language::text(language, "win11_edge_button")),
                )
                .clicked();
        });
    }
    if let Some(result) = &panel.edge_removal.result {
        ui.colored_label(app_material::warning(), result);
    }
    if start_requested {
        start(panel, other_operations_busy, language);
    }
}

pub(super) fn edge_removal_pending(panel: &Win11DebloatPanel) -> bool {
    panel
        .app_removal
        .results
        .as_ref()
        .is_some_and(|results| win11_debloat_edge_force_remove_pending(results))
}

fn start(
    panel: &mut Win11DebloatPanel,
    other_operations_busy: bool,
    language: crate::language::Language,
) {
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
        panel.error =
            Some(crate::language::text(language, "win11_edge_missing_prerequisite").to_owned());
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
        let worker_failed = crate::language::text(language, "win11_edge_worker_failed").to_owned();
        let result = catch_unwind(AssertUnwindSafe(|| {
            app_platform_windows::force_remove_microsoft_edge(true, &confirmation)
                .map_err(|error| error.to_string())
        }))
        .unwrap_or_else(|_| Err(worker_failed));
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

pub(super) fn apply_force_removal_to_pending_results(
    panel: &mut Win11DebloatPanel,
    language: crate::language::Language,
) {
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
            crate::language::text(language, "win11_edge_pending_result_message").to_owned();
    }
}
