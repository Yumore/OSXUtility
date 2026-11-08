use app_core::cancellation::CancellationToken;
use app_core::kudu_storage_history::{
    KuduStorageHistoryProvider, StorageCaptureProgress, StorageCaptureResult,
    StorageComparisonPage, StorageHistoryList, StorageSnapshotStatus,
};
use crate::responsive_layout;
use eframe::egui::{self, Color32, ComboBox, ProgressBar};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const PAGE_SIZE: usize = 50;

type ListResult = Result<StorageHistoryList, String>;
type CaptureResult = Result<StorageCaptureResult, String>;
type CompareResult = Result<StorageComparisonPage, String>;
type ActionResult = Result<String, String>;

/// Owns the storage-history UI state and its asynchronous provider interactions.
///
/// The host must call `poll_background` every UI tick, including while this panel is
/// hidden, to preserve daily capture scheduling and completion handling.
pub struct KuduStorageHistoryPanel {
    provider: Arc<dyn KuduStorageHistoryProvider>,
    scope: String,
    daily: bool,
    growth_gib: String,
    free_percent: String,
    offset: usize,
    list: Option<StorageHistoryList>,
    list_receiver: Option<mpsc::Receiver<ListResult>>,
    loading: bool,
    daily_receiver: Option<mpsc::Receiver<Result<Option<StorageCaptureResult>, String>>>,
    daily_running: bool,
    last_daily_check: Instant,
    capture_receiver: Option<mpsc::Receiver<CaptureResult>>,
    capture_cancellation: CancellationToken,
    capture_progress: Arc<Mutex<Option<StorageCaptureProgress>>>,
    capture_running: bool,
    action_receiver: Option<mpsc::Receiver<ActionResult>>,
    action_running: bool,
    action_message: Option<String>,
    error: Option<String>,
    before: String,
    after: String,
    comparison: Option<StorageComparisonPage>,
    compare_receiver: Option<mpsc::Receiver<CompareResult>>,
    compare_running: bool,
    compare_offset: usize,
    delete_target: Option<(String, bool)>,
    delete_confirmed: bool,
}

