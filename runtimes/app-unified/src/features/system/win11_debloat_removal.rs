use super::*;
use app_core::win11_debloat::{
    selected_win11_debloat_app_ids_for_removal, Win11DebloatAppRemovalResult,
    Win11DebloatAppRemovalScope, Win11DebloatAppRemovalStatus,
    WIN11_DEBLOAT_APP_REMOVE_CONFIRMATION,
};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct AppRemoval {
    pub(super) running: bool,
    pub(super) confirmed: bool,
    pub(super) confirmation: String,
    pub(super) cancellation: Option<app_core::cancellation::CancellationToken>,
    pub(super) results: Option<Vec<Win11DebloatAppRemovalResult>>,
}

type SelectedApps = (Vec<String>, Vec<String>, Win11DebloatAppRemovalScope);

pub(super) fn render_controls(
    panel: &mut Win11DebloatPanel,
    ui: &mut egui::Ui,
    other_operations_busy: bool,
) {
    let selection = selected_apps(panel);
    let results = panel.app_removal.results.clone();
    let running = panel.app_removal.running;
    let scope = selection
        .as_ref()
        .map(|(_, _, scope)| *scope)
        .or_else(|| {
            panel
                .profile
                .as_ref()
                .map(|profile| profile.app_removal_scope)
        })
        .unwrap_or_default();
    let (appx_count, winget_count) = selection
        .as_ref()
        .map(|(appx, winget, _)| (appx.len(), winget.len()))
        .unwrap_or_default();
    let operation_available = !other_operations_busy && !panel.busy();
    let mut start_requested = false;
    let mut stop_requested = false;

    ui.separator();
    ui.heading("Remove selected applications");
    ui.label(format!(
        "{} AppX IDs · {} WinGet IDs selected for removal",
        appx_count, winget_count
    ));
    if scope == Win11DebloatAppRemovalScope::AllUsers {
        ui.colored_label(
            app_material::warning(),
            "All users + Windows image applies to AppX packages and provisioned packages for future users; administrator access is required. WinGet still invokes each package uninstaller for the current user.",
        );
    } else {
        ui.label("AppX and WinGet removal use the current user scope.");
    }
    ui.colored_label(
        app_material::error(),
        "Windows may close related apps. Application removal cannot be undone by a Win11 Debloat registry backup.",
    );

    if let Err(error) = &selection {
        ui.colored_label(app_material::error(), error);
    }

    if running {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Removing selected applications…");
        });
        ui.colored_label(
            app_material::warning(),
            "Stop requests skip later items when safe. A launched AppX operation or third-party WinGet uninstaller may not be interruptible.",
        );
        if ui.button("Stop remaining removal requests").clicked() {
            stop_requested = true;
        }
    } else {
        let confirmation_label = if scope == Win11DebloatAppRemovalScope::AllUsers {
            format!(
                "I confirm removing {appx_count} AppX IDs for all users and the Windows image, plus {winget_count} current-user WinGet IDs."
            )
        } else {
            format!(
                "I confirm removing {appx_count} current-user AppX IDs and {winget_count} current-user WinGet IDs."
            )
        };
        ui.checkbox(&mut panel.app_removal.confirmed, confirmation_label);
        ui.horizontal_wrapped(|ui| {
            ui.label("Confirmation phrase:");
            ui.add(
                egui::TextEdit::singleline(&mut panel.app_removal.confirmation)
                    .desired_width(270.0)
                    .hint_text(WIN11_DEBLOAT_APP_REMOVE_CONFIRMATION),
            );
            start_requested = ui
                .add_enabled(
                    selection
                        .as_ref()
                        .is_ok_and(|(appx, winget, _)| !appx.is_empty() || !winget.is_empty())
                        && panel.app_removal.confirmed
                        && panel.app_removal.confirmation == WIN11_DEBLOAT_APP_REMOVE_CONFIRMATION
                        && operation_available,
                    egui::Button::new("Remove selected applications"),
                )
                .clicked();
        });
    }

    if let Some(results) = results {
        ui.label(format!(
            "Removal results · {} application IDs",
            results.len()
        ));
        egui::ScrollArea::vertical()
            .id_salt("win11_debloat_app_removal_results")
            .max_height(240.0)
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
        if let Some(cancellation) = &panel.app_removal.cancellation {
            cancellation.cancel();
        }
        panel.notice = Some(
            "Stop requested; an already-started package operation may still finish.".to_owned(),
        );
    }
    if start_requested {
        match selection {
            Ok((appx_ids, winget_ids, scope)) => {
                start(panel, appx_ids, winget_ids, scope, other_operations_busy);
            }
            Err(error) => panel.error = Some(error),
        }
    }
}

