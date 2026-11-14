use super::*;
use std::panic::{catch_unwind, AssertUnwindSafe};

#[derive(Default)]
pub(super) struct InstalledAppsFilter {
    pub(super) initialized: bool,
    pub(super) enabled: bool,
    pub(super) running: bool,
    pub(super) indices: Option<BTreeSet<usize>>,
    pub(super) warning: Option<String>,
    pub(super) error: Option<String>,
}

pub(super) fn render_filter(
    panel: &mut Win11DebloatPanel,
    ui: &mut egui::Ui,
    language: crate::language::Language,
) {
    if panel.resources.is_none() {
        return;
    }

    let mut refresh_requested = false;
    if !panel.installed_apps.initialized {
        panel.installed_apps.initialized = true;
        panel.installed_apps.enabled = true;
        refresh_requested = true;
    }

    ui.horizontal_wrapped(|ui| {
        let mut enabled = panel.installed_apps.enabled;
        if ui
            .checkbox(
                &mut enabled,
                crate::language::text(language, "win11_inventory_current_user_only"),
            )
            .changed()
        {
            panel.installed_apps.enabled = enabled;
            panel.installed_apps.error = None;
            if enabled {
                refresh_requested = true;
            }
        }
        if ui
            .add_enabled(
                !panel.installed_apps.running,
                egui::Button::new(if panel.installed_apps.running {
                    crate::language::text(language, "win11_inventory_refreshing")
                } else {
                    crate::language::text(language, "win11_inventory_refresh")
                }),
            )
            .clicked()
        {
            refresh_requested = true;
        }
    });
    ui.label(crate::language::text(
        language,
        "win11_inventory_scope_notice",
    ));
    if panel.installed_apps.running {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(crate::language::text(language, "win11_inventory_checking"));
        });
        if panel.installed_apps.enabled && panel.installed_apps.indices.is_none() {
            ui.label(crate::language::text(
                language,
                "win11_inventory_full_catalog_pending",
            ));
        }
    }
    if panel.installed_apps.enabled {
        if panel.installed_apps.warning.is_some() {
            ui.colored_label(
                app_material::warning(),
                crate::language::text(language, "win11_inventory_winget_unavailable"),
            );
        }
    }
    if let Some(error) = &panel.installed_apps.error {
        ui.colored_label(app_material::error(), error);
    }
    if panel.installed_apps.enabled
        && !panel.installed_apps.running
        && panel
            .installed_apps
            .indices
            .as_ref()
            .is_some_and(BTreeSet::is_empty)
    {
        ui.label(crate::language::text(language, "win11_inventory_empty"));
    }

    if refresh_requested {
        start_refresh(panel, ui.ctx(), language);
    }
}

fn start_refresh(
    panel: &mut Win11DebloatPanel,
    context: &egui::Context,
    language: crate::language::Language,
) {
    if panel.installed_apps.running {
        return;
    }
    let Some(apps) = panel
        .resources
        .as_ref()
        .map(|resources| resources.apps.clone())
    else {
        panel.installed_apps.enabled = false;
        panel.installed_apps.error =
            Some(crate::language::text(language, "win11_inventory_load_first").to_owned());
        return;
    };

    panel.installed_apps.running = true;
    panel.installed_apps.indices = None;
    panel.installed_apps.warning = None;
    panel.installed_apps.error = None;
    let sender = panel.sender.clone();
    let context = context.clone();
    thread::spawn(move || {
        let result = catch_unwind(AssertUnwindSafe(|| {
            let appx_names = app_platform_windows::list_current_user_win11_debloat_appx_names()?;
            let (winget_ids, winget_unavailable) =
                match app_integration::list_installed_win11_debloat_winget_ids(
                    &app_core::cancellation::CancellationToken::default(),
                )? {
                    Some(ids) => (ids, None),
                    None => (
                        BTreeSet::new(),
                        Some("WinGet is unavailable; installed-app filtering only includes the current-user AppX inventory.".to_owned()),
                    ),
                };
            Ok((
                app_core::win11_debloat::installed_win11_debloat_app_indices(
                    &apps,
                    &appx_names,
                    &winget_ids,
                ),
                winget_unavailable,
            ))
        }))
        .unwrap_or_else(|_| {
            Err("The installed-app inventory worker exited unexpectedly.".to_owned())
        });
        let _ = sender.send(WorkerMessage::InstalledApps(result));
        context.request_repaint();
    });
}
