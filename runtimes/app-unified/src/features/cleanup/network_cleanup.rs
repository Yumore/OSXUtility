use crate::language::Language;
use app_core::kudu_network_cleanup::{
    DnsAdapterConfiguration, DnsBenchmarkResult, DnsProbeOutcome, KuduNetworkCleanupProvider,
    NetworkCleanupItem, NetworkCleanupKind, NetworkCleanupResult, NetworkCleanupScan,
};
use app_material::ThemeMode;
use eframe::egui;
use std::collections::BTreeSet;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Operation {
    Scan,
    Clean,
    DnsBenchmark,
}

enum WorkerMessage {
    Scan(Result<NetworkCleanupScan, String>),
    Clean {
        result: Result<NetworkCleanupResult, String>,
        refreshed_scan: Option<Result<NetworkCleanupScan, String>>,
    },
    DnsBenchmark(Result<DnsBenchmarkResult, String>),
}

pub(super) struct KuduNetworkCleanupPanel {
    provider: Arc<dyn KuduNetworkCleanupProvider>,
    scan: Option<NetworkCleanupScan>,
    selected: BTreeSet<String>,
    confirmed: bool,
    result: Option<NetworkCleanupResult>,
    dns_benchmark: Option<DnsBenchmarkResult>,
    error: Option<String>,
    operation: Option<Operation>,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    history_events: Vec<(String, String, String)>,
    entry_scan_started: bool,
}

