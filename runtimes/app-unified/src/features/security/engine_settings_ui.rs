use crate::engine_preferences::{EnginePreferences, ScanEngine};
use crate::{UnifiedApp, material_card};
use app_core::combined_scan::CombinedScanReadiness;
#[cfg(windows)]
use app_core::combined_scan::CombinedScanner;
#[cfg(windows)]
use app_core::kudu_config::KuduSettingsProvider;
#[cfg(windows)]
use app_core::kudu_software_updater::KuduSoftwareUpdaterProvider;
use app_core::kudu_software_updater::{SoftwarePackageManager, WINDOWS_SOFTWARE_MANAGERS};
use eframe::egui;
#[cfg(windows)]
use std::sync::Arc;
#[cfg(windows)]
use std::sync::mpsc;
use std::sync::mpsc::{Receiver, TryRecvError};

struct ReadinessSnapshot {
    scan: Vec<(ScanEngine, Result<CombinedScanReadiness, String>)>,
    software: Result<Vec<app_core::kudu_software_updater::SoftwarePackageManagerStatus>, String>,
}

pub struct Operations {
    preferences: EnginePreferences,
    previous_preferences: Option<EnginePreferences>,
    error: Option<String>,
    readiness: Option<ReadinessSnapshot>,
    readiness_error: Option<String>,
    pending_save: Option<Receiver<Result<(), String>>>,
    pending_readiness: Option<Receiver<Result<ReadinessSnapshot, String>>>,
    #[cfg(windows)]
    settings: Arc<dyn KuduSettingsProvider>,
    #[cfg(windows)]
    scanner: app_integration::WindowsDefinitionUpdater,
    #[cfg(windows)]
    software_updater: app_platform_windows::WindowsKuduSoftwareUpdater,
}

impl Default for Operations {
    fn default() -> Self {
        #[cfg(windows)]
        let settings: Arc<dyn KuduSettingsProvider> =
            Arc::new(app_platform_windows::WindowsKuduSettingsStore);
        #[cfg(windows)]
        let (preferences, error) = match EnginePreferences::load(settings.as_ref()) {
            Ok(preferences) => (preferences, None),
            Err(error) => (EnginePreferences::default(), Some(error)),
        };
        #[cfg(not(windows))]
        let (preferences, error) = (EnginePreferences::default(), None);

        Self {
            preferences,
            previous_preferences: None,
            error,
            readiness: None,
            readiness_error: None,
            pending_save: None,
            pending_readiness: None,
            #[cfg(windows)]
            settings,
            #[cfg(windows)]
            scanner: app_integration::WindowsDefinitionUpdater::default(),
            #[cfg(windows)]
            software_updater: app_platform_windows::WindowsKuduSoftwareUpdater::default(),
        }
    }
}

impl Operations {
    pub(super) fn scan_default(&self) -> Option<ScanEngine> {
        self.preferences.scan_default
    }

    pub(super) fn software_order(&self) -> Vec<SoftwarePackageManager> {
        self.preferences.software_order(&WINDOWS_SOFTWARE_MANAGERS)
    }

    pub(super) fn software_default(&self) -> Option<SoftwarePackageManager> {
        self.preferences.software_default
    }

    pub(super) fn is_busy(&self) -> bool {
        self.pending_save.is_some() || self.pending_readiness.is_some()
    }

