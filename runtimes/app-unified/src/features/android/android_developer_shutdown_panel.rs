use app_core::android_device::AndroidConnectionState;
use app_core::android_finalize::{
    AndroidDeveloperShutdownPlan, AndroidDeveloperShutdownResult, AndroidUsbDebuggingShutdownState,
    ANDROID_DEV_OFF_CONFIRMATION,
};
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use app_integration::{
    AndroidAdbCandidate, AndroidAdbProvider, AndroidDeviceSession, AndroidFinalizeProvider,
};
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

enum AndroidDeveloperShutdownEvent {
    Preview(Result<AndroidDeveloperShutdownPlan, &'static str>),
    Applied(Result<AndroidDeveloperShutdownResult, &'static str>),
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum AndroidDeveloperShutdownJob {
    Preview,
    Apply,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum AndroidDeveloperShutdownAction {
    Preview,
    Apply,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum AndroidDeveloperShutdownOutcome {
    Complete,
    Partial,
    Failed,
}

#[derive(Default)]
pub(super) struct AndroidDeveloperShutdownPanel {
    pending: Option<Receiver<AndroidDeveloperShutdownEvent>>,
    cancellation: Option<CancellationToken>,
    running_action: Option<AndroidDeveloperShutdownJob>,
    pending_plan: Option<AndroidDeveloperShutdownPlan>,
    preview_error: Option<&'static str>,
    confirmed: bool,
    applied: Option<Result<AndroidDeveloperShutdownResult, &'static str>>,
    history_event: Option<AndroidDeveloperShutdownOutcome>,
}

impl AndroidDeveloperShutdownPanel {
    pub(super) fn poll(&mut self, context: &egui::Context) {
        let Some(receiver) = &self.pending else {
            return;
        };
        match receiver.try_recv() {
            Ok(AndroidDeveloperShutdownEvent::Preview(result)) => {
                match result {
                    Ok(plan) => {
                        self.pending_plan = Some(plan);
                        self.preview_error = None;
                    }
                    Err(error) => {
                        self.pending_plan = None;
                        self.preview_error = Some(error);
                    }
                }
                self.confirmed = false;
                self.pending = None;
                self.cancellation = None;
                self.running_action = None;
            }
            Ok(AndroidDeveloperShutdownEvent::Applied(result)) => {
                self.history_event = Some(match &result {
                    Ok(result) if result.all_reported_settings_disabled() => {
                        AndroidDeveloperShutdownOutcome::Complete
                    }
                    Ok(_) => AndroidDeveloperShutdownOutcome::Partial,
                    Err(_) => AndroidDeveloperShutdownOutcome::Failed,
                });
                self.applied = Some(result);
                self.pending_plan = None;
                self.confirmed = false;
                self.pending = None;
                self.cancellation = None;
                self.running_action = None;
            }
            Err(TryRecvError::Disconnected) => {
                match self.running_action {
                    Some(AndroidDeveloperShutdownJob::Preview) => {
                        self.pending_plan = None;
                        self.preview_error = Some("android_error_dev_off_preview");
                    }
                    Some(AndroidDeveloperShutdownJob::Apply) => {
                        self.history_event = Some(AndroidDeveloperShutdownOutcome::Failed);
                        self.pending_plan = None;
                        self.applied = Some(Err("android_error_dev_off_apply"));
                    }
                    None => {}
                }
                self.pending = None;
                self.cancellation = None;
                self.running_action = None;
                self.confirmed = false;
            }
            Err(TryRecvError::Empty) => {
                context.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
    }

    pub(super) fn clear(&mut self) {
        if let Some(cancellation) = self.cancellation.take() {
            cancellation.cancel();
        }
        if self.running_action == Some(AndroidDeveloperShutdownJob::Apply) {
            self.history_event = Some(AndroidDeveloperShutdownOutcome::Failed);
        }
        self.pending = None;
        self.running_action = None;
        self.pending_plan = None;
        self.preview_error = None;
        self.confirmed = false;
        self.applied = None;
    }

    pub(super) fn is_busy(&self) -> bool {
        self.pending.is_some() || self.pending_plan.is_some()
    }

    pub(super) fn take_history_event(&mut self) -> Option<AndroidDeveloperShutdownOutcome> {
        self.history_event.take()
    }

    pub(super) fn start_preview(
        &mut self,
        app_root: PathBuf,
        candidate: AndroidAdbCandidate,
        serial: String,
    ) {
        if self.is_busy() {
            return;
        }
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result =
                selected_device_session(app_root, candidate.path, serial, &worker_cancellation)
                    .and_then(|session| {
                        AndroidFinalizeProvider.plan_dev_off(&session, &worker_cancellation)
                    })
                    .map_err(|_| "android_error_dev_off_preview");
            let _ = sender.send(AndroidDeveloperShutdownEvent::Preview(result));
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.running_action = Some(AndroidDeveloperShutdownJob::Preview);
        self.pending_plan = None;
        self.preview_error = None;
        self.confirmed = false;
        self.applied = None;
    }

    pub(super) fn start_apply(
        &mut self,
        app_root: PathBuf,
        candidate: AndroidAdbCandidate,
        serial: String,
    ) {
        let Some(plan) = self.pending_plan.clone() else {
            return;
        };
        if self.pending.is_some() || !self.confirmed || !plan.has_changes() {
            return;
        }
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result =
                selected_device_session(app_root, candidate.path, serial, &worker_cancellation)
                    .and_then(|session| {
                        AndroidFinalizeProvider.apply_dev_off(
                            &session,
                            &plan,
                            ANDROID_DEV_OFF_CONFIRMATION,
                            &worker_cancellation,
                        )
                    })
                    .map_err(|_| "android_error_dev_off_apply");
            let _ = sender.send(AndroidDeveloperShutdownEvent::Applied(result));
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.running_action = Some(AndroidDeveloperShutdownJob::Apply);
        self.preview_error = None;
        self.applied = None;
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        language: crate::language::Language,
        actions_enabled: bool,
    ) -> Option<AndroidDeveloperShutdownAction> {
        let mut action = None;
        ui.add_space(8.0);
        ui.strong(crate::language::text(language, "android_dev_off_title"));
        ui.small(crate::language::text(language, "android_dev_off_scope"));

        if let Some(running_action) = self.running_action {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::language::text(
                    language,
                    match running_action {
                        AndroidDeveloperShutdownJob::Preview => "android_dev_off_preview_loading",
                        AndroidDeveloperShutdownJob::Apply => "android_dev_off_apply_loading",
                    },
                ));
            });
        }
        if let Some(cancellation) = &self.cancellation {
            if ui
                .button(crate::language::text(
                    language,
                    "android_dev_off_cancel_task",
                ))
                .clicked()
            {
                cancellation.cancel();
            }
        }

        if ui
            .add_enabled(
                actions_enabled && self.pending.is_none() && self.pending_plan.is_none(),
                egui::Button::new(crate::language::text(language, "android_dev_off_preview")),
            )
            .clicked()
        {
            action = Some(AndroidDeveloperShutdownAction::Preview);
        }
        if let Some(error) = self.preview_error {
            ui.colored_label(
                app_material::error(),
                crate::language::text(language, error),
            );
        }

        if let Some(plan) = self.pending_plan.clone() {
            ui.label(
                crate::language::text(language, "android_dev_off_state_summary")
                    .replace(
                        "{wireless}",
                        crate::language::text(
                            language,
                            if plan.wireless_debugging_enabled() {
                                "enabled"
                            } else {
                                "disabled"
                            },
                        ),
                    )
                    .replace(
                        "{developer}",
                        crate::language::text(
                            language,
                            if plan.development_options_enabled() {
                                "enabled"
                            } else {
                                "disabled"
                            },
                        ),
                    )
                    .replace(
                        "{usb}",
                        crate::language::text(
                            language,
                            if plan.usb_debugging_enabled() {
                                "enabled"
                            } else {
                                "disabled"
                            },
                        ),
                    ),
            );
            if plan.has_changes() {
                ui.colored_label(
                    app_material::warning(),
                    crate::language::text(language, "android_dev_off_warning"),
                );
                ui.small(crate::language::text(
                    language,
                    "android_dev_off_confirmation_prompt",
                ));
                ui.code(crate::language::text(
                    language,
                    "android_dev_off_confirmation_phrase",
                ));
                ui.checkbox(
                    &mut self.confirmed,
                    crate::language::text(language, "android_dev_off_consent"),
                );
            } else {
                ui.small(crate::language::text(
                    language,
                    "android_dev_off_no_changes",
                ));
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        actions_enabled
                            && plan.has_changes()
                            && self.pending.is_none()
                            && self.confirmed,
                        egui::Button::new(crate::language::text(
                            language,
                            "android_dev_off_confirm_apply",
                        )),
                    )
                    .clicked()
                {
                    action = Some(AndroidDeveloperShutdownAction::Apply);
                }
                if ui
                    .add_enabled(
                        self.pending.is_none(),
                        egui::Button::new(crate::language::text(
                            language,
                            "android_dev_off_discard_preview",
                        )),
                    )
                    .clicked()
                {
                    self.pending_plan = None;
                    self.confirmed = false;
                    self.applied = None;
                }
            });
        }

        if let Some(result) = &self.applied {
            match result {
                Ok(result) => {
                    let usb_key = match result.usb_debugging_state {
                        AndroidUsbDebuggingShutdownState::AlreadyDisabledAtPreflight => {
                            "android_dev_off_usb_already_disabled"
                        }
                        AndroidUsbDebuggingShutdownState::SettingReadBackDisabledAfterWrite => {
                            "android_dev_off_usb_disabled_verified"
                        }
                        AndroidUsbDebuggingShutdownState::StillEnabled => {
                            "android_dev_off_usb_still_enabled"
                        }
                        AndroidUsbDebuggingShutdownState::ConnectionUnavailableUnconfirmed => {
                            "android_dev_off_usb_unknown"
                        }
                    };
                    let message = crate::language::text(language, "android_dev_off_result")
                        .replace(
                            "{wireless}",
                            crate::language::text(
                                language,
                                if result.wireless_debugging_disabled {
                                    "android_dev_off_closed"
                                } else {
                                    "android_dev_off_not_confirmed"
                                },
                            ),
                        )
                        .replace(
                            "{developer}",
                            crate::language::text(
                                language,
                                if result.development_options_disabled {
                                    "android_dev_off_closed"
                                } else {
                                    "android_dev_off_not_confirmed"
                                },
                            ),
                        )
                        .replace("{usb}", crate::language::text(language, usb_key));
                    let color = if result.all_reported_settings_disabled() {
                        app_material::success()
                    } else {
                        app_material::warning()
                    };
                    ui.colored_label(color, message);
                }
                Err(error) => {
                    ui.colored_label(
                        app_material::error(),
                        crate::language::text(language, error),
                    );
                }
            }
        }

        action
    }
}

fn selected_device_session(
    app_root: PathBuf,
    adb_path: PathBuf,
    serial: String,
    cancellation: &CancellationToken,
) -> Result<AndroidDeviceSession, AppError> {
    let adb = AndroidAdbProvider::new_with_explicit_path(app_root, adb_path);
    let devices = adb.list_devices(cancellation)?;
    if !devices.iter().any(|device| {
        device.serial == serial && device.connection_state == AndroidConnectionState::Device
    }) {
        return Err(AppError::new(
            "The selected Android device is disconnected or unauthorized.",
        ));
    }
    AndroidDeviceSession::new(adb, serial, cancellation.clone())
}
