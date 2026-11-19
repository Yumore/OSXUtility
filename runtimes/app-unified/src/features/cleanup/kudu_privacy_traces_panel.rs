use app_core::cancellation::CancellationToken;
use app_core::kudu_privacy_trace_clean_result::KuduPrivacyTraceCleanResult;
use app_core::kudu_privacy_trace_kind::KuduPrivacyTraceKind;
use app_core::kudu_privacy_trace_provider::KuduPrivacyTraceProvider;
use app_core::kudu_privacy_trace_scan::KuduPrivacyTraceScan;
#[cfg(unix)]
use app_platform_posix::PosixKuduPrivacyTraces;
use eframe::egui;
use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

pub(super) struct KuduPrivacyTracesPanel {
    provider: Arc<dyn KuduPrivacyTraceProvider>,
    scan: Option<KuduPrivacyTraceScan>,
    scan_receiver: Option<Receiver<Result<KuduPrivacyTraceScan, String>>>,
    clean_receiver: Option<Receiver<Result<KuduPrivacyTraceCleanResult, String>>>,
    cancellation: CancellationToken,
    selected: HashSet<String>,
    confirmed: bool,
    message: Option<PanelMessage>,
}

enum PanelMessage {
    ScanFailed,
    ScanCancelled,
    CleanFailed,
    CleanFinished(KuduPrivacyTraceCleanResult),
}

impl Default for KuduPrivacyTracesPanel {
    fn default() -> Self {
        #[cfg(unix)]
        let provider: Arc<dyn KuduPrivacyTraceProvider> = Arc::new(PosixKuduPrivacyTraces::new());
        #[cfg(windows)]
        let provider: Arc<dyn KuduPrivacyTraceProvider> =
            Arc::new(app_platform_windows::WindowsKuduPrivacyTraces::new());
        Self {
            provider,
            scan: None,
            scan_receiver: None,
            clean_receiver: None,
            cancellation: CancellationToken::default(),
            selected: HashSet::new(),
            confirmed: false,
            message: None,
        }
    }
}

impl KuduPrivacyTracesPanel {
    pub(super) fn is_busy(&self) -> bool {
        self.scan_receiver.is_some() || self.clean_receiver.is_some()
    }

