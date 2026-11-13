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

pub(super) fn render_filter(panel: &mut Win11DebloatPanel, ui: &mut egui::Ui) {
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
                "Only show apps installed for the current user",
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
                    "Refreshing inventory…"
                } else {
                    "Refresh installed-app inventory"
                }),
            )
            .clicked()
        {
            refresh_requested = true;
        }
    });
    ui.label("The inventory is always queried for the current user, even when AppX removal is set to All users.");
    if panel.installed_apps.running {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Checking current-user AppX and WinGet inventory…");
        });
        if panel.installed_apps.enabled && panel.installed_apps.indices.is_none() {
            ui.label("The full catalog stays visible until the inventory query completes.");
        }
    }
    if panel.installed_apps.enabled {
        if let Some(warning) = &panel.installed_apps.warning {
            ui.colored_label(app_material::warning(), warning);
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
        ui.label("No catalog apps were found in the checked current-user inventory.");
    }

    if refresh_requested {
        start_refresh(panel, ui.ctx());
    }
}

fn start_refresh(panel: &mut Win11DebloatPanel, context: &egui::Context) {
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
            Some("Load the Win11 Debloat catalog before querying installed apps.".to_owned());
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
            let (winget_ids, warning) = match app_integration::list_installed_win11_debloat_winget_ids(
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
                warning,
            ))
        }))
        .unwrap_or_else(|_| Err("The installed-app inventory worker exited unexpectedly.".to_owned()));
        let _ = sender.send(WorkerMessage::InstalledApps(result));
        context.request_repaint();
    });
}