    fn save_preferences(&mut self, previous: EnginePreferences) {
        if self.pending_save.is_some() {
            return;
        }
        #[cfg(windows)]
        {
            let preferences = self.preferences;
            let settings = Arc::clone(&self.settings);
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = sender.send(preferences.save(settings.as_ref()));
            });
            self.previous_preferences = Some(previous);
            self.pending_save = Some(receiver);
            self.error = None;
        }
        #[cfg(not(windows))]
        {
            let _ = previous;
        }
    }

    fn refresh_readiness(&mut self, package_operations_busy: bool) {
        if self.is_busy() || package_operations_busy {
            return;
        }
        #[cfg(windows)]
        {
            let scanner = self.scanner.clone();
            let software_updater = self.software_updater.clone();
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let scan = ScanEngine::ALL
                    .into_iter()
                    .map(|engine| {
                        let core_engine = match engine {
                            ScanEngine::Defender => app_core::combined_scan::ScanEngine::Defender,
                            ScanEngine::ClamAv => app_core::combined_scan::ScanEngine::ClamAv,
                            ScanEngine::YaraX => app_core::combined_scan::ScanEngine::YaraX,
                        };
                        (
                            engine,
                            scanner
                                .engine_readiness(core_engine)
                                .map_err(|error| error.to_string()),
                        )
                    })
                    .collect();
                let software = software_updater
                    .check_for_updates(
                        &WINDOWS_SOFTWARE_MANAGERS,
                        &app_core::cancellation::CancellationToken::default(),
                    )
                    .map(|result| result.managers)
                    .map_err(|error| error.to_string());
                let _ = sender.send(Ok(ReadinessSnapshot { scan, software }));
            });
            self.readiness_error = None;
            self.pending_readiness = Some(receiver);
        }
        #[cfg(not(windows))]
        {
            self.readiness_error =
                Some("Windows scan engine readiness is available only on Windows.".to_owned());
        }
    }
}

pub(super) fn show(app: &mut UnifiedApp, ui: &mut egui::Ui) {
    let language = app.preferences.language;
    let text = |key| crate::language::text(language, key);
    let windows_software_operation_busy =
        app.windows_package_operations_busy() || app.windows_uninstaller_operations_busy();
    let can_edit = !app.security_operation_running() && !windows_software_operation_busy;
    let operations = &mut app.engine_settings_operations;
    ui.heading(text("engine_preferences_title"));
    ui.label(text("engine_preferences_description"));
    ui.small(text("engine_readiness_description"));
    material_card(ui, app.theme, |ui| {
        let before = operations.preferences;
        ui.add_enabled_ui(can_edit && !operations.is_busy(), |ui| {
            egui::ComboBox::from_id_salt("unified_default_scan_engine")
                .selected_text(
                    operations
                        .preferences
                        .scan_default
                        .map_or(text("engine_automatic_all_engines"), |engine| {
                            scan_engine_label(engine, language)
                        }),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut operations.preferences.scan_default,
                        None,
                        text("engine_automatic_all_engines"),
                    );
                    for engine in ScanEngine::ALL {
                        ui.selectable_value(
                            &mut operations.preferences.scan_default,
                            Some(engine),
                            scan_engine_label(engine, language),
                        );
                    }
                });
            egui::ComboBox::from_id_salt("unified_default_software_engine")
                .selected_text(
                    operations
                        .preferences
                        .software_default
                        .map_or(text("engine_automatic_all_managers"), |manager| {
                            manager.label()
                        }),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut operations.preferences.software_default,
                        None,
                        text("engine_automatic_all_managers"),
                    );
                    for manager in WINDOWS_SOFTWARE_MANAGERS {
                        ui.selectable_value(
                            &mut operations.preferences.software_default,
                            Some(manager),
                            manager.label(),
                        );
                    }
                });
        });
        if operations.preferences != before {
            let scan_default = operations.preferences.scan_default;
            operations.save_preferences(before);
            app.combined_scan_operations
                .apply_scan_default(scan_default);
        }
        if operations.pending_save.is_some() {
            ui.spinner();
            ui.small(text("engine_preferences_saving"));
        }
        if let Some(error) = &operations.error {
            ui.colored_label(
                app_material::error(),
                text("engine_preferences_error").replace("{error}", error),
            );
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    can_edit && !operations.is_busy(),
                    egui::Button::new(text("engine_refresh_readiness")),
                )
                .clicked()
            {
                operations.refresh_readiness(windows_software_operation_busy);
            }
            if operations.pending_readiness.is_some() {
                ui.spinner();
            }
        });
        if windows_software_operation_busy {
            ui.small(text("engine_preferences_paused"));
        }
        if let Some(error) = &operations.readiness_error {
            ui.colored_label(app_material::error(), localize_fixed_error(error, language));
        }
        if let Some(readiness) = &operations.readiness {
            for (engine, result) in &readiness.scan {
                match result {
                    Ok(state) if state.ready => {
                        ui.colored_label(
                            app_material::success(),
                            text("engine_ready")
                                .replace("{engine}", scan_engine_label(*engine, language)),
                        );
                    }
                    Ok(state) => {
                        ui.colored_label(
                            app_material::warning(),
                            text("engine_not_ready")
                                .replace("{engine}", scan_engine_label(*engine, language))
                                .replace("{details}", &state.details.join("; ")),
                        );
                    }
                    Err(error) => {
                        ui.colored_label(
                            app_material::error(),
                            text("engine_check_failed")
                                .replace("{engine}", scan_engine_label(*engine, language))
                                .replace("{error}", error),
                        );
                    }
                }
            }
            match &readiness.software {
                Ok(managers) => {
                    for manager in managers {
                        if manager.available {
                            ui.colored_label(
                                app_material::success(),
                                text("engine_manager_available")
                                    .replace("{manager}", manager.name.label())
                                    .replace("{count}", &manager.outdated_count.to_string()),
                            );
                        } else {
                            ui.colored_label(
                                app_material::warning(),
                                text("engine_manager_unavailable")
                                    .replace("{manager}", manager.name.label()),
                            );
                        }
                        if let Some(error) = &manager.error {
                            ui.small(error);
                        }
                    }
                }
                Err(error) => {
                    ui.colored_label(
                        app_material::error(),
                        text("engine_manager_check_failed").replace("{error}", error),
                    );
                }
            }
        } else if operations.pending_readiness.is_none() {
            ui.small(text("engine_readiness_not_refreshed"));
        }
    });
}