impl KuduNetworkCleanupPanel {
    pub(super) fn new(provider: Arc<dyn KuduNetworkCleanupProvider>) -> Self {
        Self {
            provider,
            scan: None,
            selected: BTreeSet::new(),
            confirmed: false,
            result: None,
            dns_benchmark: None,
            error: None,
            operation: None,
            receiver: None,
            history_events: Vec::new(),
            entry_scan_started: false,
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.operation.is_some()
    }

    pub(super) fn take_history_event(&mut self) -> Option<(String, String, String)> {
        if self.history_events.is_empty() {
            None
        } else {
            Some(self.history_events.remove(0))
        }
    }

    pub(super) fn poll(&mut self, context: &egui::Context, language: Language) {
        let text = |key| crate::language::text(language, key);
        let received = self.receiver.as_ref().map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(WorkerMessage::Scan(Ok(scan)))) => {
                let item_count = scan.items.len();
                let warning_count = scan.warnings.len();
                self.selected = selection_for_scan(&scan, true);
                self.scan = Some(scan);
                self.receiver = None;
                self.operation = None;
                self.error = None;
                self.result = None;
                self.history_events.push((
                    text("network_cleanup_automation_target").to_owned(),
                    text("network_cleanup_action_scan").to_owned(),
                    text("network_cleanup_event_scan_complete")
                        .replace("{items}", &item_count.to_string())
                        .replace("{warnings}", &warning_count.to_string()),
                ));
            }
            Some(Ok(WorkerMessage::Scan(Err(error)))) => {
                self.receiver = None;
                self.operation = None;
                self.error = Some(error);
                self.history_events.push((
                    text("network_cleanup_automation_target").to_owned(),
                    text("network_cleanup_action_scan").to_owned(),
                    text("network_cleanup_event_scan_failed").to_owned(),
                ));
            }
            Some(Ok(WorkerMessage::Clean {
                result: Ok(result),
                refreshed_scan,
            })) => {
                self.receiver = None;
                self.operation = None;
                self.selected.clear();
                self.confirmed = false;
                self.history_events.push((
                    text("network_cleanup_automation_target").to_owned(),
                    text("network_cleanup_action_clean").to_owned(),
                    text("network_cleanup_event_clean_complete")
                        .replace("{cleaned}", &result.cleaned.to_string())
                        .replace("{failed}", &result.failed.to_string()),
                ));
                self.result = Some(result);
                match refreshed_scan {
                    Some(Ok(scan)) => {
                        self.selected = selection_for_scan(&scan, false);
                        self.scan = Some(scan);
                        self.error = None;
                    }
                    Some(Err(error)) => {
                        self.error = Some(
                            text("network_cleanup_refresh_failed").replace("{detail}", &error),
                        );
                    }
                    None => {}
                }
            }
            Some(Ok(WorkerMessage::Clean {
                result: Err(error), ..
            })) => {
                self.receiver = None;
                self.operation = None;
                self.error = Some(error);
                self.history_events.push((
                    text("network_cleanup_automation_target").to_owned(),
                    text("network_cleanup_action_clean").to_owned(),
                    text("network_cleanup_event_clean_failed").to_owned(),
                ));
            }
            Some(Ok(WorkerMessage::DnsBenchmark(Ok(result)))) => {
                self.receiver = None;
                self.operation = None;
                let connected = result
                    .probes
                    .iter()
                    .filter(|probe| probe.outcome == DnsProbeOutcome::Connected)
                    .count();
                self.history_events.push((
                    text("network_cleanup_automation_target").to_owned(),
                    text("network_cleanup_action_dns_test").to_owned(),
                    text("network_cleanup_event_dns_complete")
                        .replace("{connected}", &connected.to_string())
                        .replace("{total}", &result.probes.len().to_string()),
                ));
                self.dns_benchmark = Some(result);
                self.error = None;
            }
            Some(Ok(WorkerMessage::DnsBenchmark(Err(error)))) => {
                self.receiver = None;
                self.operation = None;
                self.error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                let (action_key, error_key) = match self.operation {
                    Some(Operation::Scan) => (
                        "network_cleanup_action_scan",
                        "network_cleanup_scan_worker_exited",
                    ),
                    Some(Operation::Clean) => (
                        "network_cleanup_action_clean",
                        "network_cleanup_clean_worker_exited",
                    ),
                    Some(Operation::DnsBenchmark) => (
                        "network_cleanup_action_dns_test",
                        "network_cleanup_dns_worker_exited",
                    ),
                    None => return,
                };
                self.receiver = None;
                self.operation = None;
                let action = text(action_key).to_owned();
                let error = text(error_key).to_owned();
                self.error = Some(error.clone());
                self.history_events.push((
                    text("network_cleanup_automation_target").to_owned(),
                    action,
                    error,
                ));
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    pub(super) fn render(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        other_operations_busy: bool,
    ) {
        if !self.entry_scan_started && !other_operations_busy {
            self.entry_scan_started = true;
            self.start_scan();
        }
        let controls_busy = self.is_busy() || other_operations_busy;
        let text = |key| crate::language::text(language, key);
        ui.heading(text("network_cleanup_title"));
        ui.label(text("network_cleanup_description"));
        ui.weak(text("network_cleanup_background_note"));
        ui.horizontal(|ui| {
            let label = if self.scan.is_some() {
                text("network_cleanup_rescan")
            } else {
                text("network_cleanup_scan")
            };
            if ui
                .add_enabled(!controls_busy, egui::Button::new(label))
                .clicked()
            {
                self.start_scan();
            }
            if !self.selected.is_empty() {
                ui.label(
                    text("network_cleanup_selected_count")
                        .replace("{count}", &self.selected.len().to_string()),
                );
            }
        });

        match self.operation {
            Some(Operation::Scan) => show_loading(ui, text("network_cleanup_loading_scan")),
            Some(Operation::Clean) => show_loading(ui, text("network_cleanup_loading_clean")),
            Some(Operation::DnsBenchmark) => {
                show_loading(ui, text("network_cleanup_loading_dns_test"))
            }
            None => {}
        }
        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }

        if let Some(scan) = self.scan.clone() {
            for warning in &scan.warnings {
                ui.colored_label(
                    app_material::warning(),
                    localize_network_diagnostic(language, warning),
                );
            }
            render_dns_configuration(ui, theme, language, &scan.dns_configuration);
            if ui
                .add_enabled(
                    !controls_busy,
                    egui::Button::new(text("network_cleanup_dns_test_button")),
                )
                .clicked()
            {
                self.start_dns_benchmark();
            }
            ui.weak(text("network_cleanup_dns_test_note"));
            if let Some(result) = &self.dns_benchmark {
                render_dns_benchmark(ui, theme, language, result);
            }
            if scan.items.is_empty() {
                ui.label(text("network_cleanup_empty"));
            }
            egui::ScrollArea::vertical()
                .max_height(280.0)
                .show(ui, |ui| {
                    for item in &scan.items {
                        self.render_item(ui, theme, language, item, controls_busy);
                    }
                });
            if !self.selected.is_empty() {
                ui.separator();
                ui.add_enabled_ui(!controls_busy, |ui| {
                    ui.checkbox(&mut self.confirmed, text("network_cleanup_confirmation"));
                });
                if ui
                    .add_enabled(
                        !controls_busy && self.confirmed,
                        egui::Button::new(text("network_cleanup_clean_button")),
                    )
                    .clicked()
                {
                    self.start_clean();
                }
            }
        }

        if let Some(result) = &self.result {
            ui.separator();
            ui.label(
                text("network_cleanup_result_summary")
                    .replace("{cleaned}", &result.cleaned.to_string())
                    .replace("{failed}", &result.failed.to_string()),
            );
            egui::ScrollArea::vertical()
                .max_height(140.0)
                .show(ui, |ui| {
                    for detail in &result.details {
                        ui.label(detail);
                    }
                });
        }
    }

    fn render_item(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        item: &NetworkCleanupItem,
        busy: bool,
    ) {
        let mut selected = self.selected.contains(&item.id);
        let label = match item.kind {
            NetworkCleanupKind::DnsCache => {
                crate::language::text(language, "network_cleanup_item_dns_label")
            }
            NetworkCleanupKind::ArpCache => {
                crate::language::text(language, "network_cleanup_item_arp_label")
            }
            NetworkCleanupKind::WifiProfile | NetworkCleanupKind::NetworkHistory => &item.label,
        };
        let detail = localize_item_detail(language, item);
        crate::material_card(ui, theme, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!busy, egui::Checkbox::new(&mut selected, ""))
                    .changed()
                {
                    if selected {
                        self.selected.insert(item.id.clone());
                    } else {
                        self.selected.remove(&item.id);
                    }
                    self.confirmed = false;
                }
                ui.vertical(|ui| {
                    ui.strong(format!(
                        "{} · {}",
                        category_label(language, item.kind),
                        label
                    ));
                    ui.label(detail);
                });
            });
        });
    }

    fn start_scan(&mut self) {
        if self.is_busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(WorkerMessage::Scan(provider.scan()));
        });
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Scan);
        self.scan = None;
        self.error = None;
        self.result = None;
        self.dns_benchmark = None;
        self.selected.clear();
        self.confirmed = false;
    }

    fn start_clean(&mut self) {
        if self.is_busy() || !self.confirmed || self.selected.is_empty() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let selected = self.selected.iter().cloned().collect::<Vec<_>>();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = provider.clean(&selected);
            let refreshed_scan = result.as_ref().ok().map(|_| provider.scan());
            let _ = sender.send(WorkerMessage::Clean {
                result,
                refreshed_scan,
            });
        });
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Clean);
        self.scan = None;
        self.selected.clear();
        self.confirmed = false;
        self.error = None;
        self.result = None;
    }

    fn start_dns_benchmark(&mut self) {
        if self.is_busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(WorkerMessage::DnsBenchmark(provider.benchmark_dns()));
        });
        self.receiver = Some(receiver);
        self.operation = Some(Operation::DnsBenchmark);
        self.error = None;
        self.dns_benchmark = None;
    }
}

