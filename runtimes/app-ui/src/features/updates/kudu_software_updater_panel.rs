use app_core::cancellation::CancellationToken;
use app_core::kudu_software_updater::{
    partition_ignored_apps, software_app_key, KuduSoftwareUpdaterProvider, SoftwarePackageManager,
    SoftwareUpdateBatchReceipt, SoftwareUpdateCheckResult, SoftwareUpdateProgress,
    SoftwareUpdateProgressStatus, SoftwareUpdateRequestItem, SoftwareUpdateRunResult,
    SoftwareUpdateSeverity, SoftwareUpdaterPreferences, UpdatableSoftware,
    WINDOWS_SOFTWARE_MANAGERS,
};
use crate::responsive_layout;
use eframe::egui::{self, Color32, RichText, TextEdit};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Instant;

type CheckOutcome = Result<SoftwareUpdateCheckResult, String>;
type RunOutcome = Result<SoftwareUpdateRunResult, String>;

enum WorkerMessage {
    Checked(CheckOutcome),
    Progress(SoftwareUpdateProgress),
    Updated(RunOutcome),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SeverityFilter {
    All,
    Major,
    Minor,
    Patch,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SortField {
    Name,
    Severity,
    Source,
}

pub struct KuduSoftwareUpdaterPanel {
    provider: Arc<dyn KuduSoftwareUpdaterProvider>,
    task_handle: crate::background_task_center::BackgroundTaskHandle,
    task_reporter: Option<crate::background_task_center::TaskReporter>,
    host_busy: bool,
    preferences: SoftwareUpdaterPreferences,
    default_manager: Option<SoftwarePackageManager>,
    preferences_changed: bool,
    apps: Vec<UpdatableSoftware>,
    ignored_apps: Vec<UpdatableSoftware>,
    up_to_date: Vec<app_core::kudu_software_updater::UpToDateSoftware>,
    managers: Vec<app_core::kudu_software_updater::SoftwarePackageManagerStatus>,
    package_manager_available: bool,
    has_checked: bool,
    loading: bool,
    updating: bool,
    update_confirmation: bool,
    show_ignored: bool,
    show_up_to_date: bool,
    search: String,
    sort_field: SortField,
    sort_descending: bool,
    severity_filter: SeverityFilter,
    error: Option<String>,
    progress: Option<SoftwareUpdateProgress>,
    update_result: Option<SoftwareUpdateRunResult>,
    pending_update_items: Vec<SoftwareUpdateRequestItem>,
    active_update_apps: Vec<UpdatableSoftware>,
    update_started_at: Option<Instant>,
    worker_receiver: Option<mpsc::Receiver<WorkerMessage>>,
    completed_update: Option<SoftwareUpdateBatchReceipt>,
}

impl KuduSoftwareUpdaterPanel {
    pub fn new(
        provider: Arc<dyn KuduSoftwareUpdaterProvider>,
        preferences: SoftwareUpdaterPreferences,
        task_handle: crate::background_task_center::BackgroundTaskHandle,
    ) -> Self {
        Self {
            provider,
            task_handle,
            task_reporter: None,
            host_busy: false,
            preferences,
            default_manager: None,
            preferences_changed: false,
            apps: Vec::new(),
            ignored_apps: Vec::new(),
            up_to_date: Vec::new(),
            managers: Vec::new(),
            package_manager_available: false,
            has_checked: false,
            loading: false,
            updating: false,
            update_confirmation: false,
            show_ignored: false,
            show_up_to_date: false,
            search: String::new(),
            sort_field: SortField::Name,
            sort_descending: false,
            severity_filter: SeverityFilter::All,
            error: None,
            progress: None,
            update_result: None,
            pending_update_items: Vec::new(),
            active_update_apps: Vec::new(),
            update_started_at: None,
            worker_receiver: None,
            completed_update: None,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.loading || self.updating
    }

    /// Prevents package-manager operations from overlapping unrelated host work.
    pub fn set_host_busy(&mut self, busy: bool) {
        self.host_busy = busy;
    }

    pub fn set_default_manager(&mut self, manager: Option<SoftwarePackageManager>) {
        self.default_manager = manager;
    }

    pub fn is_manager_enabled(&self, manager: SoftwarePackageManager) -> bool {
        self.preferences.normalized_windows_managers().contains(&manager)
    }

    /// The host persists this preference change through the Kudu settings store.
    pub fn take_preferences_change(&mut self) -> Option<SoftwareUpdaterPreferences> {
        if std::mem::take(&mut self.preferences_changed) {
            Some(self.preferences.clone())
        } else {
            None
        }
    }

    /// The host may write this completed batch to the shared Kudu history store.
    pub fn take_completed_update(&mut self) -> Option<SoftwareUpdateBatchReceipt> {
        self.completed_update.take()
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        self.poll_worker();
        if self.is_busy() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(120));
        }
        ui.vertical(|ui| {
            self.render_header(ui);
            self.render_toolbar(ui);
            self.render_statistics(ui);
            self.render_manager_status(ui);
            self.render_state_notices(ui);
            self.render_update_result(ui);
            self.render_updates(ui);
            self.render_ignored(ui);
            self.render_up_to_date(ui);
        });

        if self.update_confirmation {
            self.render_update_confirmation(ui.ctx());
        }
    }

    pub fn poll_background(&mut self, context: &egui::Context) {
        self.poll_worker();
        if self.is_busy() {
            context.request_repaint_after(std::time::Duration::from_millis(120));
        }
    }

    fn render_header(&self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new("扫描并按软件包来源逐项更新已安装应用。更新前请保存工作。")
                .color(crate::material::text_secondary()),
        );
        ui.add_space(12.0);
    }

