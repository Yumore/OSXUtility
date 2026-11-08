#[path = "features/applications/applications.rs"]
mod applications;
#[path = "features/network/hosts.rs"]
mod hosts;
#[path = "features/packages/macports.rs"]
mod macports;
#[path = "features/platform/platform.rs"]
mod platform;
#[path = "features/security/security.rs"]
mod security;

use app_core::hosts_update::HostsUpdatePreview;
use app_material::{palette, ThemeMode};
use applications::InstalledApp;
use eframe::egui::{self, Color32, RichText};
use macports::{Inventory, Port, PortAction, PortOperation, SearchResult};
use platform::Platform;
use std::sync::mpsc::{self, Receiver};

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Overview,
    Applications,
    Packages,
    Security,
    Hosts,
}

#[derive(Clone, Copy, PartialEq)]
enum PackageTab {
    Installed,
    Search,
}

struct UnifiedApp {
    platform: Platform,
    theme: ThemeMode,
    page: Page,
    search: String,
    applications: Vec<InstalledApp>,
    pending_scan: Option<Receiver<Vec<InstalledApp>>>,
    package_search: String,
    package_tab: PackageTab,
    catalog_query: String,
    catalog_results: Vec<SearchResult>,
    catalog_error: Option<String>,
    pending_catalog: Option<Receiver<Result<Vec<SearchResult>, String>>>,
    ports: Vec<Port>,
    ports_loaded: bool,
    ports_error: Option<String>,
    update_error: Option<String>,
    pending_ports: Option<Receiver<Result<Inventory, String>>>,
    confirm_operation: Option<PortOperation>,
    running_operation: Option<PortOperation>,
    pending_operation: Option<Receiver<Result<String, String>>>,
    operation_notice: Option<Result<String, String>>,
    scan_path: String,
    scan_result: String,
    pending_security_scan: Option<Receiver<Result<String, String>>>,
    hosts_preview: Option<HostsUpdatePreview>,
    pending_hosts_preview: Option<Receiver<Result<HostsUpdatePreview, String>>>,
    pending_hosts_apply: Option<Receiver<Result<String, String>>>,
    hosts_notice: Option<Result<String, String>>,
    confirm_hosts_apply: bool,
}

impl UnifiedApp {
    fn new(context: &egui::Context) -> Self {
        let theme = ThemeMode::Light;
        app_material::apply_theme(context, theme);
        let mut app = Self {
            platform: Platform::detect(),
            theme,
            page: Page::Overview,
            search: String::new(),
            applications: Vec::new(),
            pending_scan: None,
            package_search: String::new(),
            package_tab: PackageTab::Installed,
            catalog_query: String::new(),
            catalog_results: Vec::new(),
            catalog_error: None,
            pending_catalog: None,
            ports: Vec::new(),
            ports_loaded: false,
            ports_error: None,
            update_error: None,
            pending_ports: None,
            confirm_operation: None,
            running_operation: None,
            pending_operation: None,
            operation_notice: None,
            scan_path: String::new(),
            scan_result: String::new(),
            pending_security_scan: None,
            hosts_preview: None,
            pending_hosts_preview: None,
            pending_hosts_apply: None,
            hosts_notice: None,
            confirm_hosts_apply: false,
        };
        app.refresh_applications();
        app
    }