fn selected_apps(panel: &Win11DebloatPanel) -> Result<SelectedApps, String> {
    let resources = panel
        .resources
        .as_ref()
        .ok_or_else(|| "Load the Win11 Debloat catalog before removing applications.".to_owned())?;
    let profile = panel
        .profile
        .as_ref()
        .ok_or_else(|| "Load a Win11 Debloat profile before removing applications.".to_owned())?;
    let selected = selected_win11_debloat_app_ids_for_removal(profile, &resources.apps)
        .map_err(|error| error.to_string())?;
    let mut appx = BTreeSet::new();
    let mut winget = BTreeSet::new();
    let mut unsupported = BTreeSet::new();
    for app in &resources.apps.apps {
        for app_id in app
            .app_ids
            .iter()
            .filter(|app_id| selected.contains(*app_id))
        {
            match app.removal_method.as_str() {
                "Appx" => {
                    appx.insert(app_id.clone());
                }
                "WinGet" => {
                    winget.insert(app_id.clone());
                }
                _ => {
                    unsupported.insert(app_id.clone());
                }
            }
        }
    }
    if !unsupported.is_empty() {
        return Err(format!(
            "Selected application IDs do not have a supported removal method: {}",
            unsupported.into_iter().collect::<Vec<_>>().join(", ")
        ));
    }
    Ok((
        appx.into_iter().collect(),
        winget.into_iter().collect(),
        profile.app_removal_scope,
    ))
}

fn start(
    panel: &mut Win11DebloatPanel,
    appx_ids: Vec<String>,
    winget_ids: Vec<String>,
    scope: Win11DebloatAppRemovalScope,
    other_operations_busy: bool,
) {
    if panel.app_removal.running || panel.busy() || other_operations_busy {
        return;
    }
    if !panel.app_removal.confirmed
        || panel.app_removal.confirmation != WIN11_DEBLOAT_APP_REMOVE_CONFIRMATION
    {
        return;
    }
    if appx_ids.is_empty() && winget_ids.is_empty() {
        panel.error = Some("No selected AppX or WinGet applications are removable.".to_owned());
        return;
    }

    let confirmed = panel.app_removal.confirmed;
    let confirmation = panel.app_removal.confirmation.clone();
    let cancellation = app_core::cancellation::CancellationToken::default();
    let worker_cancellation = cancellation.clone();
    let sender = panel.sender.clone();
    thread::spawn(move || {
        let mut results = Vec::new();
        if !appx_ids.is_empty() {
            match app_platform_windows::remove_selected_win11_debloat_appx_apps_for_scope(
                &appx_ids,
                scope,
                confirmed,
                &confirmation,
                &worker_cancellation,
            ) {
                Ok(app_results) => results.extend(app_results),
                Err(error) => results.extend(
                    appx_ids
                        .iter()
                        .map(|app_id| failure_result(app_id, &error, &worker_cancellation)),
                ),
            }
        }
        if !winget_ids.is_empty() {
            match app_integration::remove_selected_win11_debloat_winget_apps(
                &winget_ids,
                confirmed,
                &confirmation,
                &worker_cancellation,
            ) {
                Ok(app_results) => results.extend(app_results),
                Err(error) => results.extend(
                    winget_ids
                        .iter()
                        .map(|app_id| failure_result(app_id, &error, &worker_cancellation)),
                ),
            }
        }
        let _ = sender.send(WorkerMessage::AppsRemoved(results));
    });

    panel.app_removal.running = true;
    panel.app_removal.cancellation = Some(cancellation);
    panel.app_removal.confirmed = false;
    panel.app_removal.confirmation.clear();
    panel.app_removal.results = None;
    panel.invalidate_edge_removal();
    panel.preview = None;
    panel.state_snapshot = None;
    panel.error = None;
    panel.notice = None;
}

fn failure_result(
    app_id: &str,
    error: &str,
    cancellation: &app_core::cancellation::CancellationToken,
) -> Win11DebloatAppRemovalResult {
    let cancelled = cancellation.is_cancelled();
    Win11DebloatAppRemovalResult {
        app_id: app_id.to_owned(),
        removed_packages: 0,
        status: if cancelled {
            Win11DebloatAppRemovalStatus::Cancelled
        } else {
            Win11DebloatAppRemovalStatus::Failed
        },
        message: if cancelled {
            "Stop requested; this application was not started.".to_owned()
        } else {
            error.to_owned()
        },
    }
}
