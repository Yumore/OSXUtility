use app_core::kudu_cve_scanner::{
    KuduCvePageResult, KuduCveQuery, KuduCveScannerProvider, KuduCveSeverity, KuduCveVulnerability,
};
use app_material::ThemeMode;
use eframe::egui::{self, Color32, RichText};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

type FetchResult = (usize, Result<KuduCvePageResult, String>);

/// Read-only Kudu Cloud vulnerability browser for the Windows Security page.
pub(super) struct KuduCveScannerPanel {
    provider: Arc<dyn KuduCveScannerProvider>,
    receiver: Option<mpsc::Receiver<FetchResult>>,
    vulnerabilities: Vec<KuduCveVulnerability>,
    summary: Option<app_core::kudu_cve_scanner::KuduCveSummary>,
    page: usize,
    total: usize,
    library_size: usize,
    has_next_page: bool,
    severity: String,
    search: String,
    expanded_cve_id: Option<String>,
    error: Option<String>,
    has_fetched: bool,
    request_package_scan: bool,
}

impl KuduCveScannerPanel {
    #[cfg(windows)]
    pub(super) fn new(provider: Arc<dyn KuduCveScannerProvider>) -> Self {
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
            search: String::new(),
            expanded_cve_id: None,
            error: None,
            has_fetched: false,
            request_package_scan: false,
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.receiver.is_some()
    }

    pub(super) fn take_package_scan_request(&mut self) -> bool {
        std::mem::take(&mut self.request_package_scan)
    }

    pub(super) fn poll(&mut self, context: &egui::Context) {
        let Some(receiver) = &self.receiver else {
            return;
        };
        match receiver.try_recv() {
            Ok((page, result)) => {
                self.receiver = None;
                self.has_fetched = true;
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
                context.request_repaint_after(Duration::from_millis(150));
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.receiver = None;
                self.error = Some("The CVE query stopped unexpectedly.".to_owned());
            }
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, theme: ThemeMode, host_busy: bool) {
        self.poll(ui.ctx());
        let busy = host_busy || self.is_busy();
        ui.label("Reads vulnerability results for this device from the existing Kudu Cloud connection. This page only views and filters results; it does not change installed software.");
        ui.add_space(8.0);

        ui.horizontal_wrapped(|ui| {
            let mut severity_changed = false;
            ui.add_enabled_ui(!self.is_busy(), |ui| {
                egui::ComboBox::from_id_salt("unified_kudu_cve_severity")
                    .selected_text(severity_label(&self.severity))
                    .show_ui(ui, |ui| {
                        for (value, label) in
                            [("all", "All"), ("critical", "Critical"), ("high", "High")]
                        {
                            severity_changed |= ui
                                .selectable_value(&mut self.severity, value.to_owned(), label)
                                .changed();
                        }
                    });
            });
            let search = ui.add_enabled(
                !self.is_busy(),
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text("Search CVE or software")
                    .desired_width(220.0),
            );
            let search_entered =
                search.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            let search_changed = search.lost_focus() && search.changed();
            let query_clicked = ui
                .add_enabled(!busy, egui::Button::new("Query cloud results"))
                .clicked();
            if !busy && (query_clicked || search_entered || search_changed || severity_changed) {
                self.start_fetch(1);
            }
        });

        if host_busy {
            ui.colored_label(
                app_material::warning(),
                "Another system operation is running; the cloud query is paused.",
            );
        }
        if self.is_busy() {
            crate::loading(ui, "Querying Kudu Cloud vulnerability results...");
        }
        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(summary) = self.summary {
            ui.horizontal_wrapped(|ui| {
                summary_card(
                    ui,
                    theme,
                    "Critical",
                    summary.critical,
                    app_material::error(),
                );
                summary_card(ui, theme, "High", summary.high, app_material::warning());
                ui.label(format!(
                    "{} filtered result(s) · {} vulnerabilities in library",
                    self.total, self.library_size
                ));
            });
        }
        let has_visible_vulnerability = self.vulnerabilities.iter().any(|vulnerability| {
            matches!(
                vulnerability.severity,
                KuduCveSeverity::Critical | KuduCveSeverity::High
            )
        });
        if !has_visible_vulnerability && self.has_fetched && self.error.is_none() {
            ui.add_space(12.0);
            ui.label("No critical or high vulnerabilities match these filters.");
        }
        let vulnerabilities = self.vulnerabilities.clone();
        for vulnerability in &vulnerabilities {
            if !matches!(
                vulnerability.severity,
                KuduCveSeverity::Critical | KuduCveSeverity::High
            ) {
                continue;
            }
            self.render_vulnerability(ui, theme, vulnerability);
        }
        if self.page > 1 || self.has_next_page {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!busy && self.page > 1, egui::Button::new("Previous"))
                    .clicked()
                {
                    self.start_fetch(self.page.saturating_sub(1).max(1));
                }
                ui.label(format!("Page {}", self.page));
                if ui
                    .add_enabled(!busy && self.has_next_page, egui::Button::new("Next"))
                    .clicked()
                {
                    self.start_fetch(self.page.saturating_add(1));
                }
            });
        }
    }

    fn start_fetch(&mut self, page: usize) {
        if self.is_busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let query = KuduCveQuery {
            page: page.clamp(1, 10_000),
            severity: self.severity.clone(),
            search: self.search.chars().take(100).collect(),
        };
        let requested_page = query.page;
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.error = None;
        thread::spawn(move || {
            let _ = sender.send((requested_page, provider.fetch(&query)));
        });
    }

    fn render_vulnerability(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        vulnerability: &KuduCveVulnerability,
    ) {
        let expanded = self.expanded_cve_id.as_deref() == Some(vulnerability.cve_id.as_str());
        let accent = match vulnerability.severity {
            KuduCveSeverity::Critical => app_material::error(),
            _ => app_material::warning(),
        };
        crate::material_card(ui, theme, |ui| {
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
                        "Installed version: {}",
                        if vulnerability.installed_version.is_empty() {
                            "unknown"
                        } else {
                            &vulnerability.installed_version
                        }
                    ));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.colored_label(accent, vulnerability.severity.as_str().to_ascii_uppercase());
                    if let Some(score) = vulnerability.cvss_score {
                        ui.label(format!("CVSS {score:.1}"));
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
                        Some(version) => format!("Fixed in: {version}"),
                        None => "No known fix version".to_owned(),
                    });
                    ui.label(format!(
                        "First detected: {}",
                        vulnerability.first_detected_at
                    ));
                    ui.label(format!("Last scanned: {}", vulnerability.last_scanned_at));
                });
                if let Some(cve_id) = canonical_cve_id(&vulnerability.cve_id) {
                    if ui.button("Open NVD details").clicked() {
                        let url = format!("https://nvd.nist.gov/vuln/detail/{cve_id}");
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                } else {
                    ui.add_enabled(false, egui::Button::new("Invalid CVE ID"));
                }
                if vulnerability.fixed_in.is_some() && ui.button("Check software updates").clicked()
                {
                    self.request_package_scan = true;
                }
            }
        });
    }
}

fn summary_card(ui: &mut egui::Ui, theme: ThemeMode, label: &str, count: usize, color: Color32) {
    crate::material_card(ui, theme, |ui| {
        ui.label(RichText::new(label).color(app_material::text_secondary()));
        ui.label(
            RichText::new(count.to_string())
                .size(20.0)
                .strong()
                .color(color),
        );
    });
}

fn severity_label(severity: &str) -> &'static str {
    match severity {
        "critical" => "Critical",
        "high" => "High",
        _ => "All severities",
    }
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
