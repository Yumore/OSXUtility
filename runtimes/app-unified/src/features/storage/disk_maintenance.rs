use app_core::kudu_disk_maintenance::{
    is_selectable, KuduDiskMaintenanceProvider, TrimDriveInfo, TrimEncryptionStatus, TrimMediaType,
    TrimProgress, TrimProgressPhase, TrimRunResult, TrimStatus,
};
use app_material::ThemeMode;
use eframe::egui::{self, Color32};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum DriveFilter {
    #[default]
    All,
    Ssd,
    NeedsTrim,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum RunState {
    #[default]
    Idle,
    Running,
    Done,
    Failed,
}

pub(super) struct KuduDiskMaintenancePanel {
    provider: Arc<dyn KuduDiskMaintenanceProvider>,
    drives: Vec<TrimDriveInfo>,
    loading: bool,
    list_receiver: Option<Receiver<Result<Vec<TrimDriveInfo>, String>>>,
    error: Option<String>,
    filter: DriveFilter,
    selected: BTreeSet<String>,
    run_states: BTreeMap<String, RunState>,
    results: BTreeMap<String, TrimRunResult>,
    progress: BTreeMap<String, TrimProgress>,
    batch_running: bool,
    confirm_open: bool,
    confirmed: bool,
    result_receiver: Option<Receiver<Result<Vec<TrimRunResult>, String>>>,
    progress_receiver: Option<Receiver<TrimProgress>>,
    show_log: BTreeSet<String>,
    entry_refresh_started: bool,
}

impl KuduDiskMaintenancePanel {
    pub(super) fn new(provider: Arc<dyn KuduDiskMaintenanceProvider>) -> Self {
        Self {
            provider,
            drives: Vec::new(),
            loading: false,
            list_receiver: None,
            error: None,
            filter: DriveFilter::All,
            selected: BTreeSet::new(),
            run_states: BTreeMap::new(),
            results: BTreeMap::new(),
            progress: BTreeMap::new(),
            batch_running: false,
            confirm_open: false,
            confirmed: false,
            result_receiver: None,
            progress_receiver: None,
            show_log: BTreeSet::new(),
            entry_refresh_started: false,
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.loading || self.batch_running
    }

    pub(super) fn poll(&mut self, ctx: &egui::Context) {
        let received = self.list_receiver.as_ref().map(Receiver::try_recv);
        match received {
            Some(Ok(Ok(drives))) => {
                self.list_receiver = None;
                self.loading = false;
                let available = drives
                    .iter()
                    .map(|drive| drive.id.clone())
                    .collect::<BTreeSet<_>>();
                self.selected.retain(|id| available.contains(id));
                self.drives = drives;
            }
            Some(Ok(Err(error))) => {
                self.list_receiver = None;
                self.loading = false;
                self.error = Some(error);
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.list_receiver = None;
                self.loading = false;
                self.error = Some("The disk maintenance worker exited unexpectedly.".to_owned());
            }
            Some(Err(TryRecvError::Empty)) | None => {}
        }
        if self.loading {
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        self.poll_batch(ctx);
    }

    pub(super) fn render(&mut self, ui: &mut egui::Ui, theme: ThemeMode, host_busy: bool) {
        if !self.entry_refresh_started && !host_busy {
            self.entry_refresh_started = true;
            self.start_list();
        }
        self.show_contents(ui, theme, host_busy);
    }

    fn show_contents(&mut self, ui: &mut egui::Ui, theme: ThemeMode, host_busy: bool) {
        crate::material_card(ui, theme, |ui| {
            ui.label("Review local volumes, media types, and recent TRIM history. Before running, the provider rechecks current drive state. HDDs, removable drives, and volumes trimmed within the last 24 hours are excluded. Administrator privileges are required.");
        });

        let mut refresh_clicked = false;
        crate::material_card(ui, theme, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !host_busy && !self.is_busy(),
                        egui::Button::new("Refresh drives"),
                    )
                    .clicked()
                {
                    refresh_clicked = true;
                }
                for (filter, label) in [
                    (DriveFilter::All, "All drives"),
                    (DriveFilter::Ssd, "SSD / NVMe"),
                    (DriveFilter::NeedsTrim, "Recommended"),
                ] {
                    if ui.selectable_label(self.filter == filter, label).clicked() {
                        self.filter = filter;
                    }
                }
                let selected_count = self.selected_count();
                ui.label(format!("{selected_count} volume(s) selected"));
                if ui
                    .add_enabled(
                        selected_count > 0 && !host_busy && !self.is_busy() && !self.confirm_open,
                        egui::Button::new(format!("Run TRIM ({selected_count})")),
                    )
                    .clicked()
                {
                    self.confirm_open = true;
                    self.confirmed = false;
                }
            });
        });

        if self.loading {
            crate::material_card(ui, theme, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Reading local drive and TRIM status…");
                });
            });
        }
        if let Some(error) = &self.error {
            crate::material_card(ui, theme, |ui| {
                ui.colored_label(app_material::error(), error);
            });
        }
        let filtered = self
            .drives
            .iter()
            .filter(|drive| matches_filter(self.filter, drive))
            .cloned()
            .collect::<Vec<_>>();
        if filtered.is_empty() && !self.loading {
            ui.label(if self.drives.is_empty() {
                "No local volumes are available."
            } else {
                "No drives match the current filter."
            });
        }
        for drive in filtered {
            self.show_drive(ui, theme, &drive, host_busy);
        }

        self.render_activity(ui, theme);

        if self.confirm_open {
            self.show_confirmation(ui, theme, host_busy);
        }

        if refresh_clicked {
            self.start_list();
        }
    }

    fn render_activity(&self, ui: &mut egui::Ui, theme: ThemeMode) {
        if self.batch_running {
            crate::material_card(ui, theme, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        "TRIM is running. This provider operation cannot be cancelled from the UI.",
                    );
                });
            });
        }
    }

    fn selected_count(&self) -> usize {
        self.drives
            .iter()
            .filter(|drive| is_selectable(drive) && self.selected.contains(&drive.id))
            .count()
    }

    fn show_drive(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        drive: &TrimDriveInfo,
        host_busy: bool,
    ) {
        let run_state = self.run_states.get(&drive.id).copied().unwrap_or_default();
        let mut selected = self.selected.contains(&drive.id);
        crate::material_card(ui, theme, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        is_selectable(drive)
                            && run_state != RunState::Running
                            && !host_busy
                            && !self.confirm_open,
                        egui::Checkbox::new(&mut selected, ""),
                    )
                    .changed()
                {
                    if selected {
                        self.selected.insert(drive.id.clone());
                    } else {
                        self.selected.remove(&drive.id);
                    }
                    self.confirmed = false;
                }
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.strong(&drive.label);
                        ui.label(media_label(drive.media_type));
                        if let Some(bus) = &drive.bus_type {
                            ui.label(bus);
                        }
                        match drive.bitlocker_status {
                            TrimEncryptionStatus::On => ui.label("BitLocker protection on"),
                            TrimEncryptionStatus::Off => ui.label("BitLocker protection off"),
                            TrimEncryptionStatus::Unknown => ui.colored_label(
                                app_material::warning(),
                                "BitLocker protection status unknown",
                            ),
                        }
                    });
                    ui.label(format!(
                        "{} · {} total · Last TRIM: {}",
                        drive.filesystem.as_deref().unwrap_or("—"),
                        format_trim_bytes(drive.total_size),
                        format_trim_relative_time(drive.last_trim_at)
                    ));
                });
                let (status_label, color) = status_presentation(drive.status);
                ui.colored_label(color, status_label)
                    .on_hover_text(&drive.status_reason);
            });

            if let Some(result) = self.results.get(&drive.id) {
                let color = if result.success {
                    app_material::success()
                } else if result.needs_admin || result.throttled {
                    app_material::warning()
                } else {
                    app_material::error()
                };
                ui.colored_label(color, &result.summary);
                if !result.log.is_empty()
                    && ui
                        .small_button(if self.show_log.contains(&drive.id) {
                            "Hide log"
                        } else {
                            "View log"
                        })
                        .clicked()
                    && !self.show_log.remove(&drive.id)
                {
                    self.show_log.insert(drive.id.clone());
                }
                if self.show_log.contains(&drive.id) {
                    egui::ScrollArea::vertical()
                        .max_height(120.0)
                        .show(ui, |ui| {
                            ui.monospace(&result.log);
                        });
                }
            } else if run_state == RunState::Failed {
                ui.colored_label(
                    app_material::error(),
                    "No completed result was received. Refresh the drive list and verify its status before retrying.",
                );
            }
            if let Some(progress) = self.progress.get(&drive.id) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(&progress.message);
                    if (0..=100).contains(&progress.percent) {
                        ui.add(
                            egui::ProgressBar::new(progress.percent as f32 / 100.0)
                                .desired_width(180.0),
                        );
                    }
                });
            }
        });
    }

    fn show_confirmation(&mut self, ui: &mut egui::Ui, theme: ThemeMode, host_busy: bool) {
        let labels = self
            .drives
            .iter()
            .filter(|drive| is_selectable(drive) && self.selected.contains(&drive.id))
            .map(|drive| drive.label.clone())
            .collect::<Vec<_>>();
        crate::material_card(ui, theme, |ui| {
            ui.strong(format!("Confirm TRIM on: {}", labels.join(", ")));
            ui.colored_label(
                app_material::warning(),
                "This sends a ReTrim request to the selected fixed SSD volumes. The provider checks device type, support, administrator rights, and the 24-hour cooldown again before each operation.",
            );
            ui.checkbox(
                &mut self.confirmed,
                "I confirm ReTrim for the selected fixed SSD volumes",
            );
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        self.confirmed && !host_busy && !self.is_busy(),
                        egui::Button::new("Confirm and run"),
                    )
                    .clicked()
                {
                    self.start_batch();
                }
                if ui.button("Cancel").clicked() {
                    self.confirm_open = false;
                    self.confirmed = false;
                }
            });
        });
    }

    fn start_list(&mut self) {
        if self.loading || self.batch_running {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(provider.list_drives());
        });
        self.list_receiver = Some(receiver);
        self.loading = true;
        self.error = None;
    }

    fn start_batch(&mut self) {
        if self.batch_running || self.loading || !self.confirmed {
            return;
        }
        let selected = self
            .drives
            .iter()
            .filter(|drive| self.selected.contains(&drive.id) && is_selectable(drive))
            .map(|drive| drive.id.clone())
            .collect::<Vec<_>>();
        if selected.is_empty() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (result_sender, result_receiver) = mpsc::channel();
        let (progress_sender, progress_receiver) = mpsc::channel();
        for id in &selected {
            self.run_states.insert(id.clone(), RunState::Running);
        }
        thread::spawn(move || {
            let _ = result_sender.send(provider.run_trim_batch(&selected, &|item| {
                let _ = progress_sender.send(item);
            }));
        });
        self.results.clear();
        self.progress.clear();
        self.progress_receiver = Some(progress_receiver);
        self.result_receiver = Some(result_receiver);
        self.batch_running = true;
        self.confirmed = false;
        self.confirm_open = false;
        self.error = None;
    }

    fn poll_batch(&mut self, ctx: &egui::Context) {
        let mut progress_items = Vec::new();
        let mut progress_disconnected = false;
        if let Some(receiver) = &self.progress_receiver {
            loop {
                match receiver.try_recv() {
                    Ok(item) => progress_items.push(item),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        progress_disconnected = true;
                        break;
                    }
                }
            }
        }
        for item in progress_items {
            self.run_states.insert(
                item.drive_id.clone(),
                match item.phase {
                    TrimProgressPhase::Starting | TrimProgressPhase::Running => RunState::Running,
                    TrimProgressPhase::Done => RunState::Done,
                    TrimProgressPhase::Failed => RunState::Failed,
                },
            );
            self.progress.insert(item.drive_id.clone(), item);
        }
        if progress_disconnected {
            self.progress_receiver = None;
        }

        let received = self.result_receiver.as_ref().map(Receiver::try_recv);
        match received {
            Some(Ok(Ok(results))) => {
                self.result_receiver = None;
                self.batch_running = false;
                self.selected.clear();
                self.progress_receiver = None;
                for state in self.run_states.values_mut() {
                    if *state == RunState::Running {
                        *state = RunState::Failed;
                    }
                }
                for result in results {
                    self.run_states.insert(
                        result.drive_id.clone(),
                        if result.success {
                            RunState::Done
                        } else {
                            RunState::Failed
                        },
                    );
                    self.results.insert(result.drive_id.clone(), result);
                }
                self.start_list();
            }
            Some(Ok(Err(error))) => {
                self.result_receiver = None;
                self.batch_running = false;
                self.progress_receiver = None;
                for state in self.run_states.values_mut() {
                    if *state == RunState::Running {
                        *state = RunState::Failed;
                    }
                }
                self.error = Some(error);
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.result_receiver = None;
                self.batch_running = false;
                self.progress_receiver = None;
                for state in self.run_states.values_mut() {
                    if *state == RunState::Running {
                        *state = RunState::Failed;
                    }
                }
                self.error = Some("The TRIM batch worker exited unexpectedly.".to_owned());
            }
            Some(Err(TryRecvError::Empty)) | None => {}
        }
        if self.batch_running {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

fn matches_filter(filter: DriveFilter, drive: &TrimDriveInfo) -> bool {
    match filter {
        DriveFilter::All => true,
        DriveFilter::Ssd => matches!(drive.media_type, TrimMediaType::Ssd | TrimMediaType::Nvme),
        DriveFilter::NeedsTrim => drive.status == TrimStatus::Recommended,
    }
}

fn media_label(media_type: TrimMediaType) -> &'static str {
    match media_type {
        TrimMediaType::Ssd => "SSD",
        TrimMediaType::Nvme => "NVMe",
        TrimMediaType::Hdd => "HDD",
        TrimMediaType::Unknown => "Unknown media",
    }
}