impl KuduStorageHistoryPanel {
    pub fn new(provider: Arc<dyn KuduStorageHistoryProvider>) -> Self {
        Self {
            provider,
            scope: String::new(),
            daily: false,
            growth_gib: String::new(),
            free_percent: String::new(),
            offset: 0,
            list: None,
            list_receiver: None,
            loading: false,
            daily_receiver: None,
            daily_running: false,
            last_daily_check: Instant::now(),
            capture_receiver: None,
            capture_cancellation: CancellationToken::default(),
            capture_progress: Arc::new(Mutex::new(None)),
            capture_running: false,
            action_receiver: None,
            action_running: false,
            action_message: None,
            error: None,
            before: String::new(),
            after: String::new(),
            comparison: None,
            compare_receiver: None,
            compare_running: false,
            compare_offset: 0,
            delete_target: None,
            delete_confirmed: false,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.loading
            || self.daily_running
            || self.capture_running
            || self.action_running
            || self.compare_running
    }

    pub(crate) fn current_task_progress(&self) -> Option<crate::background_task_center::PanelTaskProgress> {
        if !self.capture_running {
            return None;
        }
        let progress = self.capture_progress.lock().ok()?.clone()?;
        Some(crate::background_task_center::PanelTaskProgress::new(
            "采集存储快照",
            None,
            None,
            format!(
                "当前路径：{}；已扫描 {} 个目录、统计 {} 个文件和 {} 字节；跳过 {} 项，错误 {} 项。",
                progress.current_path,
                progress.directories_scanned,
                progress.files_counted,
                progress.bytes_counted,
                progress.skipped,
                progress.errors
            ),
        ))
    }

    pub fn refresh_on_entry(&mut self) {
        if !self.is_busy() {
            self.start_list();
        }
    }

    /// Polls asynchronous operations and runs the idle daily-capture check.
    /// Call this even when the panel is not currently visible.
    pub fn poll_background(&mut self, context: &egui::Context, globally_busy: bool) {
        self.poll_list(context);
        self.poll_daily(context);
        self.poll_capture(context);
        self.poll_action(context);
        self.poll_compare(context);

        self.start_daily_check(globally_busy);
    }

    pub fn show(&mut self, ui: &mut egui::Ui, globally_busy: bool) {
        self.show_contents(ui, globally_busy);
    }

    fn show_contents(&mut self, ui: &mut egui::Ui, globally_busy: bool) {
        let busy = globally_busy || self.is_busy();

        ui.label("跟踪本地文件夹的逻辑文件大小与卷剩余空间，支持手动快照、90 天历史、快照比较及 JSON 导出。扫描跳过链接、跨卷目录、Kudu 排除路径和自身存储目录。");
        responsive_layout::field_row(ui, |ui| {
            let scopes = self
                .list
                .as_ref()
                .map(|list| list.scopes.clone())
                .unwrap_or_default();
            let selected = scopes
                .iter()
                .find(|scope| scope.id == self.scope)
                .map(|scope| scope.name.as_str())
                .unwrap_or("选择已跟踪文件夹");
            responsive_layout::field_group(ui, "跟踪文件夹", 190.0, |ui, width| {
                ComboBox::from_id_source("kudu_storage_history_scope")
                    .width(width.min(260.0))
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        for scope in &scopes {
                            if ui
                                .selectable_value(&mut self.scope, scope.id.clone(), &scope.name)
                                .changed()
                            {
                                self.offset = 0;
                                self.before.clear();
                                self.after.clear();
                                self.comparison = None;
                                self.start_list();
                            }
                        }
                    });
            });
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!busy, egui::Button::new("添加跟踪文件夹…"))
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                    let path = path.to_string_lossy().into_owned();
                    self.start_action(globally_busy, move |provider| {
                        provider
                            .add_scope(&path)?
                            .ok_or_else(|| "已取消添加文件夹。".to_owned())?;
                        Ok("已添加或更新跟踪文件夹。".to_owned())
                    });
                }
            }
            if ui
                .add_enabled(
                    !busy,
                    egui::Button::new("刷新"),
                )
                .clicked()
            {
                self.start_list();
            }
            if ui
                .add_enabled(
                    !busy && !self.scope.is_empty(),
                    egui::Button::new("采集快照"),
                )
                .clicked()
            {
                self.start_capture(globally_busy);
            }
            if ui
                .add_enabled(self.capture_running, egui::Button::new("取消采集"))
                .clicked()
            {
                self.provider.cancel_capture();
                self.capture_cancellation.cancel();
            }
        });

        if !self.scope.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.daily, "空闲时每日自动采集");
            });
            responsive_layout::field_row(ui, |ui| {
                responsive_layout::field_group(ui, "增长提醒 GiB", 80.0, |ui, width| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.growth_gib)
                            .desired_width(width.min(100.0))
                            .hint_text("关闭"),
                    );
                });
                responsive_layout::field_group(ui, "剩余空间提醒 %", 70.0, |ui, width| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.free_percent)
                            .desired_width(width.min(80.0))
                            .hint_text("关闭"),
                    );
                });
            });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!busy, egui::Button::new("保存跟踪设置"))
                    .clicked()
                {
                    let growth = parse_growth_alert(&self.growth_gib);
                    let free = parse_free_alert(&self.free_percent);
                    match (growth, free) {
                        (Ok(growth), Ok(free)) => {
                            let id = self.scope.clone();
                            let daily = self.daily;
                            self.start_action(globally_busy, move |provider| {
                                provider
                                    .configure_scope(&id, daily, growth, free)
                                    .map(|_| "跟踪设置已保存。".to_owned())
                            });
                        }
                        (Err(error), _) | (_, Err(error)) => self.error = Some(error),
                    }
                }
            });
        }

        if let Some(error) = &self.error {
            ui.colored_label(crate::material::error(), error);
        }
        if let Some(message) = &self.action_message {
            ui.colored_label(Color32::from_rgb(46, 125, 50), message);
        }

        if let Some(list) = self.list.clone() {
            self.show_snapshots(ui, list, globally_busy);
        }
        self.show_delete_confirmation(ui, globally_busy);
    }

    fn show_snapshots(&mut self, ui: &mut egui::Ui, list: StorageHistoryList, globally_busy: bool) {
        let busy = globally_busy || self.is_busy();
        if !self.scope.is_empty() {
            if let Some(projection) = &list.projection {
                ui.label(format!(
                    "按 {} 个每日样本估算，卷剩余空间约 {:.0} 天后耗尽（增长 {:.2} MiB/天，R² {:.2}）。",
                    projection.observations,
                    projection.days_remaining,
                    projection.bytes_per_day / 1_048_576.0,
                    projection.r_squared
                ));
            } else {
                ui.label("容量趋势需要至少 7 天的稳定每日样本；预测仅供参考。");
            }
        }
        let maximum = list
            .snapshots
            .iter()
            .map(|snapshot| snapshot.total_bytes)
            .max()
            .unwrap_or(1)
            .max(1);
        for snapshot in &list.snapshots {
            let status = match snapshot.status {
                StorageSnapshotStatus::Complete => "完整",
                StorageSnapshotStatus::Partial => "部分",
                StorageSnapshotStatus::Cancelled => "已取消",
                StorageSnapshotStatus::Unavailable => "不可用",
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "{} · {} · {:.2} GiB · 卷剩余 {}",
                    snapshot.created_at,
                    status,
                    snapshot.total_bytes as f64 / 1_073_741_824.0,
                    snapshot
                        .volume_free
                        .map(|bytes| format!("{:.2} GiB", bytes as f64 / 1_073_741_824.0))
                        .unwrap_or_else(|| "未知".to_owned())
                ));
                ui.add(
                    ProgressBar::new(snapshot.total_bytes as f32 / maximum as f32)
                        .desired_width(90.0),
                );
                if ui
                    .small_button(if self.before == snapshot.id {
                        "已选为之前"
                    } else {
                        "之前"
                    })
                    .clicked()
                {
                    self.before = snapshot.id.clone();
                    self.comparison = None;
                }
                if ui
                    .small_button(if self.after == snapshot.id {
                        "已选为之后"
                    } else {
                        "之后"
                    })
                    .clicked()
                {
                    self.after = snapshot.id.clone();
                    self.comparison = None;
                }
                if ui.small_button("导出 JSON").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("kudu-storage-snapshot.json")
                        .save_file()
                    {
                        let id = snapshot.id.clone();
                        let destination = path.to_string_lossy().into_owned();
                        self.start_action(globally_busy, move |provider| {
                            provider
                                .export(&id, &destination)
                                .map(|_| "存储快照已导出。".to_owned())
                        });
                    }
                }
                if ui.small_button("删除快照").clicked() {
                    self.delete_target = Some((snapshot.id.clone(), false));
                    self.delete_confirmed = false;
                }
            });
            if let Some(reason) = &snapshot.reason {
                ui.weak(reason);
            }
        }

        ui.horizontal(|ui| {
            if ui
                .add_enabled(!busy && self.offset > 0, egui::Button::new("上一页"))
                .clicked()
            {
                self.offset = self.offset.saturating_sub(PAGE_SIZE);
                self.start_list();
            }
            if list.total > 0 {
                ui.label(format!(
                    "{}–{} / {}",
                    self.offset + 1,
                    (self.offset + PAGE_SIZE).min(list.total),
                    list.total
                ));
            }
            if ui
                .add_enabled(
                    !busy && self.offset + PAGE_SIZE < list.total,
                    egui::Button::new("下一页"),
                )
                .clicked()
            {
                self.offset += PAGE_SIZE;
                self.start_list();
            }
            if ui.small_button("删除跟踪文件夹").clicked() && !self.scope.is_empty() {
                self.delete_target = Some((self.scope.clone(), true));
                self.delete_confirmed = false;
            }
        });

        ui.horizontal(|ui| {
            ui.label("比较前后快照：");
            ui.label(if self.before.is_empty() {
                "未选择"
            } else {
                "已选择之前"
            });
            ui.label("→");
            ui.label(if self.after.is_empty() {
                "未选择"
            } else {
                "已选择之后"
            });
            if ui
                .add_enabled(
                    !busy && !self.before.is_empty() && !self.after.is_empty(),
                    egui::Button::new("比较快照"),
                )
                .clicked()
            {
                self.compare_offset = 0;
                self.start_compare(globally_busy);
            }
        });

        if let Some(result) = self.comparison.clone() {
            self.show_comparison(ui, result, globally_busy);
        }
    }

    fn show_comparison(
        &mut self,
        ui: &mut egui::Ui,
        result: StorageComparisonPage,
        globally_busy: bool,
    ) {
        let busy = globally_busy || self.is_busy();
        if !result.comparison.comparable {
            ui.label(format!(
                "无法比较：{}",
                result.comparison.reason.unwrap_or_default()
            ));
        } else {
            if let Some(delta) = result.comparison.delta {
                ui.strong(format!("总变化：{:+.2} MiB", delta as f64 / 1_048_576.0));
            }
            for row in &result.comparison.rows {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!(
                        "{} · {:+.2} MiB",
                        row.path,
                        row.delta as f64 / 1_048_576.0
                    ));
                    if row.after.is_some() && ui.small_button("打开目录").clicked() {
                        let id = self.after.clone();
                        let path = row.path.clone();
                        self.start_action(globally_busy, move |provider| {
                            provider
                                .open(&id, &path)
                                .map(|_| "已打开快照中的目录。".to_owned())
                        });
                    }
                });
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !busy && self.compare_offset > 0,
                        egui::Button::new("比较上一页"),
                    )
                    .clicked()
                {
                    self.compare_offset = self.compare_offset.saturating_sub(PAGE_SIZE);
                    self.start_compare(globally_busy);
                }
                if ui
                    .add_enabled(
                        !busy && self.compare_offset + PAGE_SIZE < result.total,
                        egui::Button::new("比较下一页"),
                    )
                    .clicked()
                {
                    self.compare_offset += PAGE_SIZE;
                    self.start_compare(globally_busy);
                }
            });
        }
    }

    fn show_delete_confirmation(&mut self, ui: &mut egui::Ui, globally_busy: bool) {
        if let Some((id, scope)) = self.delete_target.clone() {
            ui.separator();
            ui.checkbox(
                &mut self.delete_confirmed,
                if scope {
                    "确认删除此跟踪文件夹及其全部快照"
                } else {
                    "确认删除此存储快照"
                },
            );
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !(globally_busy || self.is_busy()) && self.delete_confirmed,
                        egui::Button::new("确认删除"),
                    )
                    .clicked()
                {
                    self.delete_target = None;
                    self.delete_confirmed = false;
                    self.before.clear();
                    self.after.clear();
                    self.comparison = None;
                    self.start_action(globally_busy, move |provider| {
                        provider
                            .delete(&id, scope)
                            .map(|_| "存储历史已删除。".to_owned())
                    });
                }
                if ui.small_button("取消删除").clicked() {
                    self.delete_target = None;
                    self.delete_confirmed = false;
                }
            });
        }
    }

    fn start_list(&mut self) {
        if self.loading || self.capture_running {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let scope = self.scope.clone();
        let offset = self.offset;
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(provider.list(&scope, offset));
        });
        self.list_receiver = Some(receiver);
        self.loading = true;
        self.error = None;
    }

    fn poll_list(&mut self, context: &egui::Context) {
        let received = self
            .list_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(Ok(result))) => {
                self.list_receiver = None;
                self.loading = false;
                let selected = if self.scope.is_empty() {
                    result.scopes.first().map(|scope| scope.id.clone())
                } else if result.scopes.iter().any(|scope| scope.id == self.scope) {
                    Some(self.scope.clone())
                } else {
                    result.scopes.first().map(|scope| scope.id.clone())
                };
                let changed = selected.as_deref().unwrap_or_default() != self.scope;
                self.scope = selected.unwrap_or_default();
                if let Some(scope) = result.scopes.iter().find(|scope| scope.id == self.scope) {
                    self.daily = scope.daily;
                    self.growth_gib = scope
                        .growth_alert_bytes
                        .map(|value| format!("{:.2}", value as f64 / 1_073_741_824.0))
                        .unwrap_or_default();
                    self.free_percent = scope
                        .free_alert_percent
                        .map(|value| value.to_string())
                        .unwrap_or_default();
                }
                self.list = Some(result);
                if changed && !self.scope.is_empty() {
                    self.start_list();
                }
            }
            Some(Ok(Err(error))) => {
                self.list_receiver = None;
                self.loading = false;
                self.error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.list_receiver = None;
                self.loading = false;
                self.error = Some("读取存储历史任务意外退出。".to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.loading {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn start_daily_check(&mut self, globally_busy: bool) {
        if self.daily_running
            || globally_busy
            || self.is_busy()
            || self.last_daily_check.elapsed() < Duration::from_secs(600)
        {
            return;
        }
        self.last_daily_check = Instant::now();
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(provider.run_daily_capture());
        });
        self.daily_receiver = Some(receiver);
        self.daily_running = true;
    }

    fn poll_daily(&mut self, context: &egui::Context) {
        let received = self
            .daily_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(Ok(Some(capture)))) => {
                self.daily_receiver = None;
                self.daily_running = false;
                self.action_message = Some(storage_snapshot_message("后台每日存储快照", &capture));
                self.start_list();
            }
            Some(Ok(Ok(None))) => {
                self.daily_receiver = None;
                self.daily_running = false;
            }
            Some(Ok(Err(error))) => {
                self.daily_receiver = None;
                self.daily_running = false;
                self.error = Some(format!("后台存储采集失败：{error}"));
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.daily_receiver = None;
                self.daily_running = false;
                self.error = Some("后台存储采集任务意外退出。".to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.daily_running {
            context.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn start_capture(&mut self, globally_busy: bool) {
        if globally_busy || self.is_busy() || self.scope.is_empty() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let scope = self.scope.clone();
        let cancellation = CancellationToken::default();
        self.capture_cancellation = cancellation.clone();
        let progress = Arc::clone(&self.capture_progress);
        if let Ok(mut value) = progress.lock() {
            *value = None;
        }
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let report = |value| {
                if let Ok(mut current) = progress.lock() {
                    *current = Some(value);
                }
            };
            let result = provider.capture(&scope, &cancellation, &report);
            let _ = sender.send(result);
        });
        self.capture_receiver = Some(receiver);
        self.capture_running = true;
        self.error = None;
        self.action_message = None;
    }

    fn poll_capture(&mut self, context: &egui::Context) {
        let received = self
            .capture_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(Ok(capture))) => {
                self.capture_receiver = None;
                self.capture_running = false;
                self.action_message = Some(storage_snapshot_message("存储快照", &capture));
                self.start_list();
            }
            Some(Ok(Err(error))) => {
                self.capture_receiver = None;
                self.capture_running = false;
                self.error = Some(error);
                self.start_list();
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.capture_receiver = None;
                self.capture_running = false;
                self.error = Some("存储快照采集任务意外退出。".to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.capture_running {
            context.request_repaint_after(Duration::from_millis(120));
        }
    }

    fn start_action<F>(&mut self, globally_busy: bool, action: F)
    where
        F: FnOnce(Arc<dyn KuduStorageHistoryProvider>) -> ActionResult + Send + 'static,
    {
        if globally_busy || self.is_busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(action(provider));
        });
        self.action_receiver = Some(receiver);
        self.action_running = true;
        self.error = None;
    }

    fn poll_action(&mut self, context: &egui::Context) {
        let received = self
            .action_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(Ok(message))) => {
                self.action_receiver = None;
                self.action_running = false;
                self.action_message = Some(message);
                self.start_list();
            }
            Some(Ok(Err(error))) => {
                self.action_receiver = None;
                self.action_running = false;
                self.error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.action_receiver = None;
                self.action_running = false;
                self.error = Some("存储历史操作任务意外退出。".to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.action_running {
            context.request_repaint_after(Duration::from_millis(120));
        }
    }

    fn start_compare(&mut self, globally_busy: bool) {
        if globally_busy || self.is_busy() || self.before.is_empty() || self.after.is_empty() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let before = self.before.clone();
        let after = self.after.clone();
        let offset = self.compare_offset;
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(provider.compare(&before, &after, offset));
        });
        self.compare_receiver = Some(receiver);
        self.compare_running = true;
        self.error = None;
    }

    fn poll_compare(&mut self, context: &egui::Context) {
        let received = self
            .compare_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(Ok(result))) => {
                self.compare_receiver = None;
                self.compare_running = false;
                self.comparison = Some(result);
            }
            Some(Ok(Err(error))) => {
                self.compare_receiver = None;
                self.compare_running = false;
                self.error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.compare_receiver = None;
                self.compare_running = false;
                self.error = Some("存储快照比较任务意外退出。".to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.compare_running {
            context.request_repaint_after(Duration::from_millis(120));
        }
    }
}

