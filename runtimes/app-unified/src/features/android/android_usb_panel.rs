use app_core::cancellation::CancellationToken;
use app_platform_windows::{AndroidUsbDevice, AndroidUsbDeviceHealth, WindowsAndroidUsbDevices};
use eframe::egui;
use std::sync::mpsc::{self, Receiver, TryRecvError};

const MAX_VISIBLE_DEVICES: usize = 128;

#[derive(Default)]
pub(crate) struct AndroidUsbPanel {
    provider: WindowsAndroidUsbDevices,
    devices: Vec<AndroidUsbDevice>,
    selected_device: Option<usize>,
    pending: Option<Receiver<(u64, Result<Vec<AndroidUsbDevice>, &'static str>)>>,
    cancellation: Option<CancellationToken>,
    page_visible: bool,
    scan_generation: u64,
    pending_scan_generation: Option<u64>,
    scanned: bool,
    error_key: Option<&'static str>,
    history_event: Option<bool>,
}

impl AndroidUsbPanel {
    pub(crate) fn poll(&mut self, context: &egui::Context) {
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
                self.cancellation = None;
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
                self.cancellation = None;
                self.pending_scan_generation = None;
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
        if let Some(cancellation) = &self.cancellation {
            cancellation.cancel();
        }
        self.devices.clear();
        self.selected_device = None;
        self.scanned = false;
        self.error_key = None;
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
        can_scan: bool,
    ) {
        self.page_visible = true;
        ui.separator();
        ui.strong(crate::language::text(language, "android_usb_title"));
        ui.small(crate::language::text(language, "android_usb_privacy"));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    can_scan && !self.is_busy(),
                    egui::Button::new(crate::language::text(language, "android_usb_scan")),
                )
                .clicked()
            {
                self.start_scan();
            }
            if self.is_busy() {
                ui.spinner();
                ui.label(crate::language::text(language, "android_usb_scanning"));
                if ui
                    .button(crate::language::text(language, "android_cancel_task"))
                    .clicked()
                {
                    if let Some(cancellation) = &self.cancellation {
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

        let visible_count = self.devices.len().min(MAX_VISIBLE_DEVICES);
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
        self.pending = Some(receiver);
        self.cancellation = Some(cancellation);
        self.pending_scan_generation = Some(generation);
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