fn status_presentation(status: TrimStatus) -> (&'static str, Color32) {
    match status {
        TrimStatus::RecentlyTrimmed => ("Recently trimmed", app_material::success()),
        TrimStatus::Ok => ("Healthy", Color32::GRAY),
        TrimStatus::Recommended => ("Recommended", app_material::warning()),
        TrimStatus::NotApplicable => ("Not applicable", Color32::GRAY),
        TrimStatus::Disabled => ("Unavailable", app_material::error()),
        TrimStatus::Unknown => ("Unknown", Color32::GRAY),
    }
}

fn format_trim_bytes(bytes: u64) -> String {
    let units = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < units.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", bytes, units[unit])
    } else {
        format!("{size:.1} {}", units[unit])
    }
}

fn format_trim_relative_time(timestamp: Option<i64>) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    format_trim_relative_time_at(timestamp, now)
}

fn format_trim_relative_time_at(timestamp: Option<i64>, now: i64) -> String {
    let Some(timestamp) = timestamp else {
        return "Never recorded".to_owned();
    };
    let elapsed = now.saturating_sub(timestamp).max(0);
    let day = 24 * 60 * 60 * 1000;
    if elapsed < 60 * 60 * 1000 {
        let hours = elapsed / (60 * 60 * 1000);
        if hours == 0 {
            "Just now".to_owned()
        } else {
            format!("{hours}h ago")
        }
    } else if elapsed < day {
        format!("{}h ago", elapsed / (60 * 60 * 1000))
    } else if elapsed < 30 * day {
        let days = elapsed / day;
        if days == 1 {
            "Yesterday".to_owned()
        } else {
            format!("{days}d ago")
        }
    } else if elapsed < 365 * day {
        format!(
            "{}mo ago",
            (elapsed as f64 / (30 * day) as f64).round() as i64
        )
    } else {
        format!(
            "{}y ago",
            (elapsed as f64 / (365 * day) as f64).round() as i64
        )
    }
}
