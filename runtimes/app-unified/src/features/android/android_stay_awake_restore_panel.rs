use app_core::android_device::AndroidConnectionState;
use app_core::android_finalize::{
    AndroidStayAwakeRestorePlan, AndroidStayAwakeRestoreResult,
    ANDROID_STAY_AWAKE_RESTORE_CONFIRMATION,
};
use app_core::cancellation::CancellationToken;
use app_integration::{
    AndroidAdbCandidate, AndroidAdbProvider, AndroidBackupProvider, AndroidDeviceSession,
    AndroidFinalizeProvider,
};
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

enum AndroidStayAwakeRestoreEvent {
    Preview(Result<AndroidStayAwakeRestorePlan, String>),
    Applied(Result<AndroidStayAwakeRestoreResult, String>),
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum AndroidStayAwakeRestoreJob {
    Preview,
    Apply,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum AndroidStayAwakeRestorePanelAction {
    Apply,
}

#[derive(Default)]
pub(super) struct AndroidStayAwakeRestorePanel {
    pending: Option<Receiver<AndroidStayAwakeRestoreEvent>>,
    cancellation: Option<CancellationToken>,
    running_action: Option<AndroidStayAwakeRestoreJob>,
    pending_plan: Option<AndroidStayAwakeRestorePlan>,
    preview_error: Option<String>,
    confirmed: bool,
    applied: Option<Result<AndroidStayAwakeRestoreResult, String>>,
}

impl AndroidStayAwakeRestorePanel {
    pub(super) fn poll(&mut self, context: &egui::Context) {
        let Some(receiver) = &self.pending else {
            return;
        };
        match receiver.try_recv() {
            Ok(AndroidStayAwakeRestoreEvent::Preview(result)) => {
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
            Ok(AndroidStayAwakeRestoreEvent::Applied(result)) => {
                self.applied = Some(result);
                self.pending_plan = None;
                self.confirmed = false;
                self.pending = None;
                self.cancellation = None;
                self.running_action = None;
            }
            Err(TryRecvError::Disconnected) => {
                match self.running_action {
                    Some(AndroidStayAwakeRestoreJob::Preview) => {
                        self.pending_plan = None;
                        self.preview_error =
                            Some("android_error_stay_awake_restore_preview".to_owned());
                    }
                    Some(AndroidStayAwakeRestoreJob::Apply) => {
                        self.pending_plan = None;
                        self.applied =
                            Some(Err("android_error_stay_awake_restore_apply".to_owned()));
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
        self.pending = None;
        self.running_action = None;
        self.pending_plan = None;
        self.preview_error = None;
        self.confirmed = false;
        self.applied = None;
    }

    /// A pending operation or an unconfirmed plan reserves the device for this workflow.
    pub(super) fn is_busy(&self) -> bool {
        self.pending.is_some() || self.pending_plan.is_some()
    }

    pub(super) fn start_preview(
        &mut self,
        app_root: PathBuf,
        candidate: AndroidAdbCandidate,
        serial: String,
        backup_id: String,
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
                        AndroidFinalizeProvider.plan_stay_awake_restore(
                            &session,
                            &backup_id,
                            &AndroidBackupProvider::new(),
                            &worker_cancellation,
                        )
                    })
                    .map_err(|_| "android_error_stay_awake_restore_preview".to_owned());
            let _ = sender.send(AndroidStayAwakeRestoreEvent::Preview(result));
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.running_action = Some(AndroidStayAwakeRestoreJob::Preview);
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
        if self.pending.is_some() || !self.confirmed {
            return;
        }
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result =
                selected_device_session(app_root, candidate.path, serial, &worker_cancellation)
                    .and_then(|session| {
                        AndroidFinalizeProvider.apply_stay_awake_restore(
                            &session,
                            &plan,
                            ANDROID_STAY_AWAKE_RESTORE_CONFIRMATION,
                            &AndroidBackupProvider::new(),
                            &worker_cancellation,
                        )
                    })
                    .map_err(|_| "android_error_stay_awake_restore_apply".to_owned());
            let _ = sender.send(AndroidStayAwakeRestoreEvent::Applied(result));
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.running_action = Some(AndroidStayAwakeRestoreJob::Apply);
        self.preview_error = None;
        self.applied = None;
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        language: crate::language::Language,
        actions_enabled: bool,
    ) -> Option<AndroidStayAwakeRestorePanelAction> {
        ui.add_space(8.0);
        ui.strong(crate::language::text(
            language,
            "android_stay_awake_restore_title",
        ));
        ui.small(crate::language::text(
            language,
            "android_stay_awake_restore_scope",
        ));

        if let Some(running_action) = self.running_action {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::language::text(
                    language,
                    match running_action {
                        AndroidStayAwakeRestoreJob::Preview => {
                            "android_stay_awake_restore_preview_loading"
                        }
                        AndroidStayAwakeRestoreJob::Apply => {
                            "android_stay_awake_restore_apply_loading"
                        }
                    },
                ));
            });
        }
        if let Some(cancellation) = &self.cancellation {
            if ui
                .button(crate::language::text(language, "android_cancel_task"))
                .clicked()
            {
                cancellation.cancel();
            }
        }
        if let Some(error) = &self.preview_error {
            ui.colored_label(
                app_material::error(),
                crate::language::text(language, error),
            );
        }

        let mut action = None;
        if let Some(plan) = self.pending_plan.clone() {
            ui.label(format!(
                "{} · {} · {}: {} → {}",
                crate::language::text(language, "android_cleanup_source_backup"),
                plan.source_backup_id(),
                crate::language::text(language, "android_stay_awake_restore_change"),
                plan.expected_stay_on(),
                plan.desired_stay_on()
            ));
            ui.add_enabled_ui(self.pending.is_none(), |ui| {
                ui.checkbox(
                    &mut self.confirmed,
                    crate::language::text(language, "android_stay_awake_restore_confirm"),
                );
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        actions_enabled && self.pending.is_none() && self.confirmed,
                        egui::Button::new(crate::language::text(
                            language,
                            "android_stay_awake_restore_apply",
                        )),
                    )
                    .clicked()
                {
                    action = Some(AndroidStayAwakeRestorePanelAction::Apply);
                }
                if ui
                    .add_enabled(
                        self.pending.is_none(),
                        egui::Button::new(crate::language::text(
                            language,
                            "android_stay_awake_restore_cancel_preview",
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
                    ui.colored_label(
                        app_material::success(),
                        format!(
                            "{}: {}",
                            crate::language::text(language, "android_stay_awake_restore_completed"),
                            result.restored_stay_on
                        ),
                    );
                    if let Some(backup_id) = result.pre_restore_backup_id.as_deref() {
                        ui.small(format!(
                            "{}: {backup_id}",
                            crate::language::text(language, "android_cleanup_backup_id")
                        ));
                    }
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
) -> Result<AndroidDeviceSession, app_core::error::AppError> {
    let adb = AndroidAdbProvider::new_with_explicit_path(app_root, adb_path);
    let devices = adb.list_devices(cancellation)?;
    if !devices.iter().any(|device| {
        device.serial == serial && device.connection_state == AndroidConnectionState::Device
    }) {
        return Err(app_core::error::AppError::new(
            "The selected Android device is disconnected or unauthorized.",
        ));
    }
    AndroidDeviceSession::new(adb, serial, cancellation.clone())
}
