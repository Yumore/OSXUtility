use app_core::cancellation::CancellationToken;
use app_integration::{AndroidPlatformToolsInstaller, AndroidPlatformToolsReleaseInfo};
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Default)]
pub(crate) struct AndroidPlatformToolsPanel {
    installer: Option<AndroidPlatformToolsInstaller>,
    release_info: Option<AndroidPlatformToolsReleaseInfo>,
    pending: Option<Receiver<Result<(), String>>>,
    cancellation: Option<CancellationToken>,
    confirmed: bool,
    result: Option<Result<(), String>>,
    history_event: Option<bool>,
}

impl AndroidPlatformToolsPanel {
    pub(crate) fn new(app_root: PathBuf) -> Self {
        Self {
            installer: Some(AndroidPlatformToolsInstaller::new(app_root)),
            release_info: AndroidPlatformToolsInstaller::pinned_release_info().ok(),
            ..Self::default()
        }
    }

    pub(crate) fn poll(&mut self, context: &egui::Context) -> bool {
        match self.pending.as_ref().map(Receiver::try_recv) {
            Some(Ok(result)) => {
                let installed = result.is_ok();
                self.history_event = Some(installed);
                self.result = Some(result);
                self.pending = None;
                self.cancellation = None;
                if installed {
                    self.confirmed = false;
                }
                installed
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.history_event = Some(false);
                self.result = Some(Err("android_error_platform_tools_stopped".to_owned()));
                self.pending = None;
                self.cancellation = None;
                false
            }
            Some(Err(TryRecvError::Empty)) => {
                context.request_repaint_after(std::time::Duration::from_millis(100));
                false
            }
            None => false,
        }
    }

    pub(crate) fn clear_if_inactive(&mut self) {
        if let Some(cancellation) = &self.cancellation {
            cancellation.cancel();
        }
    }

    pub(crate) fn is_busy(&self) -> bool {
        self.pending.is_some()
    }

    pub(crate) fn take_history_event(&mut self) -> Option<bool> {
        self.history_event.take()
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        language: crate::language::Language,
        can_start: bool,
    ) {
        ui.separator();
        ui.strong(crate::language::text(
            language,
            "android_platform_tools_title",
        ));
        ui.small(crate::language::text(
            language,
            "android_platform_tools_scope",
        ));

        match &self.release_info {
            Some(release) => {
                ui.label(format!(
                    "{}: {} · {}",
                    crate::language::text(language, "android_platform_tools_version"),
                    release.version,
                    release.license
                ));
                ui.horizontal_wrapped(|ui| {
                    ui.hyperlink_to(
                        crate::language::text(language, "android_platform_tools_source"),
                        &release.official_url,
                    );
                    ui.hyperlink_to(
                        crate::language::text(language, "android_platform_tools_license"),
                        &release.license_url,
                    );
                });
            }
            None => {
                ui.colored_label(
                    app_material::warning(),
                    crate::language::text(language, "android_error_platform_tools_manifest"),
                );
            }
        }

        ui.add_enabled(
            can_start && !self.is_busy() && self.release_info.is_some(),
            egui::Checkbox::new(
                &mut self.confirmed,
                crate::language::text(language, "android_platform_tools_consent"),
            ),
        );
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    can_start && self.confirmed && !self.is_busy() && self.release_info.is_some(),
                    egui::Button::new(crate::language::text(
                        language,
                        "android_platform_tools_install",
                    )),
                )
                .clicked()
            {
                self.start_install();
            }
            if self.is_busy()
                && ui
                    .button(crate::language::text(language, "android_cancel_task"))
                    .clicked()
            {
                if let Some(cancellation) = &self.cancellation {
                    cancellation.cancel();
                }
            }
        });

        if self.is_busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::language::text(
                    language,
                    "android_platform_tools_installing",
                ));
            });
        }
        if let Some(result) = &self.result {
            match result {
                Ok(()) => {
                    ui.colored_label(
                        app_material::success(),
                        crate::language::text(language, "android_platform_tools_installed"),
                    );
                }
                Err(error) => {
                    ui.colored_label(
                        app_material::warning(),
                        crate::language::text(language, error),
                    );
                }
            }
        }
    }

    fn start_install(&mut self) {
        if self.is_busy() || !self.confirmed || self.release_info.is_none() {
            return;
        }
        self.confirmed = false;
        let Some(installer) = self.installer.clone() else {
            self.result = Some(Err("android_error_platform_tools_manifest".to_owned()));
            return;
        };
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = installer
                .install_pinned(&worker_cancellation)
                .map(|_| ())
                .map_err(|_| {
                    if worker_cancellation.is_cancelled() {
                        "android_error_platform_tools_cancelled".to_owned()
                    } else {
                        "android_error_platform_tools_install".to_owned()
                    }
                });
            let _ = sender.send(result);
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.result = None;
    }
}
