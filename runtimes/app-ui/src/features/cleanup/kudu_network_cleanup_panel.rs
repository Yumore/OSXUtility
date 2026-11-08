use app_core::kudu_network_cleanup::{
    DnsAdapterConfiguration, DnsBenchmarkResult, DnsProbeOutcome, KuduNetworkCleanupProvider,
    NetworkCleanupItem, NetworkCleanupKind, NetworkCleanupResult, NetworkCleanupScan,
};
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

/// Kudu network cleanup UI backed by the host's network cleanup provider.
///
/// Provider calls run on a worker thread so the host UI remains responsive. The current provider
/// contract has no cancellation token; an in-flight operation therefore cannot be interrupted.
pub struct KuduNetworkCleanupPanel {
    provider: Arc<dyn KuduNetworkCleanupProvider>,
    scan: Option<NetworkCleanupScan>,
    selected: BTreeSet<String>,
    confirmed: bool,
    result: Option<NetworkCleanupResult>,
    dns_benchmark: Option<DnsBenchmarkResult>,
    error: Option<String>,
    operation: Option<Operation>,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
}

impl KuduNetworkCleanupPanel {
    pub fn new(provider: Arc<dyn KuduNetworkCleanupProvider>) -> Self {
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
        }
    }

    /// Reports whether this panel currently has any operation in flight.
    pub fn is_busy(&self) -> bool {
        self.operation.is_some()
    }

    pub fn refresh_on_entry(&mut self) {
        if !self.is_busy() {
            self.start_scan();
        }
    }

    /// Renders this panel as a standalone page and serializes actions with other host operations.
    pub fn show(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        self.poll(ui.ctx());
        self.show_contents(ui, host_busy);
    }

    /// Hosts may poll the worker even while this panel is not currently visible.
    pub fn poll(&mut self, context: &egui::Context) {
        self.poll_worker();
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn show_contents(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.label("只读显示当前 DNS 服务与连接延迟，并检查或清理 DNS/ARP 缓存、保存的 Wi-Fi 配置和 Windows 网络历史。DNS 测试不修改网卡设置。删除 Wi-Fi 配置后需要重新连接并输入凭据。网络历史仅影响系统保存的网络名称记录。");

        let controls_busy = self.is_busy() || host_busy;
        ui.horizontal(|ui| {
            let label = if self.scan.is_some() {
                "重新扫描"
            } else {
                "扫描网络数据"
            };
            if ui
                .add_enabled(!controls_busy, egui::Button::new(label))
                .clicked()
            {
                self.start_scan();
            }
            if !self.selected.is_empty() {
                ui.label(format!("已选择 {} 项", self.selected.len()));
            }
        });

        if let Some(error) = &self.error {
            ui.colored_label(crate::material::error(), error);
        }

        if let Some(scan) = self.scan.clone() {
            for warning in &scan.warnings {
                ui.colored_label(crate::material::warning(), warning);
            }
            render_dns_configuration(ui, &scan.dns_configuration);
            if ui
                .add_enabled(
                    !controls_busy,
                    egui::Button::new("测试 Google / Cloudflare DNS 连接速度"),
                )
                .clicked()
            {
                self.start_dns_benchmark();
            }
            ui.weak("点击后连接 Google 8.8.8.8 与 Cloudflare 1.1.1.1 的 TCP 53 端口（每端最多 1.5 秒）；不发送 DNS 查询，不自动切换或保存 DNS 设置。");
            if let Some(result) = &self.dns_benchmark {
                render_dns_benchmark(ui, result);
            }
            if scan.items.is_empty() {
                ui.label("没有发现可清理的网络数据。");
            }
            for item in &scan.items {
                self.render_item(ui, item, controls_busy);
            }

            if !self.selected.is_empty() {
                ui.separator();
                ui.add_enabled_ui(!controls_busy, |ui| {
                    ui.checkbox(
                        &mut self.confirmed,
                        "我已确认所选项会清理本机网络缓存；删除 Wi-Fi 配置会移除保存的凭据，删除网络历史无法撤销。",
                    );
                });
                if ui
                    .add_enabled(
                        !controls_busy && self.confirmed,
                        egui::Button::new("清理所选网络数据"),
                    )
                    .clicked()
                {
                    self.start_clean();
                }
            }
        }

        if let Some(result) = &self.result {
            ui.label(format!(
                "已清理 {} 项，失败 {} 项",
                result.cleaned, result.failed
            ));
            for detail in &result.details {
                ui.label(detail);
            }
        }
    }

    fn render_item(&mut self, ui: &mut egui::Ui, item: &NetworkCleanupItem, busy: bool) {
        let mut selected = self.selected.contains(&item.id);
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
        self.error = None;
        self.result = None;
        self.dns_benchmark = None;
        self.selected.clear();
        // A fresh scan can change the selected targets, so prior authorization must not carry over.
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

    fn poll_worker(&mut self) {
        let received = self.receiver.as_ref().map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(WorkerMessage::Scan(Ok(scan)))) => {
                self.selected = selection_for_scan(&scan, true);
                self.scan = Some(scan);
                self.receiver = None;
                self.operation = None;
            }
            Some(Ok(WorkerMessage::Scan(Err(error)))) => {
                self.receiver = None;
                self.operation = None;
                self.error = Some(error);
            }
            Some(Ok(WorkerMessage::Clean {
                result: Ok(result),
                refreshed_scan,
            })) => {
                self.receiver = None;
                self.operation = None;
                self.selected.clear();
                self.result = Some(result);
                match refreshed_scan {
                    Some(Ok(scan)) => {
                        self.selected = selection_for_scan(&scan, false);
                        self.scan = Some(scan);
                    }
                    Some(Err(error)) => {
                        self.error = Some(format!("清理已完成，但重新扫描失败：{error}"));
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
            }
            Some(Ok(WorkerMessage::DnsBenchmark(Ok(result)))) => {
                self.receiver = None;
                self.operation = None;
                self.dns_benchmark = Some(result);
            }
            Some(Ok(WorkerMessage::DnsBenchmark(Err(error)))) => {
                self.receiver = None;
                self.operation = None;
                self.error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                let error = match self.operation {
                    Some(Operation::Scan) => "网络清理扫描任务意外退出。",
                    Some(Operation::Clean) => "网络清理操作任务意外退出。",
                    Some(Operation::DnsBenchmark) => "DNS 延迟测试任务意外退出。",
                    None => return,
                };
                self.receiver = None;
                self.operation = None;
                self.error = Some(error.to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
    }
}

fn render_dns_benchmark(ui: &mut egui::Ui, result: &DnsBenchmarkResult) {
    ui.group(|ui| {
        ui.strong("DNS 连接延迟（仅本次内存展示）");
        let fastest = result
            .probes
            .iter()
            .filter(|probe| probe.outcome == DnsProbeOutcome::Connected)
            .min_by_key(|probe| probe.connect_time_ms);
        if let Some(fastest) = fastest {
            ui.label(format!(
                "最快连接：{}（{} ms）",
                fastest.provider,
                fastest.connect_time_ms.unwrap_or_default()
            ));
        } else {
            ui.label("两个 DNS 服务都未能完成 TCP 连接；请保持当前设置并检查网络或防火墙。 ");
        }
        for probe in &result.probes {
            let status = match probe.outcome {
                DnsProbeOutcome::Connected => {
                    format!("{} ms", probe.connect_time_ms.unwrap_or_default())
                }
                DnsProbeOutcome::TimedOut => "超时".to_owned(),
                DnsProbeOutcome::Failed => "连接失败".to_owned(),
            };
            ui.label(format!(
                "{} · {} · {}",
                probe.provider, probe.server, status
            ));
        }
    });
}

fn render_dns_configuration(ui: &mut egui::Ui, configuration: &[DnsAdapterConfiguration]) {
    ui.group(|ui| {
        ui.strong("当前 DNS 服务（只读）");
        if configuration.is_empty() {
            ui.label("没有读取到已配置的 DNS 服务器。");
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
        NetworkCleanupKind::DnsCache => "DNS 缓存",
        NetworkCleanupKind::WifiProfile => "Wi-Fi 配置",
        NetworkCleanupKind::ArpCache => "ARP 缓存",
        NetworkCleanupKind::NetworkHistory => "网络历史",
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

#[cfg(test)]
mod tests {
    use super::selection_for_scan;
    use app_core::kudu_network_cleanup::{
        NetworkCleanupItem, NetworkCleanupKind, NetworkCleanupScan,
    };

    fn sample_scan() -> NetworkCleanupScan {
        NetworkCleanupScan {
            items: vec![
                NetworkCleanupItem {
                    id: "dns".to_owned(),
                    kind: NetworkCleanupKind::DnsCache,
                    label: "DNS Resolver Cache".to_owned(),
                    detail: "cached entries".to_owned(),
                    selected_by_default: true,
                },
                NetworkCleanupItem {
                    id: "wifi".to_owned(),
                    kind: NetworkCleanupKind::WifiProfile,
                    label: "Example Wi-Fi".to_owned(),
                    detail: "Wi-Fi profile".to_owned(),
                    selected_by_default: false,
                },
            ],
            warnings: Vec::new(),
            dns_configuration: Vec::new(),
        }
    }

    #[test]
    fn initial_scan_selects_only_defaults_but_post_cleanup_refresh_selects_none() {
        let scan = sample_scan();
        assert_eq!(selection_for_scan(&scan, true), ["dns".to_owned()].into());
        assert!(selection_for_scan(&scan, false).is_empty());
    }
}
