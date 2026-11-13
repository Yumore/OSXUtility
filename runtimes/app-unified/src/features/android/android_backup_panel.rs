use app_core::android_backup::{
    AndroidBackupEntry, AndroidBackupGlobalSetting, AndroidBackupManifest,
};
use app_core::android_device::AndroidConnectionState;
use app_core::android_quickapps::ANDROID_QUICKAPP_SERVICE_SETTING_KEY;
use app_core::cancellation::CancellationToken;
use app_core::error::AppError;
use app_integration::{
    AndroidAdbCandidate, AndroidAdbProvider, AndroidBackupProvider, AndroidBackupSummary,
    AndroidCleanupScanner, AndroidDeviceSession,
};
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

const MAX_BACKUPS_TO_VERIFY: usize = 200;
const MAX_BACKUPS_TO_DISPLAY: usize = 10;

#[derive(Clone)]
pub(super) enum AndroidBackupAction {
    Create,
    Load,
    RestorePreview(String),
    StayAwakeRestorePreview(String),
    NotificationRestorePreview(String),
    QuickAppRestorePreview(String),
    #[cfg(windows)]
    LegacySuspendedRestorePreview(PathBuf),
}

struct VerifiedAndroidBackup {
    summary: AndroidBackupSummary,
    includes_stay_awake: bool,
    includes_notification_channels: bool,
    includes_quick_app_service: bool,
}

#[derive(Clone, Copy)]
enum AndroidBackupJob {
    Create,
    Load,
}

enum AndroidBackupPanelEvent {
    Created(Result<AndroidBackupSummary, String>),
    Listed(Result<(Vec<VerifiedAndroidBackup>, bool), String>),
}

#[derive(Default)]
pub(super) struct AndroidBackupPanel {
    pending: Option<Receiver<AndroidBackupPanelEvent>>,
    cancellation: Option<CancellationToken>,
    running_action: Option<AndroidBackupJob>,
    created: Option<Result<AndroidBackupSummary, String>>,
    listed: Option<Result<(Vec<VerifiedAndroidBackup>, bool), String>>,
}