    fn render_toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            let check_label = if self.has_checked {
                "重新检查"
            } else {
                "检查更新"
            };
            if ui
                .add_enabled(
                    !self.is_busy() && !self.host_busy,
                    egui::Button::new(check_label),
                )
                .clicked()
            {
                self.start_check();
            }

            ui.separator();
            ui.label("包管理器");
            for manager in WINDOWS_SOFTWARE_MANAGERS {
                let enabled = self.preferences.enabled_managers.contains(&manager);
                let available = self
                    .managers
                    .iter()
                    .find(|status| status.name == manager)
                    .map(|status| status.available);
                let mut checked = enabled;
                let label = match available {
                    Some(false) => format!("{}（未安装）", manager.label()),
                    _ => manager.label().to_owned(),
                };
                if ui
                    .add_enabled(
                        !self.is_busy() && !self.host_busy && self.default_manager.is_none(),
                        egui::Checkbox::new(&mut checked, label),
                    )
                    .changed()
                {
                    self.toggle_manager(manager, checked);
                }
            }
        });

        responsive_layout::field_row(ui, |ui| {
            responsive_layout::field_group(ui, "搜索", 210.0, |ui, width| {
                ui.add_enabled_ui(!self.is_busy() && !self.host_busy, |ui| {
                    ui.add(
                        TextEdit::singleline(&mut self.search)
                            .desired_width(width.min(250.0))
                            .hint_text("名称或包 ID"),
                    );
                });
            });
            responsive_layout::field_group(ui, "严重程度", 120.0, |ui, width| {
                egui::ComboBox::from_id_source("kudu-updater-severity")
                    .width(width.min(150.0))
                    .selected_text(match self.severity_filter {
                        SeverityFilter::All => "全部",
                        SeverityFilter::Major => "主要版本",
                        SeverityFilter::Minor => "次要版本",
                        SeverityFilter::Patch => "补丁",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.severity_filter, SeverityFilter::All, "全部");
                        ui.selectable_value(
                            &mut self.severity_filter,
                            SeverityFilter::Major,
                            "主要版本",
                        );
                        ui.selectable_value(
                            &mut self.severity_filter,
                            SeverityFilter::Minor,
                            "次要版本",
                        );
                        ui.selectable_value(
                            &mut self.severity_filter,
                            SeverityFilter::Patch,
                            "补丁",
                        );
                    });
            });
            responsive_layout::field_group(ui, "排序", 170.0, |ui, width| {
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_source("kudu-updater-sort")
                        .width((width - 72.0).clamp(60.0, 150.0))
                        .selected_text(match self.sort_field {
                            SortField::Name => "名称",
                            SortField::Severity => "严重程度",
                            SortField::Source => "来源",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.sort_field, SortField::Name, "名称");
                            ui.selectable_value(
                                &mut self.sort_field,
                                SortField::Severity,
                                "严重程度",
                            );
                            ui.selectable_value(&mut self.sort_field, SortField::Source, "来源");
                        });
                    if ui
                        .button(if self.sort_descending {
                            "降序 ↓"
                        } else {
                            "升序 ↑"
                        })
                        .clicked()
                    {
                        self.sort_descending = !self.sort_descending;
                    }
                });
            });
        });

        if !self.apps.is_empty() {
            ui.horizontal(|ui| {
                let all_selected = self.apps.iter().all(|app| app.selected);
                if ui
                    .add_enabled(
                        !self.is_busy() && !self.host_busy,
                        egui::Button::new(if all_selected {
                            "取消全选"
                        } else {
                            "全选"
                        }),
                    )
                    .clicked()
                {
                    for app in &mut self.apps {
                        app.selected = !all_selected;
                    }
                }
                let selected = self.apps.iter().filter(|app| app.selected).count();
                if ui
                    .add_enabled(
                        !self.is_busy() && !self.host_busy && selected > 0,
                        egui::Button::new(format!("更新所选 ({selected})")),
                    )
                    .clicked()
                {
                    self.pending_update_items = self
                        .apps
                        .iter()
                        .filter(|app| app.selected)
                        .map(|app| SoftwareUpdateRequestItem {
                            id: app.id.clone(),
                            source: app.source.clone(),
                        })
                        .collect();
                    self.update_confirmation = true;
                }
                ui.label(format!("发现 {} 项更新", self.apps.len()));
            });
        }
        ui.add_space(8.0);
    }

    fn render_manager_status(&self, ui: &mut egui::Ui) {
        if self.managers.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for manager in &self.managers {
                let text = format!(
                    "{}: {}{}",
                    manager.name.label(),
                    if manager.available {
                        "可用"
                    } else {
                        "未安装"
                    },
                    if manager.available {
                        format!(" · {} 项待更新", manager.outdated_count)
                    } else {
                        String::new()
                    }
                );
                let color = if manager.error.is_some() {
                    Color32::from_rgb(255, 184, 77)
                } else if manager.available {
                    Color32::from_rgb(126, 211, 160)
                } else {
                    crate::material::text_secondary()
                };
                ui.label(RichText::new(text).color(color));
            }
        });
        ui.add_space(6.0);
    }

    fn render_statistics(&self, ui: &mut egui::Ui) {
        if !self.has_checked {
            return;
        }
        let major = self
            .apps
            .iter()
            .filter(|app| app.severity == SoftwareUpdateSeverity::Major)
            .count();
        let minor = self
            .apps
            .iter()
            .filter(|app| app.severity == SoftwareUpdateSeverity::Minor)
            .count();
        let patch = self
            .apps
            .iter()
            .filter(|app| app.severity == SoftwareUpdateSeverity::Patch)
            .count();
        ui.horizontal(|ui| {
            ui.label(format!("待更新 {}", self.apps.len()));
            ui.separator();
            ui.colored_label(
                Color32::from_rgb(239, 100, 100),
                format!("主要版本 {major}"),
            );
            ui.colored_label(Color32::from_rgb(255, 184, 77), format!("次要版本 {minor}"));
            ui.colored_label(Color32::from_rgb(126, 211, 160), format!("补丁 {patch}"));
        });
    }

    fn render_state_notices(&mut self, ui: &mut egui::Ui) {
        for manager in &self.managers {
            if let Some(error) = &manager.error {
                ui.label(
                    RichText::new(format!("{} 扫描不完整：{error}", manager.name.label()))
                        .color(Color32::from_rgb(255, 184, 77)),
                );
            }
        }
        if let Some(error) = &self.error {
            ui.label(RichText::new(error).color(Color32::from_rgb(239, 100, 100)));
        }
        if self.has_checked && !self.package_manager_available {
            ui.label(
                RichText::new(
                    "没有检测到可用的包管理器。请安装并配置 winget、Chocolatey、Scoop 或 npm。",
                )
                .color(Color32::from_rgb(255, 184, 77)),
            );
        } else if self.has_checked
            && self.apps.is_empty()
            && self.ignored_apps.is_empty()
            && !self.managers.iter().any(|manager| manager.error.is_some())
        {
            ui.label(RichText::new("软件均为最新版本。").color(Color32::from_rgb(126, 211, 160)));
        }
    }

    fn render_update_result(&self, ui: &mut egui::Ui) {
        if let Some(result) = &self.update_result {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "更新完成：成功 {}，失败 {}",
                        result.succeeded, result.failed
                    ))
                    .color(if result.failed == 0 {
                        Color32::from_rgb(126, 211, 160)
                    } else {
                        Color32::from_rgb(255, 184, 77)
                    }),
                );
            });
            for failure in &result.errors {
                ui.label(
                    RichText::new(format!("{}：{}", failure.name, failure.reason))
                        .color(Color32::from_rgb(239, 100, 100)),
                );
                for command in &failure.suggested_commands {
                    ui.label(
                        RichText::new(format!("可手动尝试：{command}"))
                            .color(crate::material::text_secondary()),
                    );
                }
            }
        }
    }

    fn render_updates(&mut self, ui: &mut egui::Ui) {
        if !self.has_checked || self.loading {
            return;
        }
        let mut filtered = filter_and_sort_apps(
            &self.apps,
            &self.search,
            self.severity_filter,
            self.sort_field,
            self.sort_descending,
        );
        if filtered.is_empty() {
            if !self.apps.is_empty() {
                ui.label("没有软件包符合当前搜索或筛选条件。");
            }
            return;
        }
        ui.separator();
        for app in filtered.drain(..) {
            ui.group(|ui| {
                ui.horizontal_wrapped(|ui| {
                    let mut selected = app.selected;
                    if ui
                        .add_enabled(
                            !self.is_busy() && !self.host_busy,
                            egui::Checkbox::new(&mut selected, ""),
                        )
                        .changed()
                    {
                        self.set_selected(&app, selected);
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&app.name).strong());
                        ui.label(
                            RichText::new(format!(
                                "{}  ·  {} → {}",
                                app.id, app.current_version, app.available_version
                            ))
                            .color(crate::material::text_secondary()),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                !self.is_busy() && !self.host_busy,
                                egui::Button::new("更新"),
                            )
                            .clicked()
                        {
                            self.request_update(std::slice::from_ref(&app));
                        }
                        if ui
                            .add_enabled(
                                !self.is_busy() && !self.host_busy,
                                egui::Button::new("忽略"),
                            )
                            .clicked()
                        {
                            self.ignore_app(&app);
                        }
                        ui.label(
                            RichText::new(app.severity.label()).color(severity_color(app.severity)),
                        );
                        ui.label(
                            RichText::new(&app.source).color(crate::material::text_secondary()),
                        );
                    });
                });
            });
        }
    }

    fn render_ignored(&mut self, ui: &mut egui::Ui) {
        if self.ignored_apps.is_empty() {
            return;
        }
        ui.separator();
        if ui
            .button(format!(
                "{} 已忽略的软件包",
                if self.show_ignored { "▾" } else { "▸" }
            ))
            .clicked()
        {
            self.show_ignored = !self.show_ignored;
        }
        if self.show_ignored {
            for app in self.ignored_apps.clone() {
                ui.horizontal(|ui| {
                    ui.label(format!(
                        "{} · {} · {} → {}",
                        app.name, app.source, app.current_version, app.available_version
                    ));
                    if ui
                        .add_enabled(
                            !self.is_busy() && !self.host_busy,
                            egui::Button::new("取消忽略"),
                        )
                        .clicked()
                    {
                        self.unignore_app(&app);
                    }
                });
            }
        }
    }

    fn render_up_to_date(&mut self, ui: &mut egui::Ui) {
        if self.up_to_date.is_empty() {
            return;
        }
        ui.separator();
        if ui
            .button(format!(
                "{} 已是最新版本（{}）",
                if self.show_up_to_date { "▾" } else { "▸" },
                self.up_to_date.len()
            ))
            .clicked()
        {
            self.show_up_to_date = !self.show_up_to_date;
        }
        if self.show_up_to_date {
            for app in &self.up_to_date {
                ui.label(format!("{} · {} · {}", app.name, app.version, app.source));
            }
        }
    }

    fn render_update_confirmation(&mut self, context: &egui::Context) {
        egui::Window::new("确认软件更新")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(context, |ui| {
                ui.label(format!(
                    "将通过对应包管理器更新 {} 个软件包。更新可能关闭应用或需要重启。",
                    self.pending_update_items.len()
                ));
                ui.label("请先保存打开的文档并关闭正在运行的应用。");
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!self.host_busy, egui::Button::new("开始更新"))
                        .clicked()
                    {
                        self.update_confirmation = false;
                        self.start_update();
                    }
                    if ui.button("取消").clicked() {
                        self.update_confirmation = false;
                        self.pending_update_items.clear();
                    }
                });
            });
    }

    fn start_check(&mut self) {
        if self.is_busy() || self.host_busy {
            return;
        }
        self.loading = true;
        self.error = None;
        self.update_result = None;
        let managers = match self.default_manager {
            Some(manager)
                if self
                    .preferences
                    .normalized_windows_managers()
                    .contains(&manager) =>
            {
                vec![manager]
            }
            Some(manager) => {
                self.loading = false;
                self.error = Some(format!(
                    "默认引擎 {} 已在包管理器偏好中禁用，本次检查已跳过。",
                    manager.label()
                ));
                self.has_checked = true;
                return;
            }
            None => self.preferences.normalized_windows_managers(),
        };
        self.task_reporter = Some(self.task_handle.begin(
            "检查软件更新",
            "软件管理",
            app_core::background_task::TaskOrigin::User,
            false,
        ));
        if let Some(task) = &mut self.task_reporter {
            task.progress("检查包管理器", None, None, "正在检查当前模式选择的包管理器。");
        }
        let provider = Arc::clone(&self.provider);
        let cancellation = CancellationToken::default();
        let (sender, receiver) = mpsc::channel();
        self.worker_receiver = Some(receiver);
        thread::spawn(move || {
            let result = provider
                .check_for_updates(&managers, &cancellation)
                .map_err(|error| error.to_string());
            let _ = sender.send(WorkerMessage::Checked(result));
        });
    }

    fn request_update(&mut self, apps: &[UpdatableSoftware]) {
        self.pending_update_items = apps
            .iter()
            .map(|app| SoftwareUpdateRequestItem {
                id: app.id.clone(),
                source: app.source.clone(),
            })
            .collect();
        self.update_confirmation = !self.pending_update_items.is_empty();
    }

    fn start_update(&mut self) {
        if self.host_busy || self.updating || self.pending_update_items.is_empty() {
            return;
        }
        self.updating = true;
        self.progress = None;
        self.update_result = None;
        self.error = None;
        let items = std::mem::take(&mut self.pending_update_items);
        self.active_update_apps = self
            .apps
            .iter()
            .filter(|app| {
                items
                    .iter()
                    .any(|item| item.id == app.id && item.source == app.source)
            })
            .cloned()
            .collect();
        self.update_started_at = Some(Instant::now());
        let worker_items = items.clone();
        let provider = Arc::clone(&self.provider);
        self.task_reporter = Some(self.task_handle.begin(
            "更新所选软件",
            "软件管理",
            app_core::background_task::TaskOrigin::User,
            false,
        ));
        let cancellation = CancellationToken::default();
        let (sender, receiver) = mpsc::channel();
        self.worker_receiver = Some(receiver);
        thread::spawn(move || {
            let mut callback = |progress| {
                let _ = sender.send(WorkerMessage::Progress(progress));
            };
            let result = provider
                .update_selected(&worker_items, &cancellation, &mut callback)
                .map_err(|error| error.to_string());
            let _ = sender.send(WorkerMessage::Updated(result));
        });
        self.pending_update_items = items;
    }

    fn poll_worker(&mut self) {
        let Some(receiver) = &self.worker_receiver else {
            return;
        };
        let messages = receiver.try_iter().collect::<Vec<_>>();
        for message in messages {
            match message {
                WorkerMessage::Checked(Ok(result)) => {
                    let available = result.managers.iter().filter(|manager| manager.available).count();
                    let failed = result.managers.iter().filter(|manager| manager.error.is_some()).count();
                    if let Some(task) = self.task_reporter.take() {
                        let status = if available == 0 && failed > 0 {
                            app_core::status::OperationStatus::Failure
                        } else if available == 0 {
                            app_core::status::OperationStatus::Skipped
                        } else if failed > 0 {
                            app_core::status::OperationStatus::Partial
                        } else {
                            app_core::status::OperationStatus::Success
                        };
                        task.finish(status, format!("软件更新检查完成：{} 个管理器就绪。", available));
                    }
                    let (visible, ignored) = partition_ignored_apps(result.apps, &self.preferences);
                    self.apps = visible;
                    self.ignored_apps = ignored;
                    self.up_to_date = result.up_to_date;
                    self.managers = result.managers;
                    self.package_manager_available = result.package_manager_available;
                    self.has_checked = true;
                    self.loading = false;
                }
                WorkerMessage::Checked(Err(error)) => {
                    if let Some(task) = self.task_reporter.take() {
                        task.finish(app_core::status::OperationStatus::Failure, "软件更新检查失败。");
                    }
                    self.error = Some(error);
                    self.has_checked = true;
                    self.loading = false;
                }
                WorkerMessage::Progress(progress) => {
                    if let Some(task) = &mut self.task_reporter {
                        task.progress(
                            format!("{:?}", progress.phase),
                            Some(progress.current as u64),
                            Some(progress.total as u64),
                            format!("{}：{}", progress.current_app, progress.percent),
                        );
                    }
                    self.progress = Some(progress);
                }
                WorkerMessage::Updated(Ok(result)) => {
                    if let Some(task) = self.task_reporter.take() {
                        let status = if result.succeeded > 0 && result.failed > 0 {
                            app_core::status::OperationStatus::Partial
                        } else if result.succeeded > 0 {
                            app_core::status::OperationStatus::Success
                        } else if result.failed > 0 {
                            app_core::status::OperationStatus::Failure
                        } else {
                            app_core::status::OperationStatus::Skipped
                        };
                        task.finish(
                            status,
                            format!("所选软件更新结束：成功 {} 项，失败 {} 项。", result.succeeded, result.failed),
                        );
                    }
                    self.apply_update_result(result.clone());
                    self.update_result = Some(result.clone());
                    self.completed_update = Some(SoftwareUpdateBatchReceipt {
                        apps: std::mem::take(&mut self.active_update_apps),
                        result,
                        elapsed_milliseconds: self
                            .update_started_at
                            .take()
                            .map(|started| started.elapsed().as_millis())
                            .unwrap_or_default(),
                    });
                    self.pending_update_items.clear();
                    self.updating = false;
                    self.progress = None;
                }
                WorkerMessage::Updated(Err(error)) => {
                    if let Some(task) = self.task_reporter.take() {
                        task.finish(app_core::status::OperationStatus::Failure, "所选软件更新失败。");
                    }
                    self.error = Some(error);
                    self.updating = false;
                    self.progress = None;
                    self.pending_update_items.clear();
                    self.active_update_apps.clear();
                    self.update_started_at = None;
                }
            }
        }
        if !self.loading && !self.updating {
            self.worker_receiver = None;
        }
    }

    fn apply_update_result(&mut self, result: SoftwareUpdateRunResult) {
        if result.succeeded == 0 {
            return;
        }
        let failed = result
            .errors
            .iter()
            .map(|error| {
                error
                    .source
                    .as_ref()
                    .map(|source| software_app_key(source, &error.app_id))
                    .unwrap_or_else(|| error.app_id.clone())
            })
            .collect::<std::collections::BTreeSet<_>>();
        let succeeded = self
            .pending_update_items
            .iter()
            .filter(|item| {
                let composite = software_app_key(&item.source, &item.id);
                !failed.contains(&composite) && !failed.contains(&item.id)
            })
            .map(|item| software_app_key(&item.source, &item.id))
            .collect::<std::collections::BTreeSet<_>>();
        self.apps
            .retain(|app| !succeeded.contains(&software_app_key(&app.source, &app.id)));
    }

    fn toggle_manager(&mut self, manager: SoftwarePackageManager, enabled: bool) {
        let mut managers = self.preferences.normalized_windows_managers();
        if enabled && !managers.contains(&manager) {
            managers.push(manager);
        } else if !enabled {
            managers.retain(|current| *current != manager);
        }
        if managers.is_empty() {
            return;
        }
        self.preferences.enabled_managers = WINDOWS_SOFTWARE_MANAGERS
            .into_iter()
            .filter(|candidate| managers.contains(candidate))
            .collect();
        self.preferences_changed = true;
        self.has_checked = false;
        self.start_check();
    }

    fn set_selected(&mut self, target: &UpdatableSoftware, selected: bool) {
        if let Some(app) = self
            .apps
            .iter_mut()
            .find(|app| app.id == target.id && app.source == target.source)
        {
            app.selected = selected;
        }
    }

    fn ignore_app(&mut self, app: &UpdatableSoftware) {
        self.preferences.ignore(&app.source, &app.id);
        self.preferences_changed = true;
        self.ignored_apps.push(app.clone());
        self.apps
            .retain(|current| current.id != app.id || current.source != app.source);
    }

    fn unignore_app(&mut self, app: &UpdatableSoftware) {
        self.preferences.unignore(&app.source, &app.id);
        self.preferences_changed = true;
        self.ignored_apps
            .retain(|current| current.id != app.id || current.source != app.source);
        self.apps.push(app.clone());
    }
}

