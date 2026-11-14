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

    pub(super) fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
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
                self.error = Some(
                    crate::language::text(language, "app_privacy_scan_stopped_unexpectedly").into(),
                );
            }
            Err(mpsc::TryRecvError::Empty) => {
                context.request_repaint_after(Duration::from_millis(150));
            }
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        host_busy: bool,
        language: crate::language::Language,
    ) {
        let text = |key| crate::language::text(language, key);
        self.poll(ui.ctx(), language);
        let busy = host_busy || self.is_busy();
        ui.label(text("app_privacy_description"));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!busy, egui::Button::new(text("app_privacy_scan")))
                .clicked()
            {
                self.start_scan();
            }
            if self.is_busy() {
                crate::loading(ui, text("app_privacy_loading"));
            }
        });
        if host_busy {
            ui.colored_label(app_material::warning(), text("app_privacy_busy_advisory"));
        }
        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }

        let Some(report) = self.report.clone() else {
            if !self.is_busy() && self.error.is_none() {
                ui.label(text("app_privacy_scan_prompt"));
            }
            return;
        };

        let partial = report
            .capabilities
            .iter()
            .any(|item| item.status != KuduPrivacyCapabilityStatus::Available || item.truncated);
        ui.small(
            text("app_privacy_account_scanned")
                .replace(
                    "{account}",
                    if report.account.is_empty() {
                        text("app_privacy_unknown")
                    } else {
                        &report.account
                    },
                )
                .replace(
                    "{scanned}",
                    &crate::memory_automation::format_timestamp(report.scanned_at_unix_ms),
                ),
        );
        if partial {
            ui.colored_label(
                app_material::warning(),
                text("app_privacy_partial_advisory"),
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
                    ui.label(RichText::new(capability_label(language, capability)).strong());
                    ui.label(
                        text("app_privacy_capability_summary")
                            .replace("{count}", &count.to_string())
                            .replace(
                                "{user}",
                                consent_label(language, summary.map(|item| item.user_consent)),
                            )
                            .replace(
                                "{desktop}",
                                consent_label(language, summary.map(|item| item.desktop_consent)),
                            )
                            .replace(
                                "{device}",
                                consent_label(language, summary.map(|item| item.device_consent)),
                            ),
                    );
                    if summary
                        .is_some_and(|item| item.status != KuduPrivacyCapabilityStatus::Available)
                    {
                        ui.small(status_label(language, summary.map(|item| item.status)));
                    }
                    if ui
                        .add_enabled(!busy, egui::Button::new(text("app_privacy_open_settings")))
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
                .selected_text(capability_filter_label(language, self.capability))
                .show_ui(ui, |ui| {
                    for (capability, key) in [
                        (None, "app_privacy_capability_all"),
                        (
                            Some(KuduPrivacyCapability::Webcam),
                            "app_privacy_capability_camera",
                        ),
                        (
                            Some(KuduPrivacyCapability::Microphone),
                            "app_privacy_capability_microphone",
                        ),
                        (
                            Some(KuduPrivacyCapability::Location),
                            "app_privacy_capability_location",
                        ),
                    ] {
                        if ui
                            .selectable_value(&mut self.capability, capability, text(key))
                            .changed()
                        {
                            self.visible_records = PAGE_SIZE;
                        }
                    }
                });
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text(text("app_privacy_search_hint"))
                    .desired_width(220.0),
            );
            if ui
                .checkbox(&mut self.recent_only, text("app_privacy_recent_only"))
                .changed()
            {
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
        ui.small(
            text("app_privacy_showing_records")
                .replace(
                    "{shown}",
                    &self.visible_records.min(filtered.len()).to_string(),
                )
                .replace("{total}", &filtered.len().to_string()),
        );
        if filtered.is_empty() {
            ui.label(if report.records.is_empty() {
                text("app_privacy_no_history")
            } else {
                text("app_privacy_no_matches")
            });
            return;
        }
        egui::ScrollArea::vertical()
            .max_height(360.0)
            .show(ui, |ui| {
                for record in filtered.iter().take(self.visible_records) {
                    show_record(ui, theme, record, language);
                }
                if filtered.len() > self.visible_records
                    && ui.button(text("app_privacy_load_more")).clicked()
                {
                    self.visible_records = self.visible_records.saturating_add(PAGE_SIZE);
                }
            });
        ui.small(text("app_privacy_footer"));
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

fn show_record(
    ui: &mut egui::Ui,
    theme: ThemeMode,
    record: &KuduPrivacyRecord,
    language: crate::language::Language,
) {
    let text = |key| crate::language::text(language, key);
    crate::material_card(ui, theme, |ui| {
        ui.label(RichText::new(&record.name).strong());
        ui.label(&record.identity);
        ui.small(format!(
            "{} · {} · {} {}",
            capability_label(language, record.capability),
            record_kind_label(language, record.kind),
            text("app_privacy_consent"),
            consent_label(language, Some(record.consent))
        ));
        ui.small(format!(
            "{} · {} · {} {}",
            text("app_privacy_last_access"),
            format_timestamp(language, record.last_access_unix_ms),
            text("app_privacy_last_end"),
            format_timestamp(language, record.last_end_unix_ms)
        ));
        ui.small(text("app_privacy_usage").replace("{}", usage_label(language, record.usage)));
    });
}

fn capability_label(
    language: crate::language::Language,
    capability: KuduPrivacyCapability,
) -> &'static str {
    match capability {
        KuduPrivacyCapability::Webcam => {
            crate::language::text(language, "app_privacy_capability_camera")
        }
        KuduPrivacyCapability::Microphone => {
            crate::language::text(language, "app_privacy_capability_microphone")
        }
        KuduPrivacyCapability::Location => {
            crate::language::text(language, "app_privacy_capability_location")
        }
    }
}

fn capability_filter_label(
    language: crate::language::Language,
    capability: Option<KuduPrivacyCapability>,
) -> &'static str {
    capability.map_or_else(
        || crate::language::text(language, "app_privacy_capability_all"),
        |capability| capability_label(language, capability),
    )
}