fn parse_growth_alert(value: &str) -> Result<Option<u64>, String> {
    if value.trim().is_empty() {
        return Ok(None);
    }
    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value > 0.0 && *value <= 931_322.0)
        .map(|value| Some((value * 1_073_741_824.0).round() as u64))
        .ok_or_else(|| "增长提醒必须大于 0 且不超过 931322 GiB。".to_owned())
}

fn parse_free_alert(value: &str) -> Result<Option<u8>, String> {
    if value.trim().is_empty() {
        return Ok(None);
    }
    value
        .trim()
        .parse::<u8>()
        .ok()
        .filter(|value| (1..=100).contains(value))
        .map(Some)
        .ok_or_else(|| "剩余空间提醒必须在 1 到 100 之间。".to_owned())
}

fn storage_snapshot_message(label: &str, capture: &StorageCaptureResult) -> String {
    let status = match capture.snapshot.status {
        StorageSnapshotStatus::Complete => "完成",
        StorageSnapshotStatus::Partial => "部分完成",
        StorageSnapshotStatus::Cancelled => "已取消",
        StorageSnapshotStatus::Unavailable => "不可用",
    };
    let mut message = capture
        .snapshot
        .reason
        .as_deref()
        .map(|reason| format!("{label}采集{status}：{reason}"))
        .unwrap_or_else(|| format!("{label}采集{status}。"));
    if let Some(alert) = &capture.alert {
        message.push_str(" 提醒：");
        message.push_str(alert);
    }
    if let Some(error) = &capture.alert_error {
        message.push_str(" 提醒状态读取失败：");
        message.push_str(error);
    }
    message
}
