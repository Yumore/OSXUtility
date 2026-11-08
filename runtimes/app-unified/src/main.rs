#[path = "features/applications/applications.rs"]
mod applications;
#[path = "features/platform/platform.rs"]
mod platform;
#[path = "features/security/security.rs"]
mod security;

use applications::InstalledApp;
use eframe::egui;
use platform::Platform;
use std::sync::mpsc::{self, Receiver};

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Overview,
    Applications,
    Security,
}

struct UnifiedApp {
    platform: Platform,
    page: Page,
    search: String,
    applications: Vec<InstalledApp>,
    pending_scan: Option<Receiver<Vec<InstalledApp>>>,
    scan_path: String,
    scan_result: String,
    pending_security_scan: Option<Receiver<Result<String, String>>>,
}

impl UnifiedApp {
    fn new() -> Self {
        let mut app = Self {
            platform: Platform::detect(),
            page: Page::Overview,
            search: String::new(),
            applications: Vec::new(),
            pending_scan: None,
            scan_path: String::new(),
            scan_result: String::new(),
            pending_security_scan: None,
        };
        app.refresh();
        app
    }

    fn refresh(&mut self) {
        if self.pending_scan.is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(applications::scan());
        });
        self.pending_scan = Some(receiver);
    }

    fn poll_scan(&mut self, context: &egui::Context) {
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
    }

    fn show_overview(&mut self, ui: &mut egui::Ui) {
        ui.heading("System overview");
        ui.label(format!("Platform: {}", self.platform.snapshot.name));
        ui.label(format!(
            "Installed applications found: {}",
            self.applications.len()
        ));
        ui.separator();
        ui.heading("Available integrations");
        for capability in &self.platform.capabilities {
            ui.horizontal(|ui| {
                ui.label(if capability.available { "●" } else { "○" });
                ui.strong(capability.name);
                ui.label(capability.detail);
            });
        }
    }

    fn show_applications(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Installed applications");
            if ui
                .add_enabled(self.pending_scan.is_none(), egui::Button::new("Refresh"))
                .clicked()
            {
                self.refresh();
            }
        });
        ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Filter applications"));
        if self.pending_scan.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Scanning applications...");
            });
        }
        ui.separator();
        let query = self.search.to_lowercase();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for app in self
                .applications
                .iter()
                .filter(|app| app.name.to_lowercase().contains(&query))
            {
                ui.group(|ui| {
                    ui.strong(&app.name);
                    if !app.version.is_empty() {
                        ui.label(format!("Version {}", app.version));
                    }
                    ui.small(format!("{} · {}", app.source, app.location));
                });
            }
        });
    }

    fn show_security(&mut self, ui: &mut egui::Ui) {
        ui.heading("File scan");
        ui.label("Scan one file with an installed ClamAV engine.");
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
        if platform::clamav_executable().is_none() {
            ui.label("Install clamscan to enable this feature.");
        }
        if self.pending_security_scan.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Scanning...");
            });
        }
        if !self.scan_result.is_empty() {
            ui.separator();
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.monospace(&self.scan_result);
            });
        }
    }
}

impl eframe::App for UnifiedApp {
    fn update(&mut self, context: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_scan(context);
        egui::SidePanel::left("navigation")
            .min_width(180.0)
            .show(context, |ui| {
                ui.heading("OSXUtility");
                ui.selectable_value(&mut self.page, Page::Overview, "Overview");
                ui.selectable_value(&mut self.page, Page::Applications, "Applications");
                ui.selectable_value(&mut self.page, Page::Security, "Security");
            });
        egui::CentralPanel::default().show(context, |ui| match self.page {
            Page::Overview => self.show_overview(ui),
            Page::Applications => self.show_applications(ui),
            Page::Security => self.show_security(ui),
        });
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1024.0, 640.0])
            .with_min_inner_size([720.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        "OSXUtility",
        options,
        Box::new(|_| Box::new(UnifiedApp::new())),
    )
}