fn show_loading(ui: &mut egui::Ui, message: &str) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(message);
    });
}

fn render_dns_benchmark(
    ui: &mut egui::Ui,
    theme: ThemeMode,
    language: Language,
    result: &DnsBenchmarkResult,
) {
    let text = |key| crate::language::text(language, key);
    crate::material_card(ui, theme, |ui| {
        ui.strong(text("network_cleanup_dns_result_title"));
        let fastest = result
            .probes
            .iter()
            .filter(|probe| probe.outcome == DnsProbeOutcome::Connected)
            .min_by_key(|probe| probe.connect_time_ms);
        if let Some(fastest) = fastest {
            ui.label(
                text("network_cleanup_dns_fastest")
                    .replace("{provider}", &fastest.provider)
                    .replace(
                        "{ms}",
                        &fastest.connect_time_ms.unwrap_or_default().to_string(),
                    ),
            );
        } else {
            ui.label(text("network_cleanup_dns_no_connection"));
        }
        for probe in &result.probes {
            let status = match probe.outcome {
                DnsProbeOutcome::Connected => {
                    format!("{} ms", probe.connect_time_ms.unwrap_or_default())
                }
                DnsProbeOutcome::TimedOut => text("network_cleanup_dns_timed_out").to_owned(),
                DnsProbeOutcome::Failed => text("network_cleanup_dns_connection_failed").to_owned(),
            };
            ui.label(format!(
                "{} · {} · {}",
                probe.provider, probe.server, status
            ));
        }
    });
}

