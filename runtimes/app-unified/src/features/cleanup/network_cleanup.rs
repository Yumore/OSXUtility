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

    pub(super) fn poll(&mut self, context: &egui::Context) {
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
                    "Windows network cleanup".to_owned(),
                    "Scan network data".to_owned(),
                    format!("Found {item_count} item(s); {warning_count} warning(s)."),
                ));
            }
            Some(Ok(WorkerMessage::Scan(Err(error)))) => {
                self.receiver = None;
                self.operation = None;
                self.error = Some(error);
                self.history_events.push((
                    "Windows network cleanup".to_owned(),
                    "Scan network data".to_owned(),
                    "The network data scan failed; review the Cleanup page.".to_owned(),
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
                    "Windows network cleanup".to_owned(),
                    "Clean selected network data".to_owned(),
                    format!(
                        "Cleaned {} item(s); {} item(s) failed.",
                        result.cleaned, result.failed
                    ),
                ));
                self.result = Some(result);
                match refreshed_scan {
                    Some(Ok(scan)) => {
                        self.selected = selection_for_scan(&scan, false);
                        self.scan = Some(scan);
                        self.error = None;
                    }
                    Some(Err(error)) => {
                        self.error = Some(format!(
                            "Cleanup completed, but refreshing the scan failed: {error}"
                        ));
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
                    "Windows network cleanup".to_owned(),
                    "Clean selected network data".to_owned(),
                    "The cleanup action failed; review the Cleanup page.".to_owned(),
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
                    "Windows network cleanup".to_owned(),
                    "Check DNS endpoint connectivity".to_owned(),
                    format!(
                        "{connected} of {} endpoint(s) connected.",
                        result.probes.len()
                    ),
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
                let (action, error) = match self.operation {
                    Some(Operation::Scan) => (
                        "Scan network data",
                        "The network cleanup scan exited unexpectedly.",
                    ),
                    Some(Operation::Clean) => (
                        "Clean selected network data",
                        "The network cleanup worker exited unexpectedly.",
                    ),
                    Some(Operation::DnsBenchmark) => (
                        "Check DNS endpoint connectivity",
                        "The DNS connectivity check exited unexpectedly.",
                    ),
                    None => return,
                };
                self.receiver = None;
                self.operation = None;
                self.error = Some(error.to_owned());
                self.history_events.push((
                    "Windows network cleanup".to_owned(),
                    action.to_owned(),
                    error.to_owned(),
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
        other_operations_busy: bool,
    ) {
        if !self.entry_scan_started && !other_operations_busy {
            self.entry_scan_started = true;
            self.start_scan();
        }
        let controls_busy = self.is_busy() || other_operations_busy;
        ui.heading("Windows network cleanup");
        ui.label("Review local DNS and ARP caches, saved Wi-Fi profiles, and Windows network history. DNS settings are read-only. Removing a Wi-Fi profile deletes its saved credentials; removing network history cannot be undone.");
        ui.weak("Provider actions run in the background and cannot be cancelled once started.");
        ui.horizontal(|ui| {
            let label = if self.scan.is_some() {
                "Rescan network data"
            } else {
                "Scan network data"
            };
            if ui
                .add_enabled(!controls_busy, egui::Button::new(label))
                .clicked()
            {
                self.start_scan();
            }
            if !self.selected.is_empty() {
                ui.label(format!("{} item(s) selected", self.selected.len()));
            }
        });

        match self.operation {
            Some(Operation::Scan) => show_loading(ui, "Scanning local network data…"),
            Some(Operation::Clean) => show_loading(ui, "Applying the selected network cleanup…"),
            Some(Operation::DnsBenchmark) => {
                show_loading(ui, "Checking DNS endpoint connectivity…")
            }
            None => {}
        }
        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }

        if let Some(scan) = self.scan.clone() {
            for warning in &scan.warnings {
                ui.colored_label(app_material::warning(), warning);
            }
            render_dns_configuration(ui, theme, &scan.dns_configuration);
            if ui
                .add_enabled(
                    !controls_busy,
                    egui::Button::new("Test Google / Cloudflare DNS connectivity"),
                )
                .clicked()
            {
                self.start_dns_benchmark();
            }
            ui.weak("Connects to Google 8.8.8.8 and Cloudflare 1.1.1.1 on TCP port 53 for up to 1.5 seconds each. It sends no DNS query and does not change or save DNS settings.");
            if let Some(result) = &self.dns_benchmark {
                render_dns_benchmark(ui, theme, result);
            }
            if scan.items.is_empty() {
                ui.label("No network data was found for cleanup.");
            }
            egui::ScrollArea::vertical()
                .max_height(280.0)
                .show(ui, |ui| {
                    for item in &scan.items {
                        self.render_item(ui, theme, item, controls_busy);
                    }
                });
            if !self.selected.is_empty() {
                ui.separator();
                ui.add_enabled_ui(!controls_busy, |ui| {
                    ui.checkbox(
                        &mut self.confirmed,
                        "I understand this clears local network caches; saved Wi-Fi credentials will be removed and network-history deletion cannot be undone.",
                    );
                });
                if ui
                    .add_enabled(
                        !controls_busy && self.confirmed,
                        egui::Button::new("Clean selected network data"),
                    )
                    .clicked()
                {
                    self.start_clean();
                }
            }
        }

        if let Some(result) = &self.result {
            ui.separator();
            ui.label(format!(
                "Cleaned {} item(s); {} failed.",
                result.cleaned, result.failed
            ));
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
        item: &NetworkCleanupItem,
        busy: bool,
    ) {
        let mut selected = self.selected.contains(&item.id);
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
                    ui.strong(format!("{} · {}", category_label(item.kind), item.label));
                    ui.label(&item.detail);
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

fn render_dns_benchmark(ui: &mut egui::Ui, theme: ThemeMode, result: &DnsBenchmarkResult) {
    crate::material_card(ui, theme, |ui| {
        ui.strong("DNS endpoint connectivity · current session only");
        let fastest = result
            .probes
            .iter()
            .filter(|probe| probe.outcome == DnsProbeOutcome::Connected)
            .min_by_key(|probe| probe.connect_time_ms);
        if let Some(fastest) = fastest {
            ui.label(format!(
                "Fastest connection: {} ({} ms)",
                fastest.provider,
                fastest.connect_time_ms.unwrap_or_default()
            ));
        } else {
            ui.label("Neither DNS endpoint accepted a TCP connection; keep the current settings and check the network or firewall.");
        }
        for probe in &result.probes {
            let status = match probe.outcome {
                DnsProbeOutcome::Connected => {
                    format!("{} ms", probe.connect_time_ms.unwrap_or_default())
                }
                DnsProbeOutcome::TimedOut => "Timed out".to_owned(),
                DnsProbeOutcome::Failed => "Connection failed".to_owned(),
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
    configuration: &[DnsAdapterConfiguration],
) {
    crate::material_card(ui, theme, |ui| {
        ui.strong("Current DNS servers · read only");
        if configuration.is_empty() {
            ui.label("No configured DNS servers were found.");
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

fn category_label(kind: NetworkCleanupKind) -> &'static str {
    match kind {
        NetworkCleanupKind::DnsCache => "DNS cache",
        NetworkCleanupKind::WifiProfile => "Wi-Fi profile",
        NetworkCleanupKind::ArpCache => "ARP cache",
        NetworkCleanupKind::NetworkHistory => "Network history",
    }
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