fn consent_label(
    language: crate::language::Language,
    consent: Option<KuduPrivacyConsent>,
) -> &'static str {
    match consent.unwrap_or_default() {
        KuduPrivacyConsent::Allow => crate::language::text(language, "app_privacy_consent_allowed"),
        KuduPrivacyConsent::Deny => crate::language::text(language, "app_privacy_consent_denied"),
        KuduPrivacyConsent::Prompt => crate::language::text(language, "app_privacy_consent_prompt"),
        KuduPrivacyConsent::Unknown => crate::language::text(language, "app_privacy_unknown"),
    }
}

fn status_label(
    language: crate::language::Language,
    status: Option<KuduPrivacyCapabilityStatus>,
) -> &'static str {
    match status.unwrap_or_default() {
        KuduPrivacyCapabilityStatus::Available => {
            crate::language::text(language, "app_privacy_status_available")
        }
        KuduPrivacyCapabilityStatus::Missing => {
            crate::language::text(language, "app_privacy_status_missing")
        }
        KuduPrivacyCapabilityStatus::Partial => {
            crate::language::text(language, "app_privacy_status_partial")
        }
        KuduPrivacyCapabilityStatus::Unavailable => {
            crate::language::text(language, "app_privacy_status_unavailable")
        }
    }
}

fn record_kind_label(
    language: crate::language::Language,
    kind: KuduPrivacyRecordKind,
) -> &'static str {
    match kind {
        KuduPrivacyRecordKind::Desktop => {
            crate::language::text(language, "app_privacy_kind_desktop")
        }
        KuduPrivacyRecordKind::Packaged => {
            crate::language::text(language, "app_privacy_kind_packaged")
        }
    }
}

fn usage_label(language: crate::language::Language, usage: KuduPrivacyUsage) -> &'static str {
    match usage {
        KuduPrivacyUsage::Recorded => crate::language::text(language, "app_privacy_usage_ended"),
        KuduPrivacyUsage::Unfinished => {
            crate::language::text(language, "app_privacy_usage_unfinished")
        }
        KuduPrivacyUsage::Unknown => crate::language::text(language, "app_privacy_unknown"),
    }
}

fn format_timestamp(language: crate::language::Language, unix_ms: Option<u64>) -> String {
    unix_ms.map_or_else(
        || crate::language::text(language, "app_privacy_no_record").to_owned(),
        crate::memory_automation::format_timestamp,
    )
}