pub(super) fn poll(app: &mut UnifiedApp, context: &egui::Context) {
    if let Some(result) = poll_receiver(&app.engine_settings_operations.pending_save, context) {
        let operations = &mut app.engine_settings_operations;
        operations.pending_save = None;
        match result {
            Ok(()) => operations.previous_preferences = None,
            Err(error) => {
                operations.preferences = operations.previous_preferences.take().unwrap_or_default();
                operations.error = Some(error);
                let scan_default = operations.preferences.scan_default;
                app.combined_scan_operations
                    .apply_scan_default(scan_default);
            }
        }
    }
    if let Some(result) = poll_receiver(&app.engine_settings_operations.pending_readiness, context)
    {
        let operations = &mut app.engine_settings_operations;
        operations.pending_readiness = None;
        match result {
            Ok(readiness) => operations.readiness = Some(readiness),
            Err(error) => operations.readiness_error = Some(error),
        }
    }
    if app.engine_settings_operations.is_busy() {
        context.request_repaint_after(std::time::Duration::from_millis(100));
    }
}

fn poll_receiver<T>(
    receiver: &Option<Receiver<Result<T, String>>>,
    context: &egui::Context,
) -> Option<Result<T, String>> {
    match receiver.as_ref().map(Receiver::try_recv) {
        Some(Ok(result)) => Some(result),
        Some(Err(TryRecvError::Disconnected)) => Some(Err(
            "Engine settings background task stopped unexpectedly.".to_owned(),
        )),
        Some(Err(TryRecvError::Empty)) => {
            context.request_repaint_after(std::time::Duration::from_millis(100));
            None
        }
        None => None,
    }
}

fn scan_engine_label(engine: ScanEngine, language: crate::language::Language) -> &'static str {
    let key = match engine {
        ScanEngine::Defender => "engine_scan_defender",
        ScanEngine::ClamAv => "engine_scan_clamav",
        ScanEngine::YaraX => "engine_scan_yarax",
    };
    crate::language::text(language, key)
}

fn localize_fixed_error(error: &str, language: crate::language::Language) -> &str {
    let key = match error {
        "Windows scan engine readiness is available only on Windows." => {
            "engine_error_windows_only"
        }
        "Engine settings background task stopped unexpectedly." => "engine_error_task_stopped",
        _ => return error,
    };
    crate::language::text(language, key)
}