    pub(super) fn poll(&mut self, context: &egui::Context) {
        let scan_update = self
            .scan_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match scan_update {
            Some(Ok(result)) => {
                self.scan_receiver = None;
                match result {
                    Ok(scan) => {
                        self.selected.clear();
                        self.confirmed = false;
                        self.message = None;
                        self.scan = Some(scan);
                    }
                    Err(error) if error == "Privacy trace scan was cancelled." => {
                        self.message = Some(PanelMessage::ScanCancelled);
                    }
                    Err(_) => self.message = Some(PanelMessage::ScanFailed),
                }
                context.request_repaint();
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.scan_receiver = None;
                self.message = Some(PanelMessage::ScanFailed);
                context.request_repaint();
            }
            Some(Err(TryRecvError::Empty)) | None => {}
        }
        let clean_update = self
            .clean_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match clean_update {
            Some(Ok(result)) => {
                self.clean_receiver = None;
                self.confirmed = false;
                match result {
                    Ok(result) => {
                        if let Some(scan) = &mut self.scan {
                            scan.candidates
                                .retain(|candidate| !result.removed_ids.contains(&candidate.id));
                        }
                        self.selected.clear();
                        self.message = Some(PanelMessage::CleanFinished(result));
                    }
                    Err(_) => self.message = Some(PanelMessage::CleanFailed),
                }
                context.request_repaint();
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.clean_receiver = None;
                self.confirmed = false;
                self.message = Some(PanelMessage::CleanFailed);
                context.request_repaint();
            }
            Some(Err(TryRecvError::Empty)) | None => {}
        }
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(150));
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        language: crate::language::Language,
        other_operations_busy: bool,
    ) {
        #[cfg(windows)]
        let (description_key, limitations_key) = (
            "kudu_privacy_trace_description_windows",
            "kudu_privacy_trace_limitations_windows",
        );
        #[cfg(not(windows))]
        let (description_key, limitations_key) = (
            "kudu_privacy_trace_description",
            "kudu_privacy_trace_limitations",
        );
        ui.label(crate::language::text(language, description_key));
        ui.small(crate::language::text(language, limitations_key));
        ui.horizontal(|ui| {
            let scan_label = if self.scan.is_some() {
                "kudu_privacy_trace_rescan"
            } else {
                "kudu_privacy_trace_scan"
            };
            if ui
                .add_enabled(
                    !self.is_busy() && !other_operations_busy && self.provider.is_supported(),
                    egui::Button::new(crate::language::text(language, scan_label)),
                )
                .clicked()
            {
                self.start_scan();
            }
            if ui
                .add_enabled(
                    self.is_busy(),
                    egui::Button::new(crate::language::text(language, "kudu_privacy_trace_cancel")),
                )
                .clicked()
            {
                self.cancellation.cancel();
            }
        });

        if !self.provider.is_supported() {
            ui.colored_label(
                app_material::warning(),
                crate::language::text(language, "kudu_privacy_trace_unsupported_platform"),
            );
        }
        if self.scan_receiver.is_some() {
            crate::loading(
                ui,
                crate::language::text(language, "kudu_privacy_trace_scanning"),
            );
        }
        if self.clean_receiver.is_some() {
            crate::loading(
                ui,
                crate::language::text(language, "kudu_privacy_trace_cleaning"),
            );
        }
        match self.message.as_ref() {
            Some(PanelMessage::ScanFailed | PanelMessage::CleanFailed) => {
                ui.colored_label(
                    app_material::error(),
                    crate::language::text(language, "kudu_privacy_trace_operation_failed"),
                );
            }
            Some(PanelMessage::ScanCancelled) => {
                ui.label(crate::language::text(
                    language,
                    "kudu_privacy_trace_scan_cancelled",
                ));
            }
            Some(PanelMessage::CleanFinished(result)) => {
                ui.label(crate::language::text_with_values(
                    language,
                    "kudu_privacy_trace_clean_summary",
                    &[
                        ("removed", result.removed_count.to_string()),
                        ("skipped", result.skipped_count.to_string()),
                    ],
                ));
            }
            None => {}
        }

        if let Some(scan) = &self.scan {
            for summary in &scan.read_only_summaries {
                ui.label(crate::language::text_with_values(
                    language,
                    "kudu_privacy_trace_read_only_summary",
                    &[
                        (
                            "kind",
                            crate::language::text(language, kind_language_key(summary.kind))
                                .to_owned(),
                        ),
                        ("count", summary.entry_count.to_string()),
                    ],
                ));
            }
            ui.label(crate::language::text_with_values(
                language,
                "kudu_privacy_trace_scan_count",
                &[("count", scan.candidates.len().to_string())],
            ));
            egui::ScrollArea::vertical()
                .id_salt("kudu_privacy_trace_candidates")
                .max_height(360.0)
                .show(ui, |ui| {
                    for (index, candidate) in scan.candidates.iter().enumerate() {
                        let kind = kind_language_key(candidate.kind);
                        let mut selected = self.selected.contains(&candidate.id);
                        let label = if let Some(entry_count) = candidate.entry_count {
                            crate::language::text_with_values(
                                language,
                                "kudu_privacy_trace_registry_candidate",
                                &[
                                    ("index", (index + 1).to_string()),
                                    ("kind", crate::language::text(language, kind).to_owned()),
                                    ("count", entry_count.to_string()),
                                ],
                            )
                        } else {
                            crate::language::text_with_values(
                                language,
                                "kudu_privacy_trace_candidate",
                                &[
                                    ("index", (index + 1).to_string()),
                                    ("kind", crate::language::text(language, kind).to_owned()),
                                    ("size", format_bytes(candidate.size_bytes)),
                                ],
                            )
                        };
                        let response = ui.checkbox(&mut selected, label);
                        if response.changed() {
                            self.confirmed = false;
                            if selected {
                                self.selected.insert(candidate.id.clone());
                            } else {
                                self.selected.remove(&candidate.id);
                            }
                        }
                    }
                });
            if scan.candidates.is_empty() {
                ui.label(crate::language::text(
                    language,
                    "kudu_privacy_trace_no_candidates",
                ));
            }
        }

        if !self.selected.is_empty() {
            ui.checkbox(
                &mut self.confirmed,
                crate::language::text(language, "kudu_privacy_trace_confirm"),
            );
            if ui
                .add_enabled(
                    self.confirmed
                        && !self.is_busy()
                        && !other_operations_busy
                        && self.provider.can_clean(),
                    egui::Button::new(crate::language::text(
                        language,
                        "kudu_privacy_trace_clean_selected",
                    )),
                )
                .clicked()
            {
                self.start_clean();
            }
        }
    }

    fn start_scan(&mut self) {
        let (sender, receiver) = mpsc::channel();
        self.cancellation = CancellationToken::default();
        self.selected.clear();
        self.confirmed = false;
        self.message = None;
        self.scan = None;
        let provider = Arc::clone(&self.provider);
        let cancellation = self.cancellation.clone();
        std::thread::spawn(move || {
            let _ = sender.send(provider.scan(&cancellation));
        });
        self.scan_receiver = Some(receiver);
    }

    fn start_clean(&mut self) {
        let Some(scan) = &self.scan else {
            return;
        };
        let scan_id = scan.scan_id.clone();
        let ids: Vec<String> = scan
            .candidates
            .iter()
            .filter(|candidate| self.selected.contains(&candidate.id))
            .map(|candidate| candidate.id.clone())
            .collect();
        if ids.is_empty() || !self.confirmed {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        self.cancellation = CancellationToken::default();
        let cancellation = self.cancellation.clone();
        let provider = Arc::clone(&self.provider);
        let confirmed = self.confirmed;
        std::thread::spawn(move || {
            let _ = sender.send(provider.clean_selected(&scan_id, &ids, confirmed, &cancellation));
        });
        self.message = None;
        self.clean_receiver = Some(receiver);
    }
}

