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
    language: crate::language::Language,
) {
    let selection = selected_apps(panel, language);
    let results = panel.app_removal.results.clone();
    let running = panel.app_removal.running;
    let scope = selection
        .as_ref()
        .ok()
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
    ui.heading(crate::language::text(language, "win11_remove_heading"));
    ui.label(crate::language::text_with_values(
        language,
        "win11_remove_selection_count",
        &[
            ("appx", appx_count.to_string()),
            ("winget", winget_count.to_string()),
        ],
    ));
    if scope == Win11DebloatAppRemovalScope::AllUsers {
        ui.colored_label(
            app_material::warning(),
            crate::language::text(language, "win11_remove_scope_all_warning"),
        );
    } else {
        ui.label(crate::language::text(
            language,
            "win11_remove_scope_current",
        ));
    }
    ui.colored_label(
        app_material::error(),
        crate::language::text(language, "win11_remove_irreversible_warning"),
    );

    if let Err(error) = &selection {
        ui.colored_label(app_material::error(), error);
    }

    if running {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(crate::language::text(language, "win11_remove_running"));
        });
        ui.colored_label(
            app_material::warning(),
            crate::language::text(language, "win11_remove_stop_warning"),
        );
        if ui
            .button(crate::language::text(language, "win11_remove_stop_button"))
            .clicked()
        {
            stop_requested = true;
        }
    } else {
        let confirmation_label = if scope == Win11DebloatAppRemovalScope::AllUsers {
            crate::language::text_with_values(
                language,
                "win11_remove_confirm_all",
                &[
                    ("appx", appx_count.to_string()),
                    ("winget", winget_count.to_string()),
                ],
            )
        } else {
            crate::language::text_with_values(
                language,
                "win11_remove_confirm_current",
                &[
                    ("appx", appx_count.to_string()),
                    ("winget", winget_count.to_string()),
                ],
            )
        };
        ui.checkbox(&mut panel.app_removal.confirmed, confirmation_label);
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::language::text(
                language,
                "win11_remove_confirmation_phrase",
            ));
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
                    egui::Button::new(crate::language::text(language, "win11_remove_button")),
                )
                .clicked();
        });
    }

    if let Some(results) = results {
        ui.label(crate::language::text_with_values(
            language,
            "win11_remove_results_title",
            &[("count", results.len().to_string())],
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
                    let status = match result.status {
                        Win11DebloatAppRemovalStatus::Removed => {
                            crate::language::text(language, "win11_remove_status_removed")
                        }
                        Win11DebloatAppRemovalStatus::AlreadyAbsent => {
                            crate::language::text(language, "win11_remove_status_absent")
                        }
                        Win11DebloatAppRemovalStatus::Failed => {
                            crate::language::text(language, "win11_remove_status_failed")
                        }
                        Win11DebloatAppRemovalStatus::Cancelled => {
                            crate::language::text(language, "win11_remove_status_cancelled")
                        }
                    };
                    let package_count = crate::language::text_with_values(
                        language,
                        "win11_remove_package_count",
                        &[("count", result.removed_packages.to_string())],
                    );
                    ui.colored_label(
                        color,
                        format!(
                            "{} · {} · {} · {}",
                            result.app_id, status, package_count, result.message
                        ),
                    );
                }
            });
    }

    if stop_requested {
        if let Some(cancellation) = &panel.app_removal.cancellation {
            cancellation.cancel();
        }
        panel.notice =
            Some(crate::language::text(language, "win11_remove_stop_requested").to_owned());
    }
    if start_requested {
        match selection {
            Ok((appx_ids, winget_ids, scope)) => {
                start(
                    panel,
                    appx_ids,
                    winget_ids,
                    scope,
                    other_operations_busy,
                    language,
                );
            }
            Err(error) => panel.error = Some(error),
        }
    }
}

fn selected_apps(
    panel: &Win11DebloatPanel,
    language: crate::language::Language,
) -> Result<SelectedApps, String> {
    let resources = panel
        .resources
        .as_ref()
        .ok_or_else(|| crate::language::text(language, "win11_remove_load_catalog").to_owned())?;
    let profile = panel
        .profile
        .as_ref()
        .ok_or_else(|| crate::language::text(language, "win11_remove_load_profile").to_owned())?;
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
        return Err(crate::language::text_with_values(
            language,
            "win11_remove_unsupported_methods",
            &[(
                "ids",
                unsupported.into_iter().collect::<Vec<_>>().join(", "),
            )],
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
    language: crate::language::Language,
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
        panel.error =
            Some(crate::language::text(language, "win11_remove_none_removable").to_owned());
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
                Err(error) => {
                    results.extend(appx_ids.iter().map(|app_id| {
                        failure_result(app_id, &error, &worker_cancellation, language)
                    }))
                }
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
                Err(error) => {
                    results.extend(winget_ids.iter().map(|app_id| {
                        failure_result(app_id, &error, &worker_cancellation, language)
                    }))
                }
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
    language: crate::language::Language,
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
            crate::language::text(language, "win11_remove_cancelled_item").to_owned()
        } else {
            error.to_owned()
        },
    }
}