fn filter_and_sort_apps(
    apps: &[UpdatableSoftware],
    search: &str,
    severity_filter: SeverityFilter,
    sort_field: SortField,
    descending: bool,
) -> Vec<UpdatableSoftware> {
    let query = search.trim().to_lowercase();
    let mut filtered = apps
        .iter()
        .filter(|app| match severity_filter {
            SeverityFilter::All => true,
            SeverityFilter::Major => app.severity == SoftwareUpdateSeverity::Major,
            SeverityFilter::Minor => app.severity == SoftwareUpdateSeverity::Minor,
            SeverityFilter::Patch => app.severity == SoftwareUpdateSeverity::Patch,
        })
        .filter(|app| {
            query.is_empty()
                || app.name.to_lowercase().contains(&query)
                || app.id.to_lowercase().contains(&query)
        })
        .cloned()
        .collect::<Vec<_>>();
    filtered.sort_by(|left, right| {
        let order = match sort_field {
            SortField::Name => left.name.to_lowercase().cmp(&right.name.to_lowercase()),
            SortField::Severity => left.severity.rank().cmp(&right.severity.rank()),
            SortField::Source => left.source.to_lowercase().cmp(&right.source.to_lowercase()),
        };
        if descending {
            order.reverse()
        } else {
            order
        }
    });
    filtered
}

