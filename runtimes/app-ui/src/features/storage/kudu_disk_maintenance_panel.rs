use app_core::kudu_disk_maintenance::{
    is_selectable, KuduDiskMaintenanceProvider, TrimDriveInfo, TrimEncryptionStatus, TrimMediaType,
    TrimProgress, TrimProgressPhase, TrimRunResult, TrimStatus,
};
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

pub struct KuduDiskMaintenancePanel {
    provider: Arc<dyn KuduDiskMaintenanceProvider>,
    drives: Vec<TrimDriveInfo>,
    loaded: bool,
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
}

impl KuduDiskMaintenancePanel {
    pub fn new(provider: Arc<dyn KuduDiskMaintenanceProvider>) -> Self {
        Self {
            provider,
            drives: Vec::new(),
            loaded: false,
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
        }
    }

    pub fn is_busy(&self) -> bool {
        self.loading || self.batch_running
    }

    pub(crate) fn current_task_progress(
        &self,
    ) -> Option<crate::background_task_center::PanelTaskProgress> {
        if self.batch_running && !self.progress.is_empty() {
            let message = self
                .progress
                .iter()
                .map(|(drive_id, progress)| {
                    format!("{}：{}% {}", drive_id, progress.percent, progress.message)
                })
                .collect::<Vec<_>>()
                .join("；");
            return Some(crate::background_task_center::PanelTaskProgress::new(
                "磁盘维护",
                None,
                None,
                message,
            ));
        }
        None
    }

    pub fn refresh_on_entry(&mut self) {
        self.start_list();
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        let received = self.list_receiver.as_ref().map(Receiver::try_recv);
        match received {
            Some(Ok(Ok(drives))) => {
                self.list_receiver = None;
                self.loading = false;
                self.loaded = true;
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
                self.loaded = true;
                self.error = Some(error);
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.list_receiver = None;
                self.loading = false;
                self.error = Some("读取磁盘维护信息的任务意外退出。".to_owned());
            }
            Some(Err(TryRecvError::Empty)) | None => {}
        }
        if self.loading {
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        self.poll_batch(ctx);
    }

    pub fn show(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        self.show_contents(ui, host_busy);
    }

    fn show_contents(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.label("检查本机卷与物理介质，查看 TRIM 最近执行时间。运行前会重新读取磁盘信息；HDD、可移动盘和 24 小时内已执行的卷不会运行。此操作需要管理员权限。");

        let mut refresh_clicked = false;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!host_busy && !self.is_busy(), egui::Button::new("刷新磁盘"))
                .clicked()
            {
                refresh_clicked = true;
            }
            for (filter, label) in [
                (DriveFilter::All, "全部"),
                (DriveFilter::Ssd, "SSD / NVMe"),
                (DriveFilter::NeedsTrim, "建议运行"),
            ] {
                if ui.selectable_label(self.filter == filter, label).clicked() {
                    self.filter = filter;
                }
            }
            let selected_count = self.selected_count();
            ui.label(format!("已选择 {selected_count} 个卷"));
            if ui
                .add_enabled(
                    selected_count > 0 && !host_busy && !self.is_busy(),
                    egui::Button::new(format!("运行 TRIM ({selected_count})")),
                )
                .clicked()
            {
                self.confirm_open = true;
                self.confirmed = false;
            }
        });

        if let Some(error) = &self.error {
            ui.colored_label(crate::material::error(), error);
        }
        let filtered = self
            .drives
            .iter()
            .filter(|drive| matches_filter(self.filter, drive))
            .cloned()
            .collect::<Vec<_>>();
        if filtered.is_empty() && !self.loading {
            ui.label(if self.drives.is_empty() {
                "没有可显示的本机卷。"
            } else {
                "当前筛选条件下没有磁盘。"
            });
        }
        for drive in filtered {
            self.show_drive(ui, &drive, host_busy);
        }

        if self.confirm_open {
            self.show_confirmation(ui, host_busy);
        }

        if refresh_clicked {
            self.start_list();
        }
    }

    fn selected_count(&self) -> usize {
        self.drives
            .iter()
            .filter(|drive| is_selectable(drive) && self.selected.contains(&drive.id))
            .count()
    }

    fn show_drive(&mut self, ui: &mut egui::Ui, drive: &TrimDriveInfo, host_busy: bool) {
        let run_state = self.run_states.get(&drive.id).copied().unwrap_or_default();
        let mut selected = self.selected.contains(&drive.id);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        is_selectable(drive) && run_state != RunState::Running && !host_busy,
                        egui::Checkbox::new(&mut selected, ""),
                    )
                    .changed()
                {
                    if selected {
                        self.selected.insert(drive.id.clone());
                    } else {
                        self.selected.remove(&drive.id);
                    }
                }
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.strong(&drive.label);
                        ui.label(media_label(drive.media_type));
                        if let Some(bus) = &drive.bus_type {
                            ui.label(bus);
                        }
                        match drive.bitlocker_status {
                            TrimEncryptionStatus::On => ui.label("BitLocker 保护已开启"),
                            TrimEncryptionStatus::Off => ui.label("BitLocker 保护已关闭"),
                            TrimEncryptionStatus::Unknown => ui.colored_label(
                                crate::material::warning(),
                                "BitLocker 保护状态未知",
                            ),
                        }
                    });
                    ui.label(format!(
                        "{} · 总量 {} · 最近 TRIM：{}",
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
                    crate::material::success()
                } else if result.needs_admin || result.throttled {
                    crate::material::warning()
                } else {
                    crate::material::error()
                };
                ui.colored_label(color, &result.summary);
                if !result.log.is_empty()
                    && ui
                        .small_button(if self.show_log.contains(&drive.id) {
                            "隐藏日志"
                        } else {
                            "查看日志"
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
            }
        });
    }

    fn show_confirmation(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.separator();
        let labels = self
            .drives
            .iter()
            .filter(|drive| is_selectable(drive) && self.selected.contains(&drive.id))
            .map(|drive| drive.label.clone())
            .collect::<Vec<_>>();
        ui.strong(format!("确认对这些卷运行 TRIM：{}", labels.join("、")));
        ui.checkbox(
            &mut self.confirmed,
            "我确认对所选固定 SSD 卷执行 ReTrim 操作",
        );
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.confirmed && !host_busy && !self.is_busy(),
                    egui::Button::new("确认运行"),
                )
                .clicked()
            {
                self.start_batch();
            }
            if ui.button("取消").clicked() {
                self.confirm_open = false;
                self.confirmed = false;
            }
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
                self.error = Some(error);
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.result_receiver = None;
                self.batch_running = false;
                self.progress_receiver = None;
                self.error = Some("TRIM 批次任务意外退出。".to_owned());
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
        TrimMediaType::Unknown => "未知介质",
    }
}