impl AndroidBackupPanel {
    pub(super) fn poll(&mut self, context: &egui::Context) {
        let Some(receiver) = &self.pending else {
            return;
        };
        match receiver.try_recv() {
            Ok(AndroidBackupPanelEvent::Created(result)) => {
                self.created = Some(result);
                self.pending = None;
                self.cancellation = None;
                self.running_action = None;
            }
            Ok(AndroidBackupPanelEvent::Listed(result)) => {
                self.listed = Some(result);
                self.pending = None;
                self.cancellation = None;
                self.running_action = None;
            }
            Err(TryRecvError::Disconnected) => {
                match self.running_action {
                    Some(AndroidBackupJob::Create) => {
                        self.created = Some(Err("android_error_component_backup".to_owned()));
                    }
                    Some(AndroidBackupJob::Load) => {
                        self.listed = Some(Err("android_error_component_backup_list".to_owned()));
                    }
                    None => {}
                }
                self.pending = None;
                self.cancellation = None;
                self.running_action = None;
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
        self.created = None;
        self.listed = None;
    }

    pub(super) fn is_busy(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn start_create(
        &mut self,
        app_root: PathBuf,
        candidate: AndroidAdbCandidate,
        serial: String,
    ) {
        if self.pending.is_some() {
            return;
        }
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result =
                selected_device_session(app_root, candidate.path, serial, &worker_cancellation)
                    .and_then(|session| {
                        AndroidCleanupScanner
                            .create_component_backup(
                                &session,
                                &AndroidBackupProvider::new(),
                                &worker_cancellation,
                            )
                            .map(summary_from_manifest)
                    })
                    .map_err(|_| "android_error_component_backup".to_owned());
            let _ = sender.send(AndroidBackupPanelEvent::Created(result));
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.running_action = Some(AndroidBackupJob::Create);
        self.created = None;
        self.listed = None;
    }

    pub(super) fn start_load(
        &mut self,
        app_root: PathBuf,
        candidate: AndroidAdbCandidate,
        serial: String,
    ) {
        if self.pending.is_some() {
            return;
        }
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result =
                selected_device_session(app_root, candidate.path, serial, &worker_cancellation)
                    .and_then(|session| {
                        let provider = AndroidBackupProvider::new();
                        let mut backups = provider.list_with_cancellation(&worker_cancellation)?;
                        let limited = backups.len() > MAX_BACKUPS_TO_VERIFY;
                        backups.truncate(MAX_BACKUPS_TO_VERIFY);
                        let mut verified = Vec::new();
                        for backup in backups {
                            if worker_cancellation.is_cancelled() {
                                return Err(AppError::new("Android 组件备份列表检查已取消。"));
                            }
                            if let Ok(manifest) = provider.verify_device(
                                &session,
                                &backup.backup_id,
                                &worker_cancellation,
                            ) {
                                let includes_stay_awake = manifest.entries.iter().any(|entry| {
                                    matches!(
                                        entry,
                                        AndroidBackupEntry::GlobalSetting {
                                            key: AndroidBackupGlobalSetting::StayOnWhilePluggedIn,
                                            ..
                                        }
                                    )
                                });
                                let includes_notification_channels =
                                    manifest.entries.iter().any(|entry| {
                                        matches!(
                                            entry,
                                            AndroidBackupEntry::NotificationChannel { .. }
                                        )
                                    });
                                let includes_quick_app_service = manifest.entries.iter().any(
                                    |entry| matches!(
                                        entry,
                                        AndroidBackupEntry::QuickAppService { setting_key, .. }
                                            if setting_key == ANDROID_QUICKAPP_SERVICE_SETTING_KEY
                                    ),
                                );
                                verified.push(VerifiedAndroidBackup {
                                    summary: backup,
                                    includes_stay_awake,
                                    includes_notification_channels,
                                    includes_quick_app_service,
                                });
                            }
                        }
                        if worker_cancellation.is_cancelled() {
                            return Err(AppError::new("Android 组件备份列表检查已取消。"));
                        }
                        Ok((verified, limited))
                    })
                    .map_err(|_| "android_error_component_backup_list".to_owned());
            let _ = sender.send(AndroidBackupPanelEvent::Listed(result));
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.running_action = Some(AndroidBackupJob::Load);
        self.created = None;
        self.listed = None;
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        language: crate::language::Language,
        actions_enabled: bool,
    ) -> Option<AndroidBackupAction> {
        ui.add_space(12.0);
        ui.separator();
        ui.strong(crate::language::text(
            language,
            "android_component_backup_title",
        ));
        ui.small(crate::language::text(
            language,
            "android_component_backup_privacy",
        ));
        ui.small(crate::language::text(
            language,
            "android_component_backup_restore_scope",
        ));
        let mut action = None;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    actions_enabled && self.pending.is_none(),
                    egui::Button::new(crate::language::text(
                        language,
                        "android_component_backup_create",
                    )),
                )
                .clicked()
            {
                action = Some(AndroidBackupAction::Create);
            }
            if ui
                .add_enabled(
                    actions_enabled && self.pending.is_none(),
                    egui::Button::new(crate::language::text(
                        language,
                        "android_component_backup_load",
                    )),
                )
                .clicked()
            {
                action = Some(AndroidBackupAction::Load);
            }
            if let Some(cancellation) = &self.cancellation {
                if ui
                    .button(crate::language::text(language, "android_cancel_task"))
                    .clicked()
                {
                    cancellation.cancel();
                }
            }
        });
        #[cfg(windows)]
        {
            if ui
                .add_enabled(
                    actions_enabled && self.pending.is_none(),
                    egui::Button::new(crate::language::text(
                        language,
                        "android_component_backup_import_legacy",
                    )),
                )
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("suspended.txt", &["txt"])
                    .pick_file()
                {
                    action = Some(AndroidBackupAction::LegacySuspendedRestorePreview(path));
                }
            }
            ui.small(crate::language::text(
                language,
                "android_component_backup_import_legacy_scope",
            ));
        }
        if let Some(running_action) = self.running_action {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::language::text(
                    language,
                    match running_action {
                        AndroidBackupJob::Create => "android_component_backup_creating",
                        AndroidBackupJob::Load => "android_component_backup_loading",
                    },
                ));
            });
        }
        if let Some(result) = &self.created {
            match result {
                Ok(summary) => {
                    ui.label(format!(
                        "{}: {}",
                        crate::language::text(language, "android_component_backup_created"),
                        summary.backup_id
                    ));
                    ui.small(format!(
                        "{} · {} · {} {}",
                        summary.model,
                        summary.android_release,
                        summary.entry_count,
                        crate::language::text(language, "android_component_backup_entries")
                    ));
                }
                Err(error) => {
                    ui.colored_label(
                        app_material::error(),
                        crate::language::text(language, error),
                    );
                }
            }
        }
        if let Some(result) = &self.listed {
            match result {
                Ok((summaries, limited)) if summaries.is_empty() => {
                    ui.small(crate::language::text(
                        language,
                        "android_component_backup_empty",
                    ));
                    if *limited {
                        ui.colored_label(
                            app_material::warning(),
                            crate::language::text(
                                language,
                                "android_component_backup_list_limited",
                            ),
                        );
                    }
                }
                Ok((summaries, limited)) => {
                    ui.small(format!(
                        "{}: {}",
                        crate::language::text(language, "android_component_backup_verified_count"),
                        summaries.len()
                    ));
                    egui::ScrollArea::vertical()
                        .id_salt("android_component_backup_list")
                        .max_height(200.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for backup in summaries.iter().take(MAX_BACKUPS_TO_DISPLAY) {
                                let summary = &backup.summary;
                                ui.group(|ui| {
                                    ui.small(format!(
                                        "{} · {} · {} {}",
                                        summary.model,
                                        summary.android_release,
                                        summary.entry_count,
                                        crate::language::text(
                                            language,
                                            "android_component_backup_entries"
                                        )
                                    ));
                                    ui.monospace(&summary.backup_id);
                                    ui.horizontal_wrapped(|ui| {
                                        if ui
                                            .add_enabled(
                                                actions_enabled && self.pending.is_none(),
                                                egui::Button::new(crate::language::text(
                                                    language,
                                                    "android_component_backup_preview_restore",
                                                )),
                                            )
                                            .clicked()
                                        {
                                            action = Some(AndroidBackupAction::RestorePreview(
                                                summary.backup_id.clone(),
                                            ));
                                        }
                                        if backup.includes_stay_awake
                                            && ui
                                                .add_enabled(
                                                    actions_enabled && self.pending.is_none(),
                                                    egui::Button::new(crate::language::text(
                                                        language,
                                                        "android_stay_awake_restore_preview",
                                                    )),
                                                )
                                                .clicked()
                                        {
                                            action =
                                                Some(AndroidBackupAction::StayAwakeRestorePreview(
                                                    summary.backup_id.clone(),
                                                ));
                                        }
                                        if backup.includes_notification_channels
                                            && ui
                                                .add_enabled(
                                                    actions_enabled && self.pending.is_none(),
                                                    egui::Button::new(crate::language::text(
                                                        language,
                                                        "android_notification_restore_preview",
                                                    )),
                                                )
                                                .clicked()
                                        {
                                            action = Some(
                                                AndroidBackupAction::NotificationRestorePreview(
                                                    summary.backup_id.clone(),
                                                ),
                                            );
                                        }
                                        if backup.includes_quick_app_service
                                            && ui
                                                .add_enabled(
                                                    actions_enabled && self.pending.is_none(),
                                                    egui::Button::new(crate::language::text(
                                                        language,
                                                        "android_quickapp_restore_preview",
                                                    )),
                                                )
                                                .clicked()
                                        {
                                            action =
                                                Some(AndroidBackupAction::QuickAppRestorePreview(
                                                    summary.backup_id.clone(),
                                                ));
                                        }
                                    });
                                });
                            }
                        });
                    if *limited {
                        ui.colored_label(
                            app_material::warning(),
                            crate::language::text(
                                language,
                                "android_component_backup_list_limited",
                            ),
                        );
                    }
                    if summaries.len() > MAX_BACKUPS_TO_DISPLAY {
                        ui.small(crate::language::text(
                            language,
                            "android_component_backup_display_limited",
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

fn summary_from_manifest(manifest: AndroidBackupManifest) -> AndroidBackupSummary {
    AndroidBackupSummary {
        backup_id: manifest.backup_id,
        model: manifest.model,
        android_release: manifest.android_release,
        created_at_unix_ms: manifest.created_at_unix_ms,
        entry_count: manifest.entries.len(),
    }
}
