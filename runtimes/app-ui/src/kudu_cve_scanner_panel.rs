use app_core::kudu_cve_scanner::{
    KuduCvePageResult, KuduCveQuery, KuduCveScannerProvider, KuduCveSeverity, KuduCveVulnerability,
};
use crate::responsive_layout;
use eframe::egui::{self, Color32, RichText};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

enum WorkerMessage {
    Finished(usize, Result<KuduCvePageResult, String>),
}

/// Read-only Kudu Cloud vulnerability browser. It never changes installed packages.
pub struct KuduCveScannerPanel {
    provider: Arc<dyn KuduCveScannerProvider>,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    vulnerabilities: Vec<KuduCveVulnerability>,
    summary: Option<app_core::kudu_cve_scanner::KuduCveSummary>,
    page: usize,
    total: usize,
    library_size: usize,
    has_next_page: bool,
    severity: String,
    search_input: String,
    expanded_cve_id: Option<String>,
    error: Option<String>,
    loading: bool,
    has_fetched: bool,
    update_navigation_requested: bool,
}

impl KuduCveScannerPanel {
    pub fn new(provider: Arc<dyn KuduCveScannerProvider>) -> Self {
        Self {
            provider,
            receiver: None,
            vulnerabilities: Vec::new(),
            summary: None,
            page: 1,
            total: 0,
            library_size: 0,
            has_next_page: false,
            severity: "all".to_owned(),
            search_input: String::new(),
            expanded_cve_id: None,
            error: None,
            loading: false,
            has_fetched: false,
            update_navigation_requested: false,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.loading
    }

    /// Lets the host route to its software updater after the user selects a vulnerability fix.
    pub fn take_update_navigation_request(&mut self) -> bool {
        std::mem::take(&mut self.update_navigation_requested)
    }

    /// Fetch page one after the host confirms that the cloud connection is ready.
    pub fn refresh(&mut self) {
        self.start_fetch(1);
    }

    /// Clear cloud results when the user unlinks the device.
    pub fn reset(&mut self) {
        self.receiver = None;
        self.vulnerabilities.clear();
        self.summary = None;
        self.page = 1;
        self.total = 0;
        self.library_size = 0;
        self.has_next_page = false;
        self.expanded_cve_id = None;
        self.error = None;
        self.loading = false;
        self.has_fetched = false;
        self.update_navigation_requested = false;
    }

    pub fn poll(&mut self, context: &egui::Context) {
        let Some(receiver) = &self.receiver else {
            return;
        };
        match receiver.try_recv() {
            Ok(WorkerMessage::Finished(page, result)) => {
                self.loading = false;
                self.has_fetched = true;
                self.receiver = None;
                match result {
                    Ok(result) => {
                        self.page = page;
                        self.vulnerabilities = result.vulnerabilities;
                        self.summary = Some(result.summary);
                        self.total = result.total;
                        self.library_size = result.library_size;
                        self.has_next_page = result.has_next_page;
                        self.error = None;
                    }
                    Err(error) => self.error = Some(error),
                }
            }
            Err(mpsc::TryRecvError::Empty) => {
                context.request_repaint_after(Duration::from_millis(150))
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.loading = false;
                self.receiver = None;
                self.error = Some("CVE 查询任务意外结束。".to_owned());
            }
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        self.poll(ui.ctx());
        ui.label("从已连接的 Kudu Cloud 读取当前设备的软件漏洞结果。此页面仅查看和筛选结果，不会修改或更新软件。" );
        ui.add_space(10.0);

        responsive_layout::field_row(ui, |ui| {
            let mut severity_changed = false;
            let mut enter = false;
            let mut search_blurred = false;
            responsive_layout::field_group(ui, "严重性", 90.0, |ui, width| {
                ui.add_enabled_ui(!self.loading, |ui| {
                egui::ComboBox::from_id_source("kudu_cve_severity")
                    .width(width.min(130.0))
                    .selected_text(match self.severity.as_str() {
                        "critical" => "严重",
                        "high" => "高",
                        _ => "全部",
                    })
                    .show_ui(ui, |ui| {
                        severity_changed |= ui
                            .selectable_value(&mut self.severity, "all".to_owned(), "全部")
                            .changed();
                        severity_changed |= ui
                            .selectable_value(&mut self.severity, "critical".to_owned(), "严重")
                            .changed();
                        severity_changed |= ui
                            .selectable_value(&mut self.severity, "high".to_owned(), "高")
                            .changed();
                    });
                });
            });
            responsive_layout::field_group(ui, "搜索 CVE", 210.0, |ui, width| {
                ui.add_enabled_ui(!self.loading, |ui| {
                let search = ui.add(
                    egui::TextEdit::singleline(&mut self.search_input)
                        .hint_text("搜索 CVE 或软件名称")
                        .desired_width(width.min(250.0)),
                );
                search_blurred = search.lost_focus();
                enter = search_blurred && ui.input(|input| input.key_pressed(egui::Key::Enter));
                });
            });
            let clicked = ui
                .add_enabled(
                    !host_busy && !self.loading,
                    egui::Button::new("查询云端结果"),
                )
                .clicked();
            if !host_busy
                && !self.loading
                && (clicked || enter || search_blurred || severity_changed)
            {
                self.start_fetch(1);
            }
        });
        if host_busy {
            ui.colored_label(
                Color32::from_rgb(220, 170, 70),
                "其他系统任务运行中；云端 CVE 查询已暂停。",
            );
        }
        if let Some(error) = &self.error {
            ui.colored_label(Color32::LIGHT_RED, error);
        }
        if let Some(summary) = self.summary {
            ui.horizontal_wrapped(|ui| {
                summary_card(ui, "严重", summary.critical, Color32::from_rgb(239, 68, 68));
                summary_card(ui, "高危", summary.high, Color32::from_rgb(249, 115, 22));
                ui.label(format!(
                    "本页过滤后 {} 项 · 漏洞库 {} 项",
                    self.total, self.library_size
                ));
            });
        }
        if self.vulnerabilities.is_empty() && self.has_fetched && self.error.is_none() {
            ui.add_space(14.0);
            ui.label("没有符合当前筛选条件的严重或高危漏洞。");
        }
        let vulnerabilities = self.vulnerabilities.clone();
        for vulnerability in &vulnerabilities {
            if !matches!(
                vulnerability.severity,
                KuduCveSeverity::Critical | KuduCveSeverity::High
            ) {
                continue;
            }
            self.render_vulnerability(ui, vulnerability);
        }
        if self.page > 1 || self.has_next_page {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !host_busy && !self.loading && self.page > 1,
                        egui::Button::new("上一页"),
                    )
                    .clicked()
                {
                    self.start_fetch(self.page.saturating_sub(1).max(1));
                }
                ui.label(format!("第 {} 页", self.page));
                if ui
                    .add_enabled(
                        !host_busy && !self.loading && self.has_next_page,
                        egui::Button::new("下一页"),
                    )
                    .clicked()
                {
                    self.start_fetch(self.page.saturating_add(1));
                }
            });
        }
    }

    fn start_fetch(&mut self, page: usize) {
        if self.loading {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let query = KuduCveQuery {
            page: page.clamp(1, 10_000),
            severity: self.severity.clone(),
            search: self.search_input.chars().take(100).collect(),
        };
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.loading = true;
        self.error = None;
        thread::spawn(move || {
            let result = provider.fetch(&query);
            let _ = sender.send(WorkerMessage::Finished(query.page, result));
        });
    }

    fn render_vulnerability(&mut self, ui: &mut egui::Ui, vulnerability: &KuduCveVulnerability) {
        let expanded = self.expanded_cve_id.as_deref() == Some(vulnerability.cve_id.as_str());
        let (accent, pale) = match vulnerability.severity {
            KuduCveSeverity::Critical => (
                Color32::from_rgb(239, 68, 68),
                Color32::from_rgb(80, 30, 35),
            ),
            _ => (
                Color32::from_rgb(249, 115, 22),
                Color32::from_rgb(75, 45, 28),
            ),
        };
        egui::Frame::group(ui.style())
            .fill(pale.gamma_multiply(0.35))
            .stroke(egui::Stroke::new(1.0_f32, pale))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let arrow = if expanded { "▾" } else { "▸" };
                    if ui.button(arrow).clicked() {
                        self.expanded_cve_id = if expanded {
                            None
                        } else {
                            Some(vulnerability.cve_id.clone())
                        };
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&vulnerability.app_name).strong());
                        ui.label(format!(
                            "已安装版本：{}",
                            if vulnerability.installed_version.is_empty() {
                                "未知"
                            } else {
                                &vulnerability.installed_version
                            }
                        ));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.colored_label(
                            accent,
                            vulnerability.severity.as_str().to_ascii_uppercase(),
                        );
                        if let Some(score) = vulnerability.cvss_score {
                            ui.label(format!("CVSS {:.1}", score));
                        }
                        ui.monospace(&vulnerability.cve_id);
                    });
                });
                if expanded {
                    ui.separator();
                    if let Some(description) = &vulnerability.description {
                        ui.label(description);
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label(match vulnerability.fixed_in.as_deref() {
                            Some(version) => format!("修复版本：{version}"),
                            None => "没有已知修复版本".to_owned(),
                        });
                        ui.label(format!("首次发现：{}", vulnerability.first_detected_at));
                        ui.label(format!("最近扫描：{}", vulnerability.last_scanned_at));
                    });
                    if let Some(cve_id) = canonical_cve_id(&vulnerability.cve_id) {
                        if ui.button("在 NVD 查看详情").clicked() {
                            let url = format!("https://nvd.nist.gov/vuln/detail/{cve_id}");
                            if let Err(error) = webbrowser::open(&url) {
                                self.error = Some(format!("打开 NVD 页面失败：{error}"));
                            }
                        }
                    } else {
                        ui.add_enabled(false, egui::Button::new("CVE 编号无效"));
                    }
                    if vulnerability.fixed_in.is_some() && ui.button("检查软件更新").clicked()
                    {
                        self.update_navigation_requested = true;
                    }
                }
            });
    }
}

fn summary_card(ui: &mut egui::Ui, label: &str, count: usize, color: Color32) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.label(RichText::new(label).color(Color32::GRAY));
        ui.label(
            RichText::new(count.to_string())
                .size(20.0)
                .strong()
                .color(color),
        );
    });
}

fn canonical_cve_id(value: &str) -> Option<String> {
    let normalized = value.to_ascii_uppercase();
    let start = normalized.find("CVE-")?;
    let rest = &normalized[start + 4..];
    let (year, number) = rest.split_once('-')?;
    if year.len() != 4
        || !year.bytes().all(|byte| byte.is_ascii_digit())
        || number.is_empty()
        || !number.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    Some(format!("CVE-{year}-{number}"))
}