fn render_dns_configuration(
    ui: &mut egui::Ui,
    theme: ThemeMode,
    language: Language,
    configuration: &[DnsAdapterConfiguration],
) {
    let text = |key| crate::language::text(language, key);
    crate::material_card(ui, theme, |ui| {
        ui.strong(text("network_cleanup_dns_configuration_title"));
        if configuration.is_empty() {
            ui.label(text("network_cleanup_dns_configuration_empty"));
            return;
        }
        for adapter in configuration {
            ui.horizontal_wrapped(|ui| {
                ui.label(&adapter.interface_name);
                ui.weak(adapter.servers.join(" · "));
            });
        }
    });
}

fn category_label(language: Language, kind: NetworkCleanupKind) -> &'static str {
    match kind {
        NetworkCleanupKind::DnsCache => {
            crate::language::text(language, "network_cleanup_category_dns")
        }
        NetworkCleanupKind::WifiProfile => {
            crate::language::text(language, "network_cleanup_category_wifi")
        }
        NetworkCleanupKind::ArpCache => {
            crate::language::text(language, "network_cleanup_category_arp")
        }
        NetworkCleanupKind::NetworkHistory => {
            crate::language::text(language, "network_cleanup_category_history")
        }
    }
}

fn localize_item_detail(language: Language, item: &NetworkCleanupItem) -> String {
    let text = |key| crate::language::text(language, key);
    match item.kind {
        NetworkCleanupKind::DnsCache => item
            .detail
            .split_once(" cached entries")
            .map(|(count, _)| text("network_cleanup_detail_dns").replace("{count}", count))
            .unwrap_or_else(|| item.detail.clone()),
        NetworkCleanupKind::ArpCache => item
            .detail
            .split_once(" entries")
            .map(|(count, _)| text("network_cleanup_detail_arp").replace("{count}", count))
            .unwrap_or_else(|| item.detail.clone()),
        NetworkCleanupKind::WifiProfile if item.detail == "Wi-Fi profile" => {
            text("network_cleanup_detail_wifi").to_owned()
        }
        NetworkCleanupKind::NetworkHistory => item
            .detail
            .strip_prefix("Saved network profile · ")
            .map(|guid| text("network_cleanup_detail_history").replace("{id}", guid))
            .unwrap_or_else(|| item.detail.clone()),
        _ => item.detail.clone(),
    }
}

fn localize_network_diagnostic(language: Language, message: &str) -> String {
    let text = |key| crate::language::text(language, key);
    for (prefix, key) in [
        (
            "无法读取当前 DNS 服务配置：",
            "network_cleanup_warning_dns_configuration",
        ),
        (
            "无法确定 DNS 缓存条目数：",
            "network_cleanup_warning_dns_count",
        ),
        (
            "无法读取 DNS 缓存：",
            "network_cleanup_warning_dns_cache_detail",
        ),
        (
            "无法读取 Wi-Fi 配置：",
            "network_cleanup_warning_wifi_detail",
        ),
        ("无法读取 ARP 缓存：", "network_cleanup_warning_arp_detail"),
        (
            "无法读取 Windows 网络历史记录：",
            "network_cleanup_warning_history_detail",
        ),
    ] {
        if let Some(detail) = message.strip_prefix(prefix) {
            return text(key).replace("{detail}", detail);
        }
    }
    let key = match message {
        "读取 DNS 缓存失败。" => "network_cleanup_warning_dns_cache",
        "读取 Wi-Fi 配置失败。" => "network_cleanup_warning_wifi",
        "读取 ARP 缓存失败。" => "network_cleanup_warning_arp",
        "读取 Windows 网络历史记录失败。" => "network_cleanup_warning_history",
        _ => return message.to_owned(),
    };
    text(key).to_owned()
}

fn selection_for_scan(scan: &NetworkCleanupScan, select_defaults: bool) -> BTreeSet<String> {
    if select_defaults {
        scan.items
            .iter()
            .filter(|item| item.selected_by_default)
            .map(|item| item.id.clone())
            .collect()
    } else {
        BTreeSet::new()
    }
}