    fn refresh_applications(&mut self) {
        if self.pending_scan.is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(applications::scan());
        });
        self.pending_scan = Some(receiver);
    }

    fn refresh_ports(&mut self) {
        if self.pending_ports.is_some() {
            return;
        }
        self.ports_loaded = true;
        self.ports_error = None;
        self.update_error = None;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(macports::scan());
        });
        self.pending_ports = Some(receiver);
    }

    fn search_catalog(&mut self) {
        if self.pending_catalog.is_some() {
            return;
        }
        let query = self.catalog_query.clone();
        self.catalog_error = None;
        self.catalog_results.clear();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(macports::search(&query));
        });
        self.pending_catalog = Some(receiver);
    }

    fn start_port_operation(&mut self, operation: PortOperation) {
        if self.pending_operation.is_some() || self.pending_ports.is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let task = operation.clone();
        std::thread::spawn(move || {
            let _ = sender.send(macports::perform(&task));
        });
        self.running_operation = Some(operation);
        self.pending_operation = Some(receiver);
        self.operation_notice = None;
    }

    fn fetch_hosts_preview(&mut self) {
        if self.pending_hosts_preview.is_some() || self.pending_hosts_apply.is_some() {
            return;
        }
        self.hosts_preview = None;
        self.hosts_notice = None;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(hosts::preview());
        });
        self.pending_hosts_preview = Some(receiver);
    }

    fn apply_hosts_preview(&mut self) {
        let Some(preview) = self.hosts_preview.clone() else {
            return;
        };
        if self.pending_hosts_apply.is_some() || self.pending_hosts_preview.is_some() {
            return;
        }
        self.hosts_notice = None;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(hosts::apply(&preview));
        });
        self.pending_hosts_apply = Some(receiver);
    }

    fn poll_tasks(&mut self, context: &egui::Context) {
        if let Some(receiver) = &self.pending_scan {
            match receiver.try_recv() {
                Ok(applications) => {
                    self.applications = applications;
                    self.pending_scan = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.pending_scan = None,
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_ports {
            match receiver.try_recv() {
                Ok(Ok(inventory)) => {
                    self.ports = inventory.ports;
                    self.update_error = inventory.update_error;
                    self.pending_ports = None;
                }
                Ok(Err(error)) => {
                    self.ports_error = Some(error);
                    self.pending_ports = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.ports_error = Some("MacPorts inventory stopped unexpectedly.".to_owned());
                    self.pending_ports = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_catalog {
            match receiver.try_recv() {
                Ok(Ok(results)) => {
                    self.catalog_results = results;
                    self.pending_catalog = None;
                }
                Ok(Err(error)) => {
                    self.catalog_error = Some(error);
                    self.pending_catalog = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.catalog_error = Some("MacPorts search stopped unexpectedly.".to_owned());
                    self.pending_catalog = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_security_scan {
            match receiver.try_recv() {
                Ok(result) => {
                    self.scan_result =
                        result.unwrap_or_else(|error| format!("Scan failed: {error}"));
                    self.pending_security_scan = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.pending_security_scan = None,
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_operation {
            match receiver.try_recv() {
                Ok(result) => {
                    self.operation_notice = Some(result);
                    self.pending_operation = None;
                    self.running_operation = None;
                    self.refresh_ports();
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.operation_notice =
                        Some(Err("MacPorts operation stopped unexpectedly.".to_owned()));
                    self.pending_operation = None;
                    self.running_operation = None;
                    self.refresh_ports();
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_hosts_preview {
            match receiver.try_recv() {
                Ok(Ok(preview)) => {
                    self.hosts_preview = Some(preview);
                    self.pending_hosts_preview = None;
                }
                Ok(Err(error)) => {
                    self.hosts_notice = Some(Err(error));
                    self.pending_hosts_preview = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.hosts_notice = Some(Err("Hosts preview stopped unexpectedly.".to_owned()));
                    self.pending_hosts_preview = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
        if let Some(receiver) = &self.pending_hosts_apply {
            match receiver.try_recv() {
                Ok(result) => {
                    if result.is_ok() {
                        self.hosts_preview = None;
                    }
                    self.hosts_notice = Some(result);
                    self.pending_hosts_apply = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.hosts_notice = Some(Err("Hosts update stopped unexpectedly.".to_owned()));
                    self.pending_hosts_apply = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100))
                }
            }
        }
    }

    fn show_overview(&self, ui: &mut egui::Ui) {
        ui.heading("System overview");
        ui.label(format!(
            "{} · {} installed applications",
            self.platform.snapshot.name,
            self.applications.len()
        ));
        ui.add_space(16.0);
        ui.heading("Available integrations");
        ui.add_space(8.0);
        for capability in &self.platform.capabilities {
            material_card(ui, self.theme, |ui| {
                ui.horizontal(|ui| {
                    let color = if capability.available {
                        app_material::success()
                    } else {
                        app_material::warning()
                    };
                    ui.label(RichText::new("●").color(color));
                    ui.strong(capability.name);
                    ui.label(
                        RichText::new(capability.detail).color(palette(self.theme).text_secondary),
                    );
                });
            });
            ui.add_space(8.0);
        }
    }

    fn show_applications(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Installed applications");
            if ui
                .add_enabled(self.pending_scan.is_none(), egui::Button::new("Refresh"))
                .clicked()
            {
                self.refresh_applications();
            }
        });
        ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Filter applications"));
        if self.pending_scan.is_some() && self.applications.is_empty() {
            loading(ui, "Scanning applications...");
            return;
        }
        if self.pending_scan.is_some() {
            loading(ui, "Refreshing applications...");
        }
        let query = self.search.to_lowercase();
        ui.add_space(8.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            for app in self
                .applications
                .iter()
                .filter(|app| app.name.to_lowercase().contains(&query))
            {
                material_card(ui, self.theme, |ui| {
                    ui.strong(&app.name);
                    if !app.version.is_empty() {
                        ui.label(format!("Version {}", app.version));
                    }
                    ui.small(format!("{} · {}", app.source, app.location));
                });
                ui.add_space(8.0);
            }
        });
    }

    fn show_packages(&mut self, ui: &mut egui::Ui) {
        ui.heading("MacPorts packages");
        if platform::macports_executable().is_none() {
            ui.label("MacPorts is unavailable on this system.");
            return;
        }
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.package_tab, PackageTab::Installed, "Installed");
            ui.selectable_value(&mut self.package_tab, PackageTab::Search, "Search catalog");
        });
        ui.add_space(10.0);
        if let Some(operation) = &self.running_operation {
            loading(
                ui,
                &format!("{} {}…", operation.action.label(), operation.name),
            );
        }
        if let Some(result) = &self.operation_notice {
            match result {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(message) => {
                    ui.colored_label(app_material::error(), message);
                }
            }
        }
        match self.package_tab {
            PackageTab::Installed => self.show_installed_ports(ui),
            PackageTab::Search => self.show_port_search(ui),
        }
    }

    fn show_installed_ports(&mut self, ui: &mut egui::Ui) {
        if !self.ports_loaded {
            self.refresh_ports();
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.package_search)
                    .hint_text("Filter installed ports"),
            );
            if ui
                .add_enabled(
                    self.pending_ports.is_none() && self.pending_operation.is_none(),
                    egui::Button::new("Refresh"),
                )
                .clicked()
            {
                self.refresh_ports();
            }
        });
        if let Some(error) = &self.ports_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(error) = &self.update_error {
            ui.colored_label(app_material::warning(), error);
        }
        if self.pending_ports.is_some() && self.ports.is_empty() {
            loading(ui, "Loading installed ports and updates...");
            return;
        }
        if self.pending_ports.is_some() {
            loading(ui, "Refreshing ports...");
        }
        let update_count = self
            .ports
            .iter()
            .filter(|port| port.update.is_some())
            .count();
        ui.label(format!(
            "{} installed · {} updates",
            self.ports.len(),
            update_count
        ));
        let query = self.package_search.to_lowercase();
        ui.add_space(8.0);
        let mut requested_operation = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for port in self
                .ports
                .iter()
                .filter(|port| port.name.to_lowercase().contains(&query))
            {
                material_card(ui, self.theme, |ui| {
                    ui.horizontal(|ui| {
                        ui.strong(&port.name);
                        if let Some(update) = &port.update {
                            ui.colored_label(app_material::warning(), format!("Update {update}"));
                        }
                    });
                    ui.small(format!(
                        "{}{}",
                        port.version,
                        if port.active {
                            " · active"
                        } else {
                            " · inactive"
                        }
                    ));
                    ui.horizontal(|ui| {
                        if port.update.is_some()
                            && ui
                                .add_enabled(
                                    self.pending_operation.is_none()
                                        && self.pending_ports.is_none(),
                                    egui::Button::new("Upgrade"),
                                )
                                .clicked()
                        {
                            requested_operation =
                                PortOperation::new(PortAction::Upgrade, &port.name).ok();
                        }
                        if ui
                            .add_enabled(
                                self.pending_operation.is_none() && self.pending_ports.is_none(),
                                egui::Button::new("Uninstall"),
                            )
                            .clicked()
                        {
                            requested_operation =
                                PortOperation::new(PortAction::Uninstall, &port.name).ok();
                        }
                    });
                });
                ui.add_space(8.0);
            }
        });
        if let Some(operation) = requested_operation {
            self.confirm_operation = Some(operation);
        }
    }

    fn show_port_search(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.catalog_query).hint_text("Search port names"),
            );
            let submit = ui
                .add_enabled(self.pending_catalog.is_none(), egui::Button::new("Search"))
                .clicked()
                || (response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)));
            if submit {
                self.search_catalog();
            }
        });
        if let Some(error) = &self.catalog_error {
            ui.colored_label(app_material::error(), error);
        }
        if self.pending_catalog.is_some() {
            loading(ui, "Searching MacPorts catalog...");
            return;
        }
        if self.catalog_results.is_empty() {
            ui.label("Search the local MacPorts catalog by port name.");
            return;
        }
        ui.label(format!("{} results", self.catalog_results.len()));
        ui.add_space(8.0);
        let mut requested_operation = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for result in &self.catalog_results {
                material_card(ui, self.theme, |ui| {
                    ui.strong(&result.name);
                    ui.small(format!("{} · {}", result.version, result.category));
                    if !result.summary.is_empty() {
                        ui.label(&result.summary);
                    }
                    if ui
                        .add_enabled(
                            self.pending_operation.is_none() && self.pending_ports.is_none(),
                            egui::Button::new("Install"),
                        )
                        .clicked()
                    {
                        requested_operation =
                            PortOperation::new(PortAction::Install, &result.name).ok();
                    }
                });
                ui.add_space(8.0);
            }
        });
        if let Some(operation) = requested_operation {
            self.confirm_operation = Some(operation);
        }
    }

    fn show_port_confirmation(&mut self, context: &egui::Context) {
        let Some(operation) = self.confirm_operation.clone() else {
            return;
        };
        let mut open = true;
        egui::Window::new("Confirm MacPorts operation")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                ui.label(format!(
                    "{} port {}?",
                    operation.action.label(),
                    operation.name
                ));
                ui.label("macOS will request administrator authorization.");
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        self.confirm_operation = None;
                    }
                    if ui
                        .add_enabled(
                            self.pending_operation.is_none() && self.pending_ports.is_none(),
                            egui::Button::new(format!("{} port", operation.action.label())),
                        )
                        .clicked()
                    {
                        self.start_port_operation(operation.clone());
                        self.confirm_operation = None;
                    }
                });
            });
        if !open {
            self.confirm_operation = None;
        }
    }

    fn show_security(&mut self, ui: &mut egui::Ui) {
        ui.heading("File scan");
        ui.label("Scan one file with an installed ClamAV engine.");
        material_card(ui, self.theme, |ui| {
            ui.add(egui::TextEdit::singleline(&mut self.scan_path).hint_text("Absolute file path"));
            let ready = self.pending_security_scan.is_none()
                && platform::clamav_executable().is_some()
                && !self.scan_path.trim().is_empty();
            if ui
                .add_enabled(ready, egui::Button::new("Scan file"))
                .clicked()
            {
                let path = self.scan_path.clone();
                let (sender, receiver) = mpsc::channel();
                std::thread::spawn(move || {
                    let _ = sender.send(security::scan_file(&path));
                });
                self.pending_security_scan = Some(receiver);
                self.scan_result.clear();
            }
        });
        if platform::clamav_executable().is_none() {
            ui.label("Install clamscan to enable this feature.");
        }
        if self.pending_security_scan.is_some() {
            loading(ui, "Scanning...");
        }
        if !self.scan_result.is_empty() {
            ui.add_space(12.0);
            material_card(ui, self.theme, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| ui.monospace(&self.scan_result));
            });
        }
    }

    fn show_hosts(&mut self, ui: &mut egui::Ui) {
        ui.heading("Hosts mappings");
        ui.label("Review GitHub host mappings before changing the system Hosts file.");
        ui.hyperlink(hosts::SOURCE_URL);
        ui.add_space(10.0);
        if !cfg!(windows) && platform::curl_executable().is_none() {
            ui.colored_label(
                app_material::warning(),
                "Install curl to download the Hosts source.",
            );
        }
        if ui
            .add_enabled(
                self.pending_hosts_preview.is_none()
                    && self.pending_hosts_apply.is_none()
                    && (cfg!(windows) || platform::curl_executable().is_some()),
                egui::Button::new("Download and preview"),
            )
            .clicked()
        {
            self.fetch_hosts_preview();
        }
        if self.pending_hosts_preview.is_some() {
            loading(ui, "Downloading and validating Hosts mappings...");
        }
        if self.pending_hosts_apply.is_some() {
            loading(ui, "Updating Hosts and refreshing DNS...");
        }
        if let Some(result) = &self.hosts_notice {
            match result {
                Ok(message) => {
                    ui.colored_label(app_material::success(), message);
                }
                Err(message) => {
                    ui.colored_label(app_material::error(), message);
                }
            }
        }
        let Some(preview) = &self.hosts_preview else {
            return;
        };
        let applied = preview.applied.len();
        let conflicts = preview.conflicts.len();
        let replaced = preview.replaced.len();
        ui.add_space(12.0);
        material_card(ui, self.theme, |ui| {
            ui.strong("Proposed change");
            ui.label(format!("{applied} mappings to apply · {conflicts} conflicts skipped · {replaced} old managed mappings replaced"));
            ui.small(format!("Target: {}", preview.hosts_path));
            ui.small(format!("Source SHA-256: {}", preview.source_hash));
            if !preview.conflicts.is_empty() {
                ui.colored_label(
                    app_material::warning(),
                    "Existing unmanaged mappings take precedence:",
                );
                for conflict in preview.conflicts.iter().take(10) {
                    ui.small(format!(
                        "{}: {} → {} (skipped)",
                        conflict.hostname, conflict.existing_address, conflict.proposed_address
                    ));
                }
            }
        });
        ui.add_space(8.0);
        if cfg!(target_os = "linux") && platform::pkexec_executable().is_none() {
            ui.label("Install pkexec and a desktop authorization agent to enable Hosts writes.");
        } else if ui
            .add_enabled(
                (applied > 0 || replaced > 0)
                    && self.pending_hosts_apply.is_none()
                    && self.pending_hosts_preview.is_none(),
                egui::Button::new("Apply mappings"),
            )
            .clicked()
        {
            self.confirm_hosts_apply = true;
        }
        ui.add_space(8.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            for entry in preview.applied.iter().take(500) {
                ui.monospace(format!("{} {}", entry.address, entry.hostname));
            }
            if applied > 500 {
                ui.label(format!("Showing first 500 of {applied} mappings."));
            }
        });
    }

    fn show_hosts_confirmation(&mut self, context: &egui::Context) {
        if !self.confirm_hosts_apply {
            return;
        }
        let mut open = true;
        egui::Window::new("Confirm Hosts update")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                if let Some(preview) = &self.hosts_preview {
                    ui.label(format!(
                        "Write {} mappings to {}?",
                        preview.applied.len(),
                        preview.hosts_path
                    ));
                }
                ui.label("A backup is created before writing. Administrator access is required.");
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        self.confirm_hosts_apply = false;
                    }
                    if ui.button("Apply").clicked() {
                        self.apply_hosts_preview();
                        self.confirm_hosts_apply = false;
                    }
                });
            });
        if !open {
            self.confirm_hosts_apply = false;
        }
    }
}