fn status_presentation(status: TrimStatus) -> (&'static str, Color32) {
    match status {
        TrimStatus::RecentlyTrimmed => ("最近已运行", crate::material::success()),
        TrimStatus::Ok => ("正常", Color32::GRAY),
        TrimStatus::Recommended => ("建议运行", crate::material::warning()),
        TrimStatus::NotApplicable => ("不适用", Color32::GRAY),
        TrimStatus::Disabled => ("不可用", crate::material::error()),
        TrimStatus::Unknown => ("未知", Color32::GRAY),
    }
}

fn format_trim_bytes(bytes: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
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
        return "从未记录".to_owned();
    };
    let elapsed = now.saturating_sub(timestamp).max(0);
    let day = 24 * 60 * 60 * 1000;
    if elapsed < 60 * 60 * 1000 {
        let hours = elapsed / (60 * 60 * 1000);
        if hours == 0 {
            "刚刚".to_owned()
        } else {
            format!("{hours} 小时前")
        }
    } else if elapsed < day {
        format!("{} 小时前", elapsed / (60 * 60 * 1000))
    } else if elapsed < 30 * day {
        let days = elapsed / day;
        if days == 1 {
            "昨天".to_owned()
        } else {
            format!("{days} 天前")
        }
    } else if elapsed < 365 * day {
        format!(
            "{} 个月前",
            (elapsed as f64 / (30 * day) as f64).round() as i64
        )
    } else {
        format!(
            "{} 年前",
            (elapsed as f64 / (365 * day) as f64).round() as i64
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive(media_type: TrimMediaType, status: TrimStatus) -> TrimDriveInfo {
        TrimDriveInfo {
            id: "C:".to_owned(),
            letter: Some('C'),
            label: "System".to_owned(),
            total_size: 1,
            free_space: 1,
            media_type,
            bus_type: None,
            filesystem: Some("NTFS".to_owned()),
            is_fixed: true,
            is_removable: false,
            is_encrypted: false,
            bitlocker_status: TrimEncryptionStatus::Unknown,
            trim_support: app_core::kudu_disk_maintenance::TrimSupport::Supported,
            status,
            status_reason: String::new(),
            last_trim_at: None,
            estimated_discard_bytes: None,
        }
    }

    #[test]
    fn filters_match_all_ssd_and_recommended_drives() {
        let ssd = drive(TrimMediaType::Ssd, TrimStatus::Recommended);
        let nvme = drive(TrimMediaType::Nvme, TrimStatus::Ok);
        let hdd = drive(TrimMediaType::Hdd, TrimStatus::Recommended);

        assert!(matches_filter(DriveFilter::All, &hdd));
        assert!(matches_filter(DriveFilter::Ssd, &ssd));
        assert!(matches_filter(DriveFilter::Ssd, &nvme));
        assert!(!matches_filter(DriveFilter::Ssd, &hdd));
        assert!(matches_filter(DriveFilter::NeedsTrim, &hdd));
        assert!(!matches_filter(DriveFilter::NeedsTrim, &nvme));
    }

    #[test]
    fn relative_time_keeps_upstream_thresholds_and_future_timestamp_behavior() {
        const DAY: i64 = 24 * 60 * 60 * 1000;
        let now = 1_000 * DAY;

        assert_eq!(format_trim_relative_time_at(None, now), "从未记录");
        assert_eq!(format_trim_relative_time_at(Some(now + 1), now), "刚刚");
        assert_eq!(format_trim_relative_time_at(Some(now - DAY), now), "昨天");
        assert_eq!(
            format_trim_relative_time_at(Some(now - 2 * DAY), now),
            "2 天前"
        );
    }

    #[test]
    fn byte_format_uses_binary_units_and_one_decimal() {
        assert_eq!(format_trim_bytes(1), "1 B");
        assert_eq!(format_trim_bytes(1024), "1.0 KB");
        assert_eq!(format_trim_bytes(1_572_864), "1.5 MB");
    }
}
