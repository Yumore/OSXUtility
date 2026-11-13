use super::*;
use app_core::win11_debloat::{
    Win11DebloatAppRemovalResult, Win11DebloatAppRemovalStatus,
    WIN11_DEBLOAT_WIDGETS_REMOVE_CONFIRMATION,
};
use std::panic::{catch_unwind, AssertUnwindSafe};

#[derive(Default)]
pub(super) struct WidgetsRemoval {
    pub(super) running: bool,
    pub(super) confirmed: bool,
    pub(super) confirmation: String,
    pub(super) cancellation: Option<app_core::cancellation::CancellationToken>,
    pub(super) results: Option<Vec<Win11DebloatAppRemovalResult>>,
}

pub(super) fn render(
    panel: &mut Win11DebloatPanel,
    ui: &mut egui::Ui,
    other_operations_busy: bool,
) {
    let enabled = panel
        .profile
        .as_ref()
        .and_then(|profile| profile.feature_states.get("DisableWidgets"))
        .copied()
        .unwrap_or(false);
    let results = panel.widgets_removal.results.clone();
    let running = panel.widgets_removal.running;
    let operation_available = !other_operations_busy && !panel.busy();
    let mut start_requested = false;
    let mut stop_requested = false;

    ui.separator();
    ui.heading("Widgets components");
    if enabled {
        ui.colored_label(
            app_material::warning(),
            format!(
                "DisableWidgets removes these current-user AppX packages as a separate action: {}. Registry Apply does not remove them, and registry backups cannot restore removed packages.",
                app_core::win11_debloat::WIN11_DEBLOAT_WIDGET_APP_IDS.join(", ")
            ),
        );
    } else {
        ui.label(
            "Select DisableWidgets in the profile before removing its current-user AppX packages.",
        );
    }

    if running {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Removing current-user Widgets packages…");
        });
        ui.colored_label(
            app_material::warning(),
            "Stop skips later package requests where possible; an AppX operation already started by Windows may still finish.",
        );
        if ui.button("Stop remaining Widgets requests").clicked() {
            stop_requested = true;
        }
    } else if enabled {
        ui.checkbox(
            &mut panel.widgets_removal.confirmed,
            "I confirm removing the current user's Widgets Experience, Web Experience Pack, and Widgets Platform Runtime.",
        );
        ui.horizontal_wrapped(|ui| {
            ui.label("Widgets confirmation phrase:");
            ui.add(
                egui::TextEdit::singleline(&mut panel.widgets_removal.confirmation)
                    .desired_width(310.0)
                    .hint_text(WIN11_DEBLOAT_WIDGETS_REMOVE_CONFIRMATION),
            );
            start_requested = ui
                .add_enabled(
                    panel.widgets_removal.confirmed
                        && panel.widgets_removal.confirmation
                            == WIN11_DEBLOAT_WIDGETS_REMOVE_CONFIRMATION
                        && operation_available,
                    egui::Button::new("Remove current-user Widgets components"),
                )
                .clicked();
        });
    }

    if let Some(results) = results {
        let removed = results
            .iter()
            .filter(|result| result.status == Win11DebloatAppRemovalStatus::Removed)
            .count();
        let absent = results
            .iter()
            .filter(|result| result.status == Win11DebloatAppRemovalStatus::AlreadyAbsent)
            .count();
        let failed = results
            .iter()
            .filter(|result| result.status == Win11DebloatAppRemovalStatus::Failed)
            .count();
        let cancelled = results
            .iter()
            .filter(|result| result.status == Win11DebloatAppRemovalStatus::Cancelled)
            .count();
        ui.label(format!(
            "Widgets removal results · {removed} removed · {absent} already absent · {failed} failed · {cancelled} cancelled or skipped"
        ));
        egui::ScrollArea::vertical()
            .id_salt("win11_debloat_widgets_removal_results")
            .max_height(180.0)
            .show(ui, |ui| {
                for result in &results {
                    let color = match result.status {
                        Win11DebloatAppRemovalStatus::Removed => app_material::success(),
                        Win11DebloatAppRemovalStatus::AlreadyAbsent
                        | Win11DebloatAppRemovalStatus::Cancelled => app_material::warning(),
                        Win11DebloatAppRemovalStatus::Failed => app_material::error(),
                    };
                    ui.colored_label(
                        color,
                        format!(
                            "{} · {} · {} packages · {}",
                            result.app_id,
                            result.status.as_str(),
                            result.removed_packages,
                            result.message
                        ),
                    );
                }
            });
    }

    if stop_requested {
        if let Some(cancellation) = &panel.widgets_removal.cancellation {
            cancellation.cancel();
        }
        panel.notice = Some(
            "Stop requested; an AppX package operation already started by Windows may still finish."
                .to_owned(),
        );
    }
    if start_requested {
        start(panel, other_operations_busy);
    }
}

fn start(panel: &mut Win11DebloatPanel, other_operations_busy: bool) {
    if panel.widgets_removal.running || panel.busy() || other_operations_busy {
        return;
    }
    let enabled = panel
        .profile
        .as_ref()
        .and_then(|profile| profile.feature_states.get("DisableWidgets"))
        .copied()
        .unwrap_or(false);
    if !enabled {
        panel.error = Some(
            "Select DisableWidgets in the profile before removing Widgets packages.".to_owned(),
        );
        return;
    }
    if !panel.widgets_removal.confirmed
        || panel.widgets_removal.confirmation != WIN11_DEBLOAT_WIDGETS_REMOVE_CONFIRMATION
    {
        return;
    }

    let confirmed = panel.widgets_removal.confirmed;
    let confirmation = panel.widgets_removal.confirmation.clone();
    let cancellation = app_core::cancellation::CancellationToken::default();
    let worker_cancellation = cancellation.clone();
    let sender = panel.sender.clone();
    thread::spawn(move || {
        let result = catch_unwind(AssertUnwindSafe(|| {
            app_platform_windows::remove_selected_win11_debloat_widgets(
                confirmed,
                &confirmation,
                &worker_cancellation,
            )
        }))
        .unwrap_or_else(|_| Err("The Widgets removal worker exited unexpectedly.".to_owned()));
        let _ = sender.send(WorkerMessage::WidgetsRemoved(result));
    });

    panel.widgets_removal.running = true;
    panel.widgets_removal.cancellation = Some(cancellation);
    panel.widgets_removal.confirmed = false;
    panel.widgets_removal.confirmation.clear();
    panel.widgets_removal.results = None;
    panel.preview = None;
    panel.state_snapshot = None;
    panel.error = None;
    panel.notice = None;
}