impl eframe::App for UnifiedApp {
    fn update(&mut self, context: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_tasks(context);
        let colors = palette(self.theme);
        egui::TopBottomPanel::top("top_bar")
            .frame(
                egui::Frame::new()
                    .fill(colors.surface_container)
                    .inner_margin(egui::Margin::symmetric(20, 12)),
            )
            .show(context, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("OSXUtility")
                            .size(21.0)
                            .strong()
                            .color(colors.primary),
                    );
                    ui.separator();
                    ui.label("Material workspace");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if self.theme == ThemeMode::Light {
                            "Dark mode"
                        } else {
                            "Light mode"
                        };
                        if ui.button(label).clicked() {
                            self.theme = if self.theme == ThemeMode::Light {
                                ThemeMode::Dark
                            } else {
                                ThemeMode::Light
                            };
                            app_material::apply_theme(context, self.theme);
                        }
                    });
                });
            });
        egui::SidePanel::left("navigation")
            .exact_width(205.0)
            .frame(
                egui::Frame::new()
                    .fill(colors.surface_container)
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(context, |ui| {
                ui.add_space(12.0);
                ui.label(
                    RichText::new("WORKSPACE")
                        .small()
                        .strong()
                        .color(colors.text_secondary),
                );
                ui.add_space(10.0);
                navigation_item(
                    ui,
                    &mut self.page,
                    Page::Overview,
                    "Overview",
                    colors.primary,
                );
                navigation_item(
                    ui,
                    &mut self.page,
                    Page::Applications,
                    "Applications",
                    colors.primary,
                );
                navigation_item(
                    ui,
                    &mut self.page,
                    Page::Packages,
                    "Packages",
                    colors.primary,
                );
                navigation_item(
                    ui,
                    &mut self.page,
                    Page::Security,
                    "Security",
                    colors.primary,
                );
                navigation_item(ui, &mut self.page, Page::Hosts, "Hosts", colors.primary);
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(colors.surface)
                    .inner_margin(egui::Margin::same(24)),
            )
            .show(context, |ui| match self.page {
                Page::Overview => self.show_overview(ui),
                Page::Applications => self.show_applications(ui),
                Page::Packages => self.show_packages(ui),
                Page::Security => self.show_security(ui),
                Page::Hosts => self.show_hosts(ui),
            });
        self.show_port_confirmation(context);
        self.show_hosts_confirmation(context);
    }
}

