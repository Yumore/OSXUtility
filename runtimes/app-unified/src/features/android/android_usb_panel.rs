use app_core::cancellation::CancellationToken;
use app_platform_windows::WindowsAndroidUsbDriverInstaller;
use app_platform_windows::{AndroidUsbDevice, AndroidUsbDeviceHealth, WindowsAndroidUsbDevices};
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

const MAX_VISIBLE_DEVICES: usize = 128;

#[derive(Default)]
pub(crate) struct AndroidUsbPanel {
    provider: WindowsAndroidUsbDevices,
    driver_installer: Option<WindowsAndroidUsbDriverInstaller>,
    devices: Vec<AndroidUsbDevice>,
    selected_device: Option<usize>,
    pending: Option<Receiver<(u64, Result<Vec<AndroidUsbDevice>, &'static str>)>>,
    scan_cancellation: Option<CancellationToken>,
    preflight_pending: Option<Receiver<(u64, String, Result<PathBuf, &'static str>)>>,
    preflight_cancellation: Option<CancellationToken>,
    pending_preflight_identity: Option<(u64, String)>,
    page_visible: bool,
    scan_generation: u64,
    pending_scan_generation: Option<u64>,
    preflight_generation: u64,
    verified_inf_path: Option<PathBuf>,
    scanned: bool,
    error_key: Option<&'static str>,
    preflight_error_key: Option<&'static str>,
    history_event: Option<bool>,
    preflight_history_event: Option<bool>,
}

impl AndroidUsbPanel {
    pub(crate) fn new(app_root: PathBuf) -> Self {
        Self {
            driver_installer: Some(WindowsAndroidUsbDriverInstaller::new(
                app_root.join("downloads"),
            )),
            ..Self::default()
        }
    }

    pub(crate) fn poll(&mut self, context: &egui::Context) {
        self.poll_scan(context);
        self.poll_preflight(context);
    }

    fn poll_scan(&mut self, context: &egui::Context) {
        match self.pending.as_ref().map(Receiver::try_recv) {
            Some(Ok((generation, result))) => {
                self.history_event = Some(result.is_ok());
                if self.page_visible && generation == self.scan_generation {
                    match result {
                        Ok(devices) => {
                            self.devices = devices;
                            self.selected_device = None;
                            self.scanned = true;
                            self.error_key = None;
                        }
                        Err(error_key) => {
                            self.devices.clear();
                            self.selected_device = None;
                            self.scanned = true;
                            self.error_key = Some(error_key);
                        }
                    }
                }
                self.pending = None;
                self.scan_cancellation = None;
                self.pending_scan_generation = None;
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.history_event = Some(false);
                if self.page_visible && self.pending_scan_generation == Some(self.scan_generation) {
                    self.devices.clear();
                    self.selected_device = None;
                    self.scanned = true;
                    self.error_key = Some("android_error_usb_scan");
                }
                self.pending = None;
                self.scan_cancellation = None;
                self.pending_scan_generation = None;
            }
            Some(Err(TryRecvError::Empty)) => {
                context.request_repaint_after(std::time::Duration::from_millis(100));
            }
            None => {}
        }
    }

    fn poll_preflight(&mut self, context: &egui::Context) {
        let selected_instance_id = self.selected_device().map(|device| device.instance_id);
        match self.preflight_pending.as_ref().map(Receiver::try_recv) {
            Some(Ok((generation, instance_id, result))) => {
                self.preflight_history_event = Some(result.is_ok());
                if self.page_visible
                    && generation == self.preflight_generation
                    && selected_instance_id.as_deref() == Some(instance_id.as_str())
                {
                    match result {
                        Ok(path) => {
                            self.verified_inf_path = Some(path);
                            self.preflight_error_key = None;
                        }
                        Err(error_key) => {
                            self.verified_inf_path = None;
                            self.preflight_error_key = Some(error_key);
                        }
                    }
                }
                self.preflight_pending = None;
                self.preflight_cancellation = None;
                self.pending_preflight_identity = None;
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.preflight_history_event = Some(false);
                let pending_matches_page = self.pending_preflight_identity.as_ref().is_some_and(
                    |(generation, identity)| {
                        *generation == self.preflight_generation
                            && selected_instance_id.as_deref() == Some(identity.as_str())
                    },
                );
                if self.page_visible && pending_matches_page {
                    self.preflight_error_key = Some("android_error_usb_preflight_stopped");
                    self.verified_inf_path = None;
                }
                self.preflight_pending = None;
                self.preflight_cancellation = None;
                self.pending_preflight_identity = None;
            }
            Some(Err(TryRecvError::Empty)) => {
                context.request_repaint_after(std::time::Duration::from_millis(100));
            }
            None => {}
        }
    }

    pub(crate) fn clear_if_inactive(&mut self) {
        self.page_visible = false;
        self.scan_generation = self.scan_generation.wrapping_add(1);
        self.preflight_generation = self.preflight_generation.wrapping_add(1);
        if let Some(cancellation) = &self.scan_cancellation {
            cancellation.cancel();
        }
        if let Some(cancellation) = &self.preflight_cancellation {
            cancellation.cancel();
        }
        self.devices.clear();
        self.selected_device = None;
        self.scanned = false;
        self.error_key = None;
        self.verified_inf_path = None;
        self.preflight_error_key = None;
    }

    pub(crate) fn is_busy(&self) -> bool {
        self.pending.is_some() || self.preflight_pending.is_some()
    }

    pub(crate) fn take_history_event(&mut self) -> Option<bool> {
        self.history_event.take()
    }

    pub(crate) fn take_preflight_history_event(&mut self) -> Option<bool> {
        self.preflight_history_event.take()
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        language: crate::language::Language,
        can_operate: bool,
    ) {
        self.page_visible = true;
        ui.separator();
        ui.strong(crate::language::text(language, "android_usb_title"));
        ui.small(crate::language::text(language, "android_usb_privacy"));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    can_operate && !self.is_busy(),
                    egui::Button::new(crate::language::text(language, "android_usb_scan")),
                )
                .clicked()
            {
                self.start_scan();
            }
            if self.pending.is_some() {
                ui.spinner();
                ui.label(crate::language::text(language, "android_usb_scanning"));
                if ui
                    .button(crate::language::text(language, "android_cancel_task"))
                    .clicked()
                {
                    if let Some(cancellation) = &self.scan_cancellation {
                        cancellation.cancel();
                    }
                }
            }
        });