fn severity_color(severity: SoftwareUpdateSeverity) -> Color32 {
    match severity {
        SoftwareUpdateSeverity::Major => Color32::from_rgb(239, 100, 100),
        SoftwareUpdateSeverity::Minor => Color32::from_rgb(255, 184, 77),
        SoftwareUpdateSeverity::Patch => Color32::from_rgb(126, 211, 160),
        SoftwareUpdateSeverity::Unknown => crate::material::text_secondary(),
    }
}

#[cfg(test)]
mod tests {
    use super::{filter_and_sort_apps, SeverityFilter, SortField};
    use app_core::kudu_software_updater::{SoftwareUpdateSeverity, UpdatableSoftware};

    fn fixture(
        id: &str,
        name: &str,
        source: &str,
        severity: SoftwareUpdateSeverity,
    ) -> UpdatableSoftware {
        UpdatableSoftware {
            id: id.to_owned(),
            name: name.to_owned(),
            current_version: "1.0".to_owned(),
            available_version: "2.0".to_owned(),
            source: source.to_owned(),
            severity,
            selected: true,
        }
    }

    #[test]
    fn filters_by_name_or_id_and_severity_then_sorts_by_selected_field() {
        let apps = vec![
            fixture("org.tool", "Tool", "winget", SoftwareUpdateSeverity::Major),
            fixture("pkg-two", "Beta", "choco", SoftwareUpdateSeverity::Patch),
        ];
        assert_eq!(
            filter_and_sort_apps(&apps, "org.", SeverityFilter::All, SortField::Name, false).len(),
            1
        );
        assert_eq!(
            filter_and_sort_apps(&apps, "", SeverityFilter::Patch, SortField::Name, false)[0].name,
            "Beta"
        );
        assert_eq!(
            filter_and_sort_apps(&apps, "", SeverityFilter::All, SortField::Name, false)[0].name,
            "Beta"
        );
        assert_eq!(
            filter_and_sort_apps(&apps, "", SeverityFilter::All, SortField::Severity, false)[0]
                .severity,
            SoftwareUpdateSeverity::Major
        );
    }
}
