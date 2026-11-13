use app_core::android_cleanup::{
    AndroidCleanupComponent, AndroidCleanupComponentKind, AndroidObservedState,
};
use app_core::cancellation::CancellationToken;
use app_integration::{
    AndroidAdbCandidate, AndroidAdbProvider, AndroidCleanupScanner, AndroidDeviceSession,
};
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

enum AndroidCleanupEvent {
    Components(Result<Vec<AndroidCleanupComponent>, String>),
}

#[derive(Default)]
pub(super) struct AndroidCleanupPanel {
    pending: Option<Receiver<AndroidCleanupEvent>>,
    cancellation: Option<CancellationToken>,
    result: Option<Result<Vec<AndroidCleanupComponent>, String>>,
}

impl AndroidCleanupPanel {
    pub(super) fn poll(&mut self, context: &egui::Context) {
        let Some(receiver) = &self.pending else {
            return;
        };
        match receiver.try_recv() {
            Ok(AndroidCleanupEvent::Components(result)) => {
                self.result = Some(result);
                self.pending = None;
                self.cancellation = None;
            }
            Err(TryRecvError::Disconnected) => {
                self.result = Some(Err("android_error_component_scan".to_owned()));
                self.pending = None;
                self.cancellation = None;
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
        self.result = None;
    }

    pub(super) fn is_busy(&self) -> bool {
        self.pending.is_some()
    }

    pub(super) fn start_scan(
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
            let adb = AndroidAdbProvider::new_with_explicit_path(app_root, candidate.path);
            let result = adb
                .list_devices(&worker_cancellation)
                .and_then(|devices| {
                    devices
                        .into_iter()
                        .any(|device| {
                            device.serial == serial
                                && device.connection_state
                                    == app_core::android_device::AndroidConnectionState::Device
                        })
                        .then_some(())
                        .ok_or_else(|| {
                            app_core::error::AppError::new(
                                "The selected Android device is disconnected or unauthorized.",
                            )
                        })?;
                    let session =
                        AndroidDeviceSession::new(adb, serial, worker_cancellation.clone())?;
                    AndroidCleanupScanner.scan_components(&session, &worker_cancellation)
                })
                .map_err(|_| "android_error_component_scan".to_owned());
            let _ = sender.send(AndroidCleanupEvent::Components(result));
        });
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.result = None;
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        language: crate::language::Language,
        scan_enabled: bool,
    ) -> bool {
        ui.add_space(12.0);
        ui.separator();
        ui.strong(crate::language::text(
            language,
            "android_cleanup_scan_title",
        ));
        ui.small(crate::language::text(
            language,
            "android_cleanup_scan_disclaimer",
        ));
        let clicked = ui
            .add_enabled(
                scan_enabled && self.pending.is_none(),
                egui::Button::new(crate::language::text(
                    language,
                    "android_cleanup_scan_start",
                )),
            )
            .clicked();
        if let Some(cancellation) = &self.cancellation {
            if ui
                .button(crate::language::text(language, "android_cancel_task"))
                .clicked()
            {
                cancellation.cancel();
            }
        }
        if self.pending.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::language::text(
                    language,
                    "android_cleanup_scan_loading",
                ));
            });
        }
        if let Some(result) = &self.result {
            match result {
                Ok(components) if components.is_empty() => {
                    ui.small(crate::language::text(
                        language,
                        "android_cleanup_scan_empty",
                    ));
                }
                Ok(components) => {
                    ui.small(format!(
                        "{}: {}",
                        crate::language::text(language, "android_cleanup_scan_count"),
                        components.len()
                    ));
                    egui::ScrollArea::vertical()
                        .id_salt("android_cleanup_scan_results")
                        .max_height(240.0)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for component in components {
                                ui.group(|ui| {
                                    let name = component_name(component, language);
                                    ui.strong(&name);
                                    ui.label(format!(
                                        "{} · {}",
                                        component_kind_label(component.kind, language),
                                        component_state_label(component.state, language)
                                    ));
                                    if name != component.package_name.as_str() {
                                        ui.small(component.package_name.as_str());
                                    }
                                    ui.small(format!(
                                        "{}: {}",
                                        crate::language::text(
                                            language,
                                            "android_cleanup_scan_running"
                                        ),
                                        component_running_label(component.running, language)
                                    ));
                                    ui.colored_label(
                                        if component.suspension_supported {
                                            app_material::success()
                                        } else {
                                            app_material::warning()
                                        },
                                        crate::language::text(
                                            language,
                                            if component.suspension_supported {
                                                "android_cleanup_scan_policy_supported"
                                            } else {
                                                "android_cleanup_scan_status_only"
                                            },
                                        ),
                                    );
                                });
                            }
                        });
                }
                Err(error) => {
                    ui.colored_label(
                        app_material::error(),
                        crate::language::text(language, error),
                    );
                }
            }
        }
        clicked
    }
}

fn component_name(
    component: &AndroidCleanupComponent,
    language: crate::language::Language,
) -> String {
    let key = match component.package_name.as_str() {
        "com.opos.ads" => Some("android_component_name_oppo_ads"),
        "com.heytap.pictorial" => Some("android_component_name_oppo_pictorial"),
        "com.miui.systemAdSolution" => Some("android_component_name_xiaomi_ads"),
        "com.miui.msa.global" => Some("android_component_name_xiaomi_global_ads"),
        "com.nearme.instant.platform" => Some("android_component_name_quick_app_platform"),
        "com.oppo.instant.local.service" => Some("android_component_name_quick_app_service"),
        "com.nearme.instant.card" => Some("android_component_name_quick_app_card"),
        "com.hihonor.quickengine" => Some("android_component_name_honor_quick_engine"),
        "com.hihonor.quickgame" => Some("android_component_name_honor_quick_game"),
        "com.honor.quickgamecenter" => Some("android_component_name_honor_game_center"),
        "com.huawei.fastapp" => Some("android_component_name_huawei_quick_app"),
        "com.miui.hybrid" => Some("android_component_name_xiaomi_quick_app_framework"),
        "com.miui.hybrid.accessory" => Some("android_component_name_xiaomi_quick_app_accessory"),
        "com.vivo.hybrid" => Some("android_component_name_vivo_quick_app_service"),
        _ => None,
    };
    key.map(|key| crate::language::text(language, key).to_owned())
        .unwrap_or_else(|| component.package_name.clone())
}

fn component_kind_label(
    kind: AndroidCleanupComponentKind,
    language: crate::language::Language,
) -> &'static str {
    crate::language::text(
        language,
        match kind {
            AndroidCleanupComponentKind::SystemAds => "android_cleanup_kind_system_ads",
            AndroidCleanupComponentKind::QuickApp => "android_cleanup_kind_quick_app",
        },
    )
}

fn component_state_label(
    state: AndroidObservedState,
    language: crate::language::Language,
) -> &'static str {
    crate::language::text(
        language,
        match state {
            AndroidObservedState::Enabled => "android_cleanup_state_enabled",
            AndroidObservedState::Suspended => "android_cleanup_state_suspended",
            AndroidObservedState::Disabled => "android_cleanup_state_disabled",
            AndroidObservedState::Unknown => "android_cleanup_state_unknown",
        },
    )
}

fn component_running_label(
    running: Option<bool>,
    language: crate::language::Language,
) -> &'static str {
    crate::language::text(
        language,
        match running {
            Some(true) => "android_cleanup_running_yes",
            Some(false) => "android_cleanup_running_no",
            None => "android_cleanup_running_unknown",
        },
    )
}
