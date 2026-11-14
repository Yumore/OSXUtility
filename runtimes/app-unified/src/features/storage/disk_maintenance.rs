use app_core::kudu_disk_maintenance::{
    is_selectable, KuduDiskMaintenanceProvider, TrimDriveInfo, TrimEncryptionStatus, TrimMediaType,
    TrimProgress, TrimProgressPhase, TrimRunResult, TrimStatus, TrimSupport,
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

    pub(super) fn render(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        host_busy: bool,
    ) {
        if !self.entry_refresh_started && !host_busy {
            self.entry_refresh_started = true;
            self.start_list();
        }
        self.show_contents(ui, theme, language, host_busy);
    }

    fn show_contents(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        host_busy: bool,
    ) {
        crate::material_card(ui, theme, |ui| {
            ui.label(crate::language::text(
                language,
                "cleanup_disk_maintenance_description",
            ));
        });

        let mut refresh_clicked = false;
        crate::material_card(ui, theme, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !host_busy && !self.is_busy(),
                        egui::Button::new(crate::language::text(
                            language,
                            "disk_maintenance_refresh",
                        )),
                    )
                    .clicked()
                {
                    refresh_clicked = true;
                }
                for (filter, label) in [
                    (
                        DriveFilter::All,
                        crate::language::text(language, "disk_maintenance_filter_all"),
                    ),
                    (
                        DriveFilter::Ssd,
                        crate::language::text(language, "disk_maintenance_filter_ssd"),
                    ),
                    (
                        DriveFilter::NeedsTrim,
                        crate::language::text(language, "disk_maintenance_filter_recommended"),
                    ),
                ] {
                    if ui.selectable_label(self.filter == filter, label).clicked() {
                        self.filter = filter;
                    }
                }
                let selected_count = self.selected_count();
                ui.label(
                    crate::language::text(language, "disk_maintenance_selected_count")
                        .replace("{count}", &selected_count.to_string()),
                );
                if ui
                    .add_enabled(
                        selected_count > 0 && !host_busy && !self.is_busy() && !self.confirm_open,
                        egui::Button::new(
                            crate::language::text(language, "disk_maintenance_run_trim")
                                .replace("{count}", &selected_count.to_string()),
                        ),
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
                    ui.label(crate::language::text(language, "disk_maintenance_loading"));
                });
            });
        }
        if let Some(error) = &self.error {
            crate::material_card(ui, theme, |ui| {
                ui.colored_label(
                    app_material::error(),
                    localized_disk_maintenance_message(language, error),
                );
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
                crate::language::text(language, "disk_maintenance_empty")
            } else {
                crate::language::text(language, "disk_maintenance_no_matches")
            });
        }
        for drive in filtered {
            self.show_drive(ui, theme, language, &drive, host_busy);
        }

        self.render_activity(ui, theme, language);

        if self.confirm_open {
            self.show_confirmation(ui, theme, language, host_busy);
        }

        if refresh_clicked {
            self.start_list();
        }
    }

    fn render_activity(
        &self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
        if self.batch_running {
            crate::material_card(ui, theme, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::language::text(
                        language,
                        "disk_maintenance_running_uncancellable",
                    ));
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
        language: crate::language::Language,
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
                        ui.label(media_label(language, drive.media_type));
                        if let Some(bus) = &drive.bus_type {
                            ui.label(bus);
                        }
                        match drive.bitlocker_status {
                            TrimEncryptionStatus::On => ui.label(crate::language::text(
                                language,
                                "disk_maintenance_bitlocker_on",
                            )),
                            TrimEncryptionStatus::Off => ui.label(crate::language::text(
                                language,
                                "disk_maintenance_bitlocker_off",
                            )),
                            TrimEncryptionStatus::Unknown => ui.colored_label(
                                app_material::warning(),
                                crate::language::text(
                                    language,
                                    "disk_maintenance_bitlocker_unknown",
                                ),
                            ),
                        }
                    });
                    ui.label(
                        crate::language::text(language, "disk_maintenance_drive_summary")
                            .replace("{filesystem}", drive.filesystem.as_deref().unwrap_or("—"))
                            .replace("{total}", &format_trim_bytes(drive.total_size))
                            .replace(
                                "{last}",
                                &format_trim_relative_time(drive.last_trim_at, language),
                            ),
                    );
                });
                let (status_label, color) = status_presentation(language, drive.status);
                ui.colored_label(color, status_label)
                    .on_hover_text(localized_status_reason(language, drive));
            });

            if let Some(result) = self.results.get(&drive.id) {
                let color = if result.success {
                    app_material::success()
                } else if result.needs_admin || result.throttled {
                    app_material::warning()
                } else {
                    app_material::error()
                };
                ui.colored_label(
                    color,
                    localized_disk_maintenance_message(language, &result.summary),
                );
                if !result.log.is_empty()
                    && ui
                        .small_button(if self.show_log.contains(&drive.id) {
                            crate::language::text(language, "disk_maintenance_hide_log")
                        } else {
                            crate::language::text(language, "disk_maintenance_view_log")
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
                    crate::language::text(language, "disk_maintenance_missing_result"),
                );
            }
            if let Some(progress) = self.progress.get(&drive.id) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(localized_disk_maintenance_message(
                        language,
                        &progress.message,
                    ));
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

    fn show_confirmation(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        host_busy: bool,
    ) {
        let labels = self
            .drives
            .iter()
            .filter(|drive| is_selectable(drive) && self.selected.contains(&drive.id))
            .map(|drive| drive.label.clone())
            .collect::<Vec<_>>();
        crate::material_card(ui, theme, |ui| {
            ui.strong(
                crate::language::text(language, "disk_maintenance_confirm_title")
                    .replace("{drives}", &labels.join(", ")),
            );
            ui.colored_label(
                app_material::warning(),
                crate::language::text(language, "disk_maintenance_confirm_warning"),
            );
            ui.checkbox(
                &mut self.confirmed,
                crate::language::text(language, "disk_maintenance_confirm_checkbox"),
            );
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        self.confirmed && !host_busy && !self.is_busy(),
                        egui::Button::new(crate::language::text(
                            language,
                            "disk_maintenance_confirm_run",
                        )),
                    )
                    .clicked()
                {
                    self.start_batch();
                }
                if ui
                    .button(crate::language::text(language, "disk_maintenance_cancel"))
                    .clicked()
                {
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

fn media_label(language: crate::language::Language, media_type: TrimMediaType) -> &'static str {
    match media_type {
        TrimMediaType::Ssd => "SSD",
        TrimMediaType::Nvme => "NVMe",
        TrimMediaType::Hdd => "HDD",
        TrimMediaType::Unknown => crate::language::text(language, "disk_maintenance_media_unknown"),
    }
}

fn status_presentation(
    language: crate::language::Language,
    status: TrimStatus,
) -> (&'static str, Color32) {
    match status {
        TrimStatus::RecentlyTrimmed => (
            crate::language::text(language, "disk_maintenance_status_recent"),
            app_material::success(),
        ),
        TrimStatus::Ok => (
            crate::language::text(language, "disk_maintenance_status_healthy"),
            Color32::GRAY,
        ),
        TrimStatus::Recommended => (
            crate::language::text(language, "disk_maintenance_status_recommended"),
            app_material::warning(),
        ),
        TrimStatus::NotApplicable => (
            crate::language::text(language, "disk_maintenance_status_not_applicable"),
            Color32::GRAY,
        ),
        TrimStatus::Disabled => (
            crate::language::text(language, "disk_maintenance_status_unavailable"),
            app_material::error(),
        ),
        TrimStatus::Unknown => (
            crate::language::text(language, "disk_maintenance_status_unknown"),
            Color32::GRAY,
        ),
    }
}

fn localized_status_reason(language: crate::language::Language, drive: &TrimDriveInfo) -> String {
    let key = match drive.status {
        TrimStatus::NotApplicable if drive.trim_support == TrimSupport::MacosManaged => {
            Some("disk_maintenance_reason_os_managed")
        }
        TrimStatus::NotApplicable if drive.media_type == TrimMediaType::Hdd => {
            Some("disk_maintenance_reason_hdd")
        }
        TrimStatus::NotApplicable if drive.is_removable => {
            Some("disk_maintenance_reason_removable")
        }
        TrimStatus::Disabled if drive.trim_support == TrimSupport::Unsupported => {
            Some("disk_maintenance_reason_unsupported")
        }
        TrimStatus::Disabled => Some("disk_maintenance_reason_disabled"),
        TrimStatus::Unknown if drive.media_type == TrimMediaType::Unknown => {
            Some("disk_maintenance_reason_media_unknown")
        }
        TrimStatus::Unknown if drive.last_trim_at.is_none() => {
            Some("disk_maintenance_reason_no_history")
        }
        TrimStatus::RecentlyTrimmed => Some("disk_maintenance_reason_recent"),
        TrimStatus::Recommended
            if drive
                .estimated_discard_bytes
                .is_some_and(|bytes| bytes > 1024 * 1024 * 1024) =>
        {
            Some("disk_maintenance_reason_discard")
        }
        TrimStatus::Recommended => Some("disk_maintenance_reason_old"),
        TrimStatus::Ok => Some("disk_maintenance_reason_healthy"),
        TrimStatus::Unknown | TrimStatus::NotApplicable => None,
    };
    if let Some(key) = key {
        if key == "disk_maintenance_reason_discard" {
            let gib = drive.estimated_discard_bytes.unwrap_or_default() as f64 / 1_073_741_824.0;
            return crate::language::text(language, key).replace("{gib}", &format!("{gib:.1}"));
        }
        return crate::language::text(language, key).to_owned();
    }
    drive.status_reason.clone()
}

fn localized_disk_maintenance_message(
    language: crate::language::Language,
    message: &str,
) -> String {
    let exact_messages = [
        (
            "The disk maintenance worker exited unexpectedly.",
            "disk_maintenance_error_worker",
        ),
        (
            "The TRIM batch worker exited unexpectedly.",
            "disk_maintenance_error_batch_worker",
        ),
        (
            "Throttled — this drive was trimmed less than 24 hours ago.",
            "disk_maintenance_result_throttled",
        ),
        (
            "Administrator privileges are required to run TRIM.",
            "disk_maintenance_error_admin",
        ),
        (
            "The filesystem or device does not support TRIM/DISCARD.",
            "disk_maintenance_reason_unsupported",
        ),
        (
            "TRIM is disabled on this drive.",
            "disk_maintenance_reason_disabled",
        ),
        (
            "The storage volume has no WMI object path; ReTrim was not run.",
            "disk_maintenance_error_missing_wmi_path",
        ),
        ("Unknown drive", "disk_maintenance_error_unknown_drive"),
        (
            "Invalid drive letter",
            "disk_maintenance_error_invalid_drive",
        ),
        (
            "TRIM is not applicable to HDDs.",
            "disk_maintenance_reason_hdd",
        ),
        (
            "Unable to confirm the physical media type; TRIM was not run.",
            "disk_maintenance_error_media_unknown",
        ),
        (
            "The volume is not confirmed as a fixed drive; TRIM was not run.",
            "disk_maintenance_error_not_fixed",
        ),
        (
            "TRIM is not run on removable drives.",
            "disk_maintenance_reason_removable",
        ),
        (
            "Missing drive letter",
            "disk_maintenance_error_missing_letter",
        ),
        (
            "The volume could not be uniquely identified; ReTrim was not run.",
            "disk_maintenance_error_ambiguous_volume",
        ),
        (
            "一次最多只能选择 26 个盘符。",
            "disk_maintenance_error_max_drives",
        ),
        (
            "磁盘维护状态锁已损坏。",
            "disk_maintenance_error_state_lock",
        ),
        (
            "另一批 TRIM 操作正在运行。",
            "disk_maintenance_error_already_running",
        ),
    ];
    if let Some((_, key)) = exact_messages
        .iter()
        .find(|(candidate, _)| *candidate == message)
    {
        return crate::language::text(language, key).to_owned();
    }
    for (prefix, key) in [
        (
            "TRIM completed, but its run history could not be saved: ",
            "disk_maintenance_result_history_prefix",
        ),
        (
            "TRIM completed successfully on ",
            "disk_maintenance_result_success_prefix",
        ),
        ("ReTrim failed on ", "disk_maintenance_result_failed_prefix"),
        (
            "Starting TRIM on ",
            "disk_maintenance_progress_start_prefix",
        ),
    ] {
        if let Some(detail) = message.strip_prefix(prefix) {
            return format!("{}{detail}", crate::language::text(language, key));
        }
    }
    message.to_owned()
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

fn format_trim_relative_time(
    timestamp: Option<i64>,
    language: crate::language::Language,
) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    format_trim_relative_time_at(timestamp, now, language)
}

fn format_trim_relative_time_at(
    timestamp: Option<i64>,
    now: i64,
    language: crate::language::Language,
) -> String {
    let Some(timestamp) = timestamp else {
        return crate::language::text(language, "disk_maintenance_never_recorded").to_owned();
    };
    let elapsed = now.saturating_sub(timestamp).max(0);
    let day = 24 * 60 * 60 * 1000;
    if elapsed < 60 * 60 * 1000 {
        let hours = elapsed / (60 * 60 * 1000);
        if hours == 0 {
            crate::language::text(language, "disk_maintenance_just_now").to_owned()
        } else {
            crate::language::text(language, "disk_maintenance_hours_ago")
                .replace("{count}", &hours.to_string())
        }
    } else if elapsed < day {
        crate::language::text(language, "disk_maintenance_hours_ago")
            .replace("{count}", &(elapsed / (60 * 60 * 1000)).to_string())
    } else if elapsed < 30 * day {
        let days = elapsed / day;
        if days == 1 {
            crate::language::text(language, "disk_maintenance_yesterday").to_owned()
        } else {
            crate::language::text(language, "disk_maintenance_days_ago")
                .replace("{count}", &days.to_string())
        }
    } else if elapsed < 365 * day {
        crate::language::text(language, "disk_maintenance_months_ago").replace(
            "{count}",
            &((elapsed as f64 / (30 * day) as f64).round() as i64).to_string(),
        )
    } else {
        crate::language::text(language, "disk_maintenance_years_ago").replace(
            "{count}",
            &((elapsed as f64 / (365 * day) as f64).round() as i64).to_string(),
        )
    }
}