fn navigation_item(
    ui: &mut egui::Ui,
    selected: &mut Page,
    page: Page,
    label: &str,
    primary: Color32,
) {
    let active = *selected == page;
    let text = if active {
        RichText::new(label).strong().color(primary)
    } else {
        RichText::new(label)
    };
    if ui
        .add_sized(
            [ui.available_width(), 40.0],
            egui::Button::selectable(active, text),
        )
        .clicked()
    {
        *selected = page;
    }
}

fn material_card(ui: &mut egui::Ui, mode: ThemeMode, content: impl FnOnce(&mut egui::Ui)) {
    let colors = palette(mode);
    let content_width = (ui.available_width() - 32.0).max(0.0);
    egui::Frame::new()
        .fill(colors.surface_container)
        .corner_radius(egui::CornerRadius::same(18))
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.set_min_width(content_width);
            content(ui);
        });
}

fn loading(ui: &mut egui::Ui, message: &str) {
    ui.add_space(24.0);
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(message);
    });
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 720.0])
            .with_min_inner_size([760.0, 500.0]),
        ..Default::default()
    };
    eframe::run_native(
        "OSXUtility",
        options,
        Box::new(|creation_context| Ok(Box::new(UnifiedApp::new(&creation_context.egui_ctx)))),
    )
}