        if let Some(error_key) = self.error_key {
            ui.colored_label(
                app_material::warning(),
                crate::language::text(language, error_key),
            );
        } else if self.scanned && self.devices.is_empty() {
            ui.label(crate::language::text(language, "android_usb_empty"));
        }

        let previous_selection = self.selected_device;
        let visible_count = self.devices.len().min(MAX_VISIBLE_DEVICES);
        ui.add_enabled_ui(!self.is_busy(), |ui| {
            for index in 0..visible_count {
                let device = &self.devices[index];
                let label = format!(
                    "{} {} · {} · {}",
                    device.vendor_name,
                    index + 1,
                    health_label(language, &device.health),
                    if device.adb_interface_present {
                        crate::language::text(language, "android_usb_adb_present")
                    } else {
                        crate::language::text(language, "android_usb_adb_missing")
                    }
                );
                ui.selectable_value(&mut self.selected_device, Some(index), label);
            }
        });
        if previous_selection != self.selected_device {
            self.preflight_generation = self.preflight_generation.wrapping_add(1);
            self.verified_inf_path = None;
            self.preflight_error_key = None;
        }
        if self.devices.len() > MAX_VISIBLE_DEVICES {
            ui.small(crate::language::text(language, "android_usb_list_capped"));
        }

        if let Some(device) = self.selected_device() {
            ui.add_space(4.0);
            ui.label(format!(
                "{}: {}",
                crate::language::text(language, "android_usb_vendor"),
                device.vendor_name
            ));
            ui.horizontal_wrapped(|ui| {
                ui.hyperlink_to(
                    crate::language::text(language, "android_usb_vendor_source"),
                    &device.official_source_url,
                );
                ui.hyperlink_to(
                    crate::language::text(language, "android_usb_driver_page"),
                    &device.driver_page_url,
                );
            });
            ui.small(crate::language::text(
                language,
                if device.installation_supported {
                    "android_usb_signed_install_available"
                } else {
                    "android_usb_signed_install_unavailable"
                },
            ));
            ui.small(connection_hint(language, device));
            if device.vendor_id.eq_ignore_ascii_case("18D1") && device.installation_supported {
                ui.small(crate::language::text(
                    language,
                    "android_usb_google_preflight_scope",
                ));
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            can_operate && !self.is_busy() && self.verified_inf_path.is_none(),
                            egui::Button::new(crate::language::text(
                                language,
                                "android_usb_google_preflight",
                            )),
                        )
                        .clicked()
                    {
                        self.start_google_preflight(device.clone());
                    }
                    if self.preflight_pending.is_some() {
                        ui.spinner();
                        ui.label(crate::language::text(
                            language,
                            "android_usb_google_preflight_running",
                        ));
                        if ui
                            .button(crate::language::text(language, "android_cancel_task"))
                            .clicked()
                        {
                            if let Some(cancellation) = &self.preflight_cancellation {
                                cancellation.cancel();
                            }
                        }
                    }
                });
            }
            if self.verified_inf_path.is_some() {
                ui.colored_label(
                    app_material::success(),
                    crate::language::text(language, "android_usb_google_preflight_passed"),
                );
            }
            if let Some(error_key) = self.preflight_error_key {
                ui.colored_label(
                    app_material::warning(),
                    crate::language::text(language, error_key),
                );
            }
        }
    }

    pub(crate) fn selected_device(&self) -> Option<AndroidUsbDevice> {
        self.selected_device
            .and_then(|index| self.devices.get(index))
            .cloned()
    }

    fn start_scan(&mut self) {
        if self.is_busy() {
            return;
        }
        let provider = self.provider;
        self.scan_generation = self.scan_generation.wrapping_add(1);
        let generation = self.scan_generation;
        self.preflight_generation = self.preflight_generation.wrapping_add(1);
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = provider
                .scan_with_cancellation(&worker_cancellation)
                .map_err(|_| {
                    if worker_cancellation.is_cancelled() {
                        "android_error_usb_scan_cancelled"
                    } else {
                        "android_error_usb_scan"
                    }
                });
            let _ = sender.send((generation, result));
        });
        self.devices.clear();
        self.selected_device = None;
        self.scanned = false;
        self.error_key = None;
        self.verified_inf_path = None;
        self.preflight_error_key = None;
        self.pending = Some(receiver);
        self.scan_cancellation = Some(cancellation);
        self.pending_scan_generation = Some(generation);
    }

    fn start_google_preflight(&mut self, device: AndroidUsbDevice) {
        if self.is_busy()
            || !device.vendor_id.eq_ignore_ascii_case("18D1")
            || !device.installation_supported
        {
            return;
        }
        let Some(installer) = self.driver_installer.clone() else {
            self.preflight_error_key = Some("android_error_usb_preflight_unavailable");
            return;
        };
        self.preflight_generation = self.preflight_generation.wrapping_add(1);
        let generation = self.preflight_generation;
        let instance_id = device.instance_id.clone();
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = installer
                .download_google_official_package(&device, &worker_cancellation)
                .map_err(|_| {
                    if worker_cancellation.is_cancelled() {
                        "android_error_usb_preflight_cancelled"
                    } else {
                        "android_error_usb_preflight_failed"
                    }
                });
            let _ = sender.send((generation, instance_id, result));
        });
        self.preflight_pending = Some(receiver);
        self.preflight_cancellation = Some(cancellation);
        self.pending_preflight_identity = self
            .selected_device()
            .map(|selected| (generation, selected.instance_id));
        self.verified_inf_path = None;
        self.preflight_error_key = None;
    }
}

