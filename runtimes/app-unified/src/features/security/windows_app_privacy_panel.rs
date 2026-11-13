use app_core::kudu_app_privacy::{
    KuduAppPrivacyProvider, KuduAppPrivacyReport, KuduPrivacyCapability,
    KuduPrivacyCapabilityStatus, KuduPrivacyConsent, KuduPrivacyRecord, KuduPrivacyRecordKind,
    KuduPrivacyUsage,
};
use app_material::ThemeMode;
use eframe::egui::{self, RichText};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

const PAGE_SIZE: usize = 50;
const RECENT_WINDOW_MS: u64 = 30 * 24 * 60 * 60 * 1_000;

pub(super) struct WindowsAppPrivacyPanel {
    provider: Arc<dyn KuduAppPrivacyProvider>,
    receiver: Option<mpsc::Receiver<Result<KuduAppPrivacyReport, String>>>,
    report: Option<KuduAppPrivacyReport>,
    capability: Option<KuduPrivacyCapability>,
    search: String,
    recent_only: bool,
    visible_records: usize,
    error: Option<String>,
    open_settings_error: Option<String>,
}

impl WindowsAppPrivacyPanel {
    #[cfg(windows)]
    pub(super) fn new(provider: Arc<dyn KuduAppPrivacyProvider>) -> Self {
        Self {
            provider,
            receiver: None,
            report: None,
            capability: None,
            search: String::new(),
            recent_only: false,
            visible_records: PAGE_SIZE,
            error: None,
            open_settings_error: None,
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.receiver.is_some()
    }

    pub(super) fn poll(&mut self, context: &egui::Context) {
        let Some(receiver) = &self.receiver else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(report)) => {
                self.report = Some(report);
                self.receiver = None;
                self.error = None;
                self.visible_records = PAGE_SIZE;
            }
            Ok(Err(error)) => {
                self.receiver = None;
                self.error = Some(error);
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.receiver = None;
                self.error = Some("The Windows privacy history scan stopped unexpectedly.".into());
            }
            Err(mpsc::TryRecvError::Empty) => {
                context.request_repaint_after(Duration::from_millis(150));
            }
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, theme: ThemeMode, host_busy: bool) {
        self.poll(ui.ctx());
        let busy = host_busy || self.is_busy();
        ui.label("Read-only local Windows history for camera, microphone, and location access. This page does not change app permissions.");
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!busy, egui::Button::new("Scan app privacy history"))
                .clicked()
            {
                self.start_scan();
            }
            if self.is_busy() {
                crate::loading(ui, "Reading Windows app privacy history...");
            }
        });
        if host_busy {
            ui.colored_label(
                app_material::warning(),
                "Another system operation is running; the local scan is paused.",
            );
        }
        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }

        let Some(report) = self.report.clone() else {
            if !self.is_busy() && self.error.is_none() {
                ui.label("Start a scan to view local app privacy history.");
            }
            return;
        };

        let partial = report
            .capabilities
            .iter()
            .any(|item| item.status != KuduPrivacyCapabilityStatus::Available || item.truncated);
        ui.small(format!(
            "Account: {} · Scanned: {}",
            if report.account.is_empty() {
                "unknown"
            } else {
                &report.account
            },
            crate::memory_automation::format_timestamp(report.scanned_at_unix_ms)
        ));
        if partial {
            ui.colored_label(
                app_material::warning(),
                "Some capability records are unavailable or reached the read limit.",
            );
        }

        ui.horizontal_wrapped(|ui| {
            for capability in KuduPrivacyCapability::ALL {
                let summary = report
                    .capabilities
                    .iter()
                    .find(|item| item.capability == capability);
                let count = report
                    .records
                    .iter()
                    .filter(|record| record.capability == capability)
                    .count();
                crate::material_card(ui, theme, |ui| {
                    ui.label(RichText::new(capability_label(capability)).strong());
                    ui.label(format!(
                        "{count} record(s) · user {} · desktop {} · device {}",
                        consent_label(summary.map(|item| item.user_consent)),
                        consent_label(summary.map(|item| item.desktop_consent)),
                        consent_label(summary.map(|item| item.device_consent))
                    ));
                    if summary
                        .is_some_and(|item| item.status != KuduPrivacyCapabilityStatus::Available)
                    {
                        ui.small(status_label(summary.map(|item| item.status)));
                    }
                    if ui
                        .add_enabled(!busy, egui::Button::new("Open Windows Settings"))
                        .clicked()
                    {
                        self.open_settings_error = self.provider.open_settings(capability).err();
                    }
                });
            }
        });
        if let Some(error) = &self.open_settings_error {
            ui.colored_label(app_material::error(), error);
        }

        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("unified_windows_app_privacy_capability")
                .selected_text(capability_filter_label(self.capability))
                .show_ui(ui, |ui| {
                    for (capability, label) in [
                        (None, "All capabilities"),
                        (Some(KuduPrivacyCapability::Webcam), "Camera"),
                        (Some(KuduPrivacyCapability::Microphone), "Microphone"),
                        (Some(KuduPrivacyCapability::Location), "Location"),
                    ] {
                        if ui
                            .selectable_value(&mut self.capability, capability, label)
                            .changed()
                        {
                            self.visible_records = PAGE_SIZE;
                        }
                    }
                });
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Search app name or path")
                    .desired_width(220.0),
            );
            if ui.checkbox(&mut self.recent_only, "Last 30 days").changed() {
                self.visible_records = PAGE_SIZE;
            }
        });

        let cutoff = report.scanned_at_unix_ms.saturating_sub(RECENT_WINDOW_MS);
        let query = self.search.trim().to_lowercase();
        let filtered = report
            .records
            .iter()
            .filter(|record| {
                self.capability
                    .is_none_or(|capability| record.capability == capability)
                    && (!self.recent_only
                        || record
                            .last_use_unix_ms()
                            .is_some_and(|timestamp| timestamp >= cutoff))
                    && (query.is_empty()
                        || format!("{} {}", record.name, record.identity)
                            .to_lowercase()
                            .contains(&query))
            })
            .collect::<Vec<_>>();
        ui.small(format!(
            "Showing {} of {} records",
            self.visible_records.min(filtered.len()),
            filtered.len()
        ));
        if filtered.is_empty() {
            ui.label(if report.records.is_empty() {
                "No app privacy history was found."
            } else {
                "No records match the current filters."
            });
            return;
        }
        egui::ScrollArea::vertical()
            .max_height(360.0)
            .show(ui, |ui| {
                for record in filtered.iter().take(self.visible_records) {
                    show_record(ui, theme, record);
                }
                if filtered.len() > self.visible_records && ui.button("Load more").clicked() {
                    self.visible_records = self.visible_records.saturating_add(PAGE_SIZE);
                }
            });
        ui.small("These records come from Windows local privacy history. App permissions are not changed here.");
    }

    fn start_scan(&mut self) {
        if self.is_busy() {
            return;
        }
        self.error = None;
        self.open_settings_error = None;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        thread::spawn(move || {
            let _ = sender.send(provider.scan());
        });
    }
}