fn kind_language_key(kind: KuduPrivacyTraceKind) -> &'static str {
    match kind {
        KuduPrivacyTraceKind::ShellHistory => "kudu_privacy_trace_kind_shell",
        KuduPrivacyTraceKind::GtkRecentFiles => "kudu_privacy_trace_kind_gtk",
        KuduPrivacyTraceKind::KdeRecentDocuments => "kudu_privacy_trace_kind_kde",
        KuduPrivacyTraceKind::MacRecentItems => "kudu_privacy_trace_kind_macos_recent",
        KuduPrivacyTraceKind::MacAppRecentDocuments => "kudu_privacy_trace_kind_macos_apps",
        KuduPrivacyTraceKind::MacQuarantineEventHistory => {
            "kudu_privacy_trace_kind_macos_quarantine"
        }
        KuduPrivacyTraceKind::WindowsRecentDocuments => {
            "kudu_privacy_trace_kind_windows_recent_documents"
        }
        KuduPrivacyTraceKind::WindowsRunHistory => "kudu_privacy_trace_kind_windows_run_history",
        KuduPrivacyTraceKind::WindowsTypedPaths => "kudu_privacy_trace_kind_windows_typed_paths",
        KuduPrivacyTraceKind::WindowsSearchHistory => {
            "kudu_privacy_trace_kind_windows_search_history"
        }
        KuduPrivacyTraceKind::WindowsOpenSaveHistory => "kudu_privacy_trace_kind_windows_open_save",
        KuduPrivacyTraceKind::WindowsOpenSaveFolders => {
            "kudu_privacy_trace_kind_windows_open_save_folders"
        }
        KuduPrivacyTraceKind::WindowsNetworkDriveHistory => {
            "kudu_privacy_trace_kind_windows_network_drive"
        }
        KuduPrivacyTraceKind::WindowsRemoteDesktopHistory => "kudu_privacy_trace_kind_windows_rdp",
    }
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}