fn health_label(language: crate::language::Language, health: &AndroidUsbDeviceHealth) -> String {
    match health {
        AndroidUsbDeviceHealth::Working => {
            crate::language::text(language, "android_usb_health_working").to_owned()
        }
        AndroidUsbDeviceHealth::Problem(code) => format!(
            "{} {code}",
            crate::language::text(language, "android_usb_health_problem")
        ),
        AndroidUsbDeviceHealth::Unknown => {
            crate::language::text(language, "android_usb_health_unknown").to_owned()
        }
    }
}

fn connection_hint(language: crate::language::Language, device: &AndroidUsbDevice) -> &'static str {
    let key = if device.adb_interface_present {
        match &device.health {
            AndroidUsbDeviceHealth::Problem(_) => "android_usb_hint_interface_problem",
            _ => "android_usb_hint_interface_ready",
        }
    } else if device.vendor_id.eq_ignore_ascii_case("12D1") {
        "android_usb_hint_huawei"
    } else if device.vendor_id.eq_ignore_ascii_case("339B") {
        "android_usb_hint_honor"
    } else if device.vendor_id.eq_ignore_ascii_case("04E8") {
        "android_usb_hint_samsung"
    } else {
        "android_usb_hint_generic"
    };
    crate::language::text(language, key)
}