fn show_record(ui: &mut egui::Ui, theme: ThemeMode, record: &KuduPrivacyRecord) {
    crate::material_card(ui, theme, |ui| {
        ui.label(RichText::new(&record.name).strong());
        ui.label(&record.identity);
        ui.small(format!(
            "{} · {} · consent {}",
            capability_label(record.capability),
            match record.kind {
                KuduPrivacyRecordKind::Desktop => "Desktop app",
                KuduPrivacyRecordKind::Packaged => "Packaged app",
            },
            consent_label(Some(record.consent))
        ));
        ui.small(format!(
            "Last access: {} · Last end: {} · usage {}",
            format_timestamp(record.last_access_unix_ms),
            format_timestamp(record.last_end_unix_ms),
            match record.usage {
                KuduPrivacyUsage::Recorded => "ended",
                KuduPrivacyUsage::Unfinished => "unfinished",
                KuduPrivacyUsage::Unknown => "unknown",
            }
        ));
    });
}

fn capability_label(capability: KuduPrivacyCapability) -> &'static str {
    match capability {
        KuduPrivacyCapability::Webcam => "Camera",
        KuduPrivacyCapability::Microphone => "Microphone",
        KuduPrivacyCapability::Location => "Location",
    }
}

fn capability_filter_label(capability: Option<KuduPrivacyCapability>) -> &'static str {
    capability.map_or("All capabilities", capability_label)
}

fn consent_label(consent: Option<KuduPrivacyConsent>) -> &'static str {
    match consent.unwrap_or_default() {
        KuduPrivacyConsent::Allow => "allowed",
        KuduPrivacyConsent::Deny => "denied",
        KuduPrivacyConsent::Prompt => "prompt",
        KuduPrivacyConsent::Unknown => "unknown",
    }
}

fn status_label(status: Option<KuduPrivacyCapabilityStatus>) -> &'static str {
    match status.unwrap_or_default() {
        KuduPrivacyCapabilityStatus::Available => "Available",
        KuduPrivacyCapabilityStatus::Missing => "No local history store",
        KuduPrivacyCapabilityStatus::Partial => "Partially available",
        KuduPrivacyCapabilityStatus::Unavailable => "Unavailable",
    }
}

fn format_timestamp(unix_ms: Option<u64>) -> String {
    unix_ms.map_or_else(
        || "No record".to_owned(),
        crate::memory_automation::format_timestamp,
    )
}
