use app_core::kudu_driver_manager::{
    KuduDriverActionResult, KuduDriverApplyRequest, KuduDriverBindingState,
    KuduDriverEnumerationMode, KuduDriverExportItemStatus, KuduDriverExportRequest,
    KuduDriverExportResult, KuduDriverExportSelection, KuduDriverIgnoreResult,
    KuduDriverManagerProvider, KuduDriverProgress, KuduDriverRestoreRequest, KuduDriverScanResult,
    KuduDriverUpdateScanResult,
};
use eframe::egui::{self, Color32, RichText};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

enum WorkerMessage {
    Progress(KuduDriverProgress),
    ScanFinished(
        Result<KuduDriverScanResult, String>,
        Result<KuduDriverUpdateScanResult, String>,
        Result<Vec<String>, String>,
    ),
    LocalScanFinished(
        Result<KuduDriverScanResult, String>,
        Result<Vec<String>, String>,
    ),
    ApplyFinished(Result<KuduDriverActionResult, String>),
    RestoreFinished(String, Result<KuduDriverActionResult, String>),
    IgnoreFinished(String, bool, Result<KuduDriverIgnoreResult, String>),
    ExportFinished(Result<KuduDriverExportResult, String>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Operation {
    Scanning,
    Applying,
    Restoring,
    Ignoring,
    Exporting,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum InventorySort {
    #[default]
    PublishedName,
    Provider,
    ClassName,
    Version,
    Size,
}

/// Driver inventory and Windows Update actions. Mutating actions stay behind a per-change confirmation.
pub struct KuduDriverManagerPanel {
    provider: Arc<dyn KuduDriverManagerProvider>,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    foreground_scan_generation: u64,
    operation: Option<Operation>,
    packages: Vec<app_core::kudu_driver_manager::KuduDriverPackage>,
    updates: Vec<app_core::kudu_driver_manager::KuduDriverUpdate>,
    ignored_updates: Vec<app_core::kudu_driver_manager::KuduDriverUpdate>,
    scan_result: Option<KuduDriverScanResult>,
    update_scan_result: Option<KuduDriverUpdateScanResult>,
    error: Option<String>,
    update_error: Option<String>,
    progress: Option<KuduDriverProgress>,
    action_result: Option<KuduDriverActionResult>,
    confirmation: Option<PendingAction>,
    export_confirmation: Option<KuduDriverExportRequest>,
    export_cancellation: Option<Arc<AtomicBool>>,
    export_result: Option<KuduDriverExportResult>,
    export_error: Option<String>,
    inventory_selected: HashSet<String>,
    task_outcome: Option<(app_core::status::OperationStatus, String)>,
    restore_confirmation: Option<String>,
    rollback_backups: Vec<String>,
    rollback_error: Option<String>,
    updates_disabled: bool,
    pending_rescan: bool,
    inventory_query: String,
    inventory_class_filter: String,
    inventory_binding_filter: String,
    inventory_age_filter: String,
    inventory_sort: InventorySort,
    inventory_sort_descending: bool,
    logs: Vec<String>,
}

#[derive(Clone)]
enum PendingAction {
    Apply(KuduDriverApplyRequest),
    Ignore(String, bool, String),
}

impl KuduDriverManagerPanel {
    pub fn new(provider: Arc<dyn KuduDriverManagerProvider>) -> Self {
        Self {
            provider,
            receiver: None,
            foreground_scan_generation: 0,
            operation: None,
            packages: Vec::new(),
            updates: Vec::new(),
            ignored_updates: Vec::new(),
            scan_result: None,
            update_scan_result: None,
            error: None,
            update_error: None,
            progress: None,
            action_result: None,
            confirmation: None,
            export_confirmation: None,
            export_cancellation: None,
            export_result: None,
            export_error: None,
            inventory_selected: HashSet::new(),
            task_outcome: None,
            restore_confirmation: None,
            rollback_backups: Vec::new(),
            rollback_error: None,
            updates_disabled: false,
            pending_rescan: false,
            inventory_query: String::new(),
            inventory_class_filter: String::new(),
            inventory_binding_filter: String::new(),
            inventory_age_filter: String::new(),
            inventory_sort: InventorySort::PublishedName,
            inventory_sort_descending: false,
            logs: Vec::new(),
        }
    }

    pub fn is_busy(&self) -> bool {
        self.operation.is_some()
    }

    pub(crate) fn can_cancel_current_task(&self) -> bool {
        self.operation == Some(Operation::Exporting) && self.export_cancellation.is_some()
    }

    pub(crate) fn request_cancel_current_task(&self) -> bool {
        let Some(cancellation) = &self.export_cancellation else {
            return false;
        };
        cancellation.store(true, Ordering::Release);
        true
    }

    pub(crate) fn take_task_outcome(
        &mut self,
    ) -> Option<(app_core::status::OperationStatus, String)> {
        self.task_outcome.take()
    }

    pub(crate) fn current_task_progress(
        &self,
    ) -> Option<crate::background_task_center::PanelTaskProgress> {
        let progress = self.progress.as_ref()?;
        let stage = match progress.phase {
            app_core::kudu_driver_manager::KuduDriverProgressPhase::Enumerating => "枚举驱动",
            app_core::kudu_driver_manager::KuduDriverProgressPhase::Analyzing => "分析驱动",
            app_core::kudu_driver_manager::KuduDriverProgressPhase::Measuring => "测量驱动包",
            app_core::kudu_driver_manager::KuduDriverProgressPhase::CheckingUpdates => {
                "检查驱动更新"
            }
            app_core::kudu_driver_manager::KuduDriverProgressPhase::Downloading => "下载驱动",
            app_core::kudu_driver_manager::KuduDriverProgressPhase::Installing => "安装驱动",
            app_core::kudu_driver_manager::KuduDriverProgressPhase::Exporting => "导出驱动包",
        };
        Some(crate::background_task_center::PanelTaskProgress::new(
            stage,
            Some(progress.current as u64),
            Some(progress.total as u64),
            progress.current_label.clone(),
        ))
    }

    pub fn take_log_messages(&mut self) -> Vec<String> {
        std::mem::take(&mut self.logs)
    }

    pub fn poll(&mut self, context: &egui::Context) {
        let mut messages = Vec::new();
        let mut disconnected = false;
        if let Some(receiver) = &self.receiver {
            loop {
                match receiver.try_recv() {
                    Ok(message) => messages.push(message),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        let mut finished = false;
        for message in messages {
            match message {
                WorkerMessage::Progress(progress) => self.progress = Some(progress),
                WorkerMessage::ScanFinished(packages, updates, backups) => {
                    finished = true;
                    self.scan_result = packages.as_ref().ok().cloned();
                    self.update_scan_result = updates.as_ref().ok().cloned();
                    match packages {
                        Ok(result) => {
                            let current_ids = result
                                .packages
                                .iter()
                                .map(|package| package.id.as_str())
                                .collect::<HashSet<_>>();
                            self.inventory_selected
                                .retain(|id| current_ids.contains(id.as_str()));
                            self.packages = result.packages;
                            self.error = None;
                        }
                        Err(error) => {
                            self.packages.clear();
                            self.inventory_selected.clear();
                            self.error = Some(error);
                        }
                    }
                    match updates {
                        Ok(result) => {
                            self.updates = result.updates;
                            self.ignored_updates = result.ignored_updates;
                            self.updates_disabled = result.updates_disabled;
                            self.update_error = None;
                        }
                        Err(error) => self.update_error = Some(error),
                    }
                    match backups {
                        Ok(paths) => {
                            self.rollback_backups = paths;
                            self.rollback_error = None;
                        }
                        Err(error) => self.rollback_error = Some(error),
                    }
                    self.operation = None;
                    self.progress = None;
                    self.logs.push("驱动扫描已完成。".to_owned());
                    if self.pending_rescan {
                        self.pending_rescan = false;
                    }
                }
                WorkerMessage::LocalScanFinished(packages, backups) => {
                    finished = true;
                    self.scan_result = packages.as_ref().ok().cloned();
                    match packages {
                        Ok(result) => {
                            let current_ids = result
                                .packages
                                .iter()
                                .map(|package| package.id.as_str())
                                .collect::<HashSet<_>>();
                            self.inventory_selected
                                .retain(|id| current_ids.contains(id.as_str()));
                            self.packages = result.packages;
                            self.error = None;
                        }
                        Err(error) => self.error = Some(error),
                    }
                    match backups {
                        Ok(paths) => {
                            self.rollback_backups = paths;
                            self.rollback_error = None;
                        }
                        Err(error) => self.rollback_error = Some(error),
                    }
                    self.operation = None;
                    self.progress = None;
                    self.logs.push(
                        "本机驱动清单与回滚备份读取已完成；未查询 Windows Update。".to_owned(),
                    );
                }
                WorkerMessage::ApplyFinished(result) => {
                    finished = true;
                    self.operation = None;
                    self.progress = None;
                    match result {
                        Ok(result) => {
                            let update_result_pending = result
                                .errors
                                .iter()
                                .any(|error| error.item == "Windows Update 结果待定");
                            self.rollback_backups
                                .extend(result.rollback_backups.iter().cloned());
                            if update_result_pending {
                                self.logs.push(
                                    "驱动变更结果待定：Windows Update 最终状态尚未确认。"
                                        .to_owned(),
                                );
                            } else {
                                self.logs.push(format!(
                                    "驱动变更完成：安装 {}，移除 {}，失败 {}。",
                                    result.installed, result.removed, result.failed
                                ));
                            }
                            self.action_result = Some(result);
                            self.pending_rescan = !update_result_pending;
                        }
                        Err(error) => {
                            self.logs.push(format!("驱动变更失败：{error}"));
                            self.action_result = None;
                            self.update_error = Some(error);
                        }
                    }
                }
                WorkerMessage::RestoreFinished(path, result) => {
                    finished = true;
                    self.operation = None;
                    self.progress = None;
                    match result {
                        Ok(result) => {
                            self.rollback_backups.retain(|candidate| candidate != &path);
                            self.logs.push(format!("已从回滚副本恢复驱动：{path}"));
                            self.action_result = Some(result);
                            self.pending_rescan = true;
                        }
                        Err(error) => {
                            self.logs.push(format!("恢复驱动失败：{error}"));
                            self.error = Some(error);
                        }
                    }
                }
                WorkerMessage::IgnoreFinished(id, ignored, result) => {
                    finished = true;
                    self.operation = None;
                    match result {
                        Ok(result) => {
                            self.move_ignored_update(&id, ignored);
                            if let Some(error) = result.error {
                                self.logs.push(format!(
                                    "Kudu 忽略状态已保存，但 Windows Update 状态未同步：{error}"
                                ));
                                self.update_error = Some(error);
                            } else if !result.windows_update_hidden {
                                self.logs.push(
                                    "Kudu 忽略状态已保存；Windows Update 未返回需要更改的项目。"
                                        .to_owned(),
                                );
                            }
                        }
                        Err(error) => self.update_error = Some(error),
                    }
                }
                WorkerMessage::ExportFinished(result) => {
                    finished = true;
                    self.operation = None;
                    self.export_cancellation = None;
                    self.progress = None;
                    match result {
                        Ok(result) => {
                            let exported = result
                                .items
                                .iter()
                                .filter(|item| item.status == KuduDriverExportItemStatus::Exported)
                                .count();
                            let failed = result
                                .items
                                .iter()
                                .filter(|item| item.status == KuduDriverExportItemStatus::Failed)
                                .count();
                            let skipped = result
                                .items
                                .iter()
                                .filter(|item| {
                                    item.status == KuduDriverExportItemStatus::SkippedChanged
                                })
                                .count();
                            let not_attempted = result
                                .items
                                .iter()
                                .filter(|item| {
                                    item.status == KuduDriverExportItemStatus::NotAttempted
                                })
                                .count();
                            let summary = format!(
                                "导出成功 {exported} 项，失败 {failed} 项，跳过 {skipped} 项，未处理 {not_attempted} 项{}。输出目录：{}",
                                if result.cancelled { "，已取消后续包" } else { "" },
                                if result.output_directory.is_empty() {
                                    "未创建（没有包通过复核）"
                                } else {
                                    &result.output_directory
                                }
                            );
                            let status = if result.cancelled {
                                if exported == 0 {
                                    app_core::status::OperationStatus::Cancelled
                                } else {
                                    app_core::status::OperationStatus::Partial
                                }
                            } else if failed == 0 && skipped == 0 {
                                app_core::status::OperationStatus::Success
                            } else if exported > 0 {
                                app_core::status::OperationStatus::Partial
                            } else {
                                app_core::status::OperationStatus::Failure
                            };
                            self.task_outcome = Some((status, summary.clone()));
                            self.logs.push(summary);
                            self.export_result = Some(result);
                            self.export_error = None;
                        }
                        Err(error) => {
                            let summary = format!("驱动包导出失败：{error}");
                            self.task_outcome =
                                Some((app_core::status::OperationStatus::Failure, summary.clone()));
                            self.logs.push(summary);
                            self.export_error = Some(error);
                        }
                    }
                }
            }
        }
        if finished {
            self.receiver = None;
        }
        if disconnected {
            self.receiver = None;
            if self.operation.is_some() {
                self.operation = None;
                self.progress = None;
                self.error
                    .get_or_insert_with(|| "驱动后台任务已意外结束。".to_owned());
            }
        }
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(150));
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        self.poll(ui.ctx());
        if self.pending_rescan && !host_busy && !self.is_busy() {
            self.start_scan();
        }

        ui.label("进入页面时仅读取本机驱动包与回滚备份；Windows Update 驱动检查只在你手动点击后运行。安装或移除操作需逐项确认，过期驱动在移除前会先导出回滚副本。");
        ui.add_space(10.0);

        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!host_busy && !self.is_busy(), |ui| {
                if ui.button("检查 Windows Update 并重扫").clicked() {
                    self.start_scan();
                }
            });
        });

        if host_busy {
            ui.colored_label(
                Color32::from_rgb(220, 170, 70),
                "其他系统任务运行中；驱动扫描和变更已暂停。",
            );
        }
        if let Some(error) = &self.error {
            ui.colored_label(Color32::LIGHT_RED, format!("驱动包扫描失败：{error}"));
        }
        if let Some(error) = &self.update_error {
            ui.colored_label(
                Color32::LIGHT_RED,
                format!("Windows Update 扫描/操作失败：{error}"),
            );
        }
        if let Some(error) = &self.rollback_error {
            ui.colored_label(Color32::LIGHT_RED, format!("驱动回滚副本读取失败：{error}"));
        }
        if let Some(error) = &self.export_error {
            ui.colored_label(Color32::LIGHT_RED, format!("驱动包导出失败：{error}"));
        }
        if self.updates_disabled {
            ui.colored_label(
                Color32::from_rgb(220, 170, 70),
                "Windows 驱动更新策略已关闭；本次未查询 Windows Update。",
            );
        }

        if let Some(result) = &self.scan_result {
            let unknown_stale_sizes = result
                .packages
                .iter()
                .filter(|package| !package.is_current && !package.size_known)
                .count();
            let unknown_binding_count = result
                .packages
                .iter()
                .filter(|package| package.binding_state == KuduDriverBindingState::Unknown)
                .count();
            if unknown_stale_sizes == 0 {
                ui.label(format!(
                    "第三方驱动包 {} 项 · 已确认旧版候选 {} 项 · 已知包内文件长度估算 {}",
                    result.packages.len(),
                    result.total_stale_count,
                    format_bytes(result.total_stale_size)
                ));
            } else {
                ui.label(format!(
                    "第三方驱动包 {} 项 · 已确认旧版候选 {} 项 · 已知包内文件长度估算 {}（另有 {} 项未知）",
                    result.packages.len(),
                    result.total_stale_count,
                    format_bytes(result.total_stale_size),
                    unknown_stale_sizes
                ));
            }
            if unknown_binding_count > 0 {
                ui.small(format!(
                    "{} 项绑定记录读取失败，已显示为未知；未知状态不会用于自动清理判断。",
                    unknown_binding_count
                ));
            }
        }
        if let Some(result) = &self.update_scan_result {
            ui.label(format!(
                "Windows Update 提供 {} 项驱动更新",
                result.total_available
            ));
        }

        self.render_inventory(ui, host_busy);
        self.render_export_result(ui);
        self.render_updates(ui, host_busy);
        self.render_stale_packages(ui, host_busy);
        self.render_action_result(ui);
        self.render_rollback_backups(ui, host_busy);
        self.render_confirmation(ui, host_busy);
        self.render_export_confirmation(ui, host_busy);
    }

    fn start_scan(&mut self) {
        if self.is_busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.foreground_scan_generation = self.foreground_scan_generation.wrapping_add(1);
        self.operation = Some(Operation::Scanning);
        self.progress = None;
        self.error = None;
        self.update_error = None;
        self.scan_result = None;
        self.update_scan_result = None;
        self.packages.clear();
        self.updates.clear();
        self.ignored_updates.clear();
        self.updates_disabled = false;
        thread::spawn(move || {
            let progress_sender = sender.clone();
            let progress = move |progress| {
                let _ = progress_sender.send(WorkerMessage::Progress(progress));
            };
            let packages = provider.scan_packages(&progress);
            let updates = provider.scan_updates(&progress);
            let backups = provider.list_rollback_backups();
            let _ = sender.send(WorkerMessage::ScanFinished(packages, updates, backups));
        });
    }

    pub fn refresh_local_inventory_on_entry(&mut self) {
        if self.is_busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.foreground_scan_generation = self.foreground_scan_generation.wrapping_add(1);
        self.operation = Some(Operation::Scanning);
        self.progress = None;
        self.error = None;
        self.rollback_error = None;
        self.scan_result = None;
        self.packages.clear();
        self.rollback_backups.clear();
        thread::spawn(move || {
            let progress_sender = sender.clone();
            let progress = move |progress| {
                let _ = progress_sender.send(WorkerMessage::Progress(progress));
            };
            let packages = provider
                .scan_packages(&progress)
                .map_err(|error| error.to_string());
            let backups = provider.list_rollback_backups();
            let _ = sender.send(WorkerMessage::LocalScanFinished(packages, backups));
        });
    }

    fn render_inventory(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.add_space(10.0);
        ui.separator();
        ui.heading("第三方驱动库存");
        if self.scan_result.is_none() {
            ui.label("扫描成功后可浏览 Driver Store 中的第三方驱动包。");
            return;
        }

        let classes = self
            .packages
            .iter()
            .map(|package| package.class_name.as_str())
            .filter(|class_name| !class_name.is_empty())
            .collect::<std::collections::BTreeSet<_>>();
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.inventory_query)
                    .hint_text("搜索 INF、提供商、设备类、版本或签名者")
                    .desired_width(250.0),
            );
            egui::ComboBox::from_id_source("kudu_driver_inventory_class")
                .selected_text(if self.inventory_class_filter.is_empty() {
                    "所有设备类"
                } else {
                    self.inventory_class_filter.as_str()
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.inventory_class_filter,
                        String::new(),
                        "所有设备类",
                    );
                    for class_name in &classes {
                        ui.selectable_value(
                            &mut self.inventory_class_filter,
                            (*class_name).to_owned(),
                            *class_name,
                        );
                    }
                });
            egui::ComboBox::from_id_source("kudu_driver_inventory_binding")
                .selected_text(match self.inventory_binding_filter.as_str() {
                    "bound" => "有设备记录",
                    "unbound" => "未发现设备记录",
                    "unknown" => "设备状态未知",
                    _ => "所有绑定状态",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.inventory_binding_filter,
                        String::new(),
                        "所有绑定状态",
                    );
                    ui.selectable_value(
                        &mut self.inventory_binding_filter,
                        "bound".to_owned(),
                        "有设备记录",
                    );
                    ui.selectable_value(
                        &mut self.inventory_binding_filter,
                        "unbound".to_owned(),
                        "未发现设备记录",
                    );
                    ui.selectable_value(
                        &mut self.inventory_binding_filter,
                        "unknown".to_owned(),
                        "设备状态未知",
                    );
                });
            egui::ComboBox::from_id_source("kudu_driver_inventory_superseded")
                .selected_text(match self.inventory_age_filter.as_str() {
                    "candidate" => "已确认旧版候选",
                    "other" => "其他包",
                    _ => "所有版本状态",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.inventory_age_filter,
                        String::new(),
                        "所有版本状态",
                    );
                    ui.selectable_value(
                        &mut self.inventory_age_filter,
                        "candidate".to_owned(),
                        "已确认旧版候选",
                    );
                    ui.selectable_value(
                        &mut self.inventory_age_filter,
                        "other".to_owned(),
                        "其他包",
                    );
                });
            egui::ComboBox::from_id_source("kudu_driver_inventory_sort")
                .selected_text(match self.inventory_sort {
                    InventorySort::PublishedName => "按发布 INF",
                    InventorySort::Provider => "按提供商",
                    InventorySort::ClassName => "按设备类",
                    InventorySort::Version => "按版本",
                    InventorySort::Size => "按大小",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.inventory_sort,
                        InventorySort::PublishedName,
                        "按发布 INF",
                    );
                    ui.selectable_value(
                        &mut self.inventory_sort,
                        InventorySort::Provider,
                        "按提供商",
                    );
                    ui.selectable_value(
                        &mut self.inventory_sort,
                        InventorySort::ClassName,
                        "按设备类",
                    );
                    ui.selectable_value(&mut self.inventory_sort, InventorySort::Version, "按版本");
                    ui.selectable_value(&mut self.inventory_sort, InventorySort::Size, "按大小");
                });
            if ui
                .button(if self.inventory_sort_descending {
                    "降序 ↓"
                } else {
                    "升序 ↑"
                })
                .clicked()
            {
                self.inventory_sort_descending = !self.inventory_sort_descending;
            }
        });
        ui.small("绑定状态来自 Windows 的 PnP 签名驱动记录；包目录或绑定信息不可读取时明确显示未知。大小是包内文件长度合计，不代表独占磁盘空间或删除后的实际释放量。库存仅列第三方驱动包，不代表可安全删除。");
        if let Some(result) = &self.scan_result {
            match result.enumeration_mode {
                KuduDriverEnumerationMode::StructuredXml => {
                    ui.small("枚举方式：PnPUtil 机器可读 XML。");
                }
                KuduDriverEnumerationMode::LegacyTextFallback => {
                    ui.colored_label(
                        crate::material::warning(),
                        "兼容模式：使用旧版文本清单；输出可能随 Windows 显示语言变化。",
                    );
                }
                KuduDriverEnumerationMode::Unknown => {
                    ui.colored_label(
                        crate::material::warning(),
                        "驱动清单枚举来源未知；请重新扫描后再执行导出或清理。",
                    );
                }
            }
        }

        let query = self.inventory_query.trim().to_ascii_lowercase();
        let class_filter = self.inventory_class_filter.as_str();
        let binding_filter = self.inventory_binding_filter.as_str();
        let age_filter = self.inventory_age_filter.as_str();
        let mut rows = self
            .packages
            .iter()
            .filter(|package| {
                if !class_filter.is_empty() && package.class_name != class_filter {
                    return false;
                }
                let binding_matches = match binding_filter {
                    "bound" => package.binding_state == KuduDriverBindingState::BoundToDeviceRecord,
                    "unbound" => package.binding_state == KuduDriverBindingState::NoDeviceRecord,
                    "unknown" => package.binding_state == KuduDriverBindingState::Unknown,
                    _ => true,
                };
                let age_matches = match age_filter {
                    "candidate" => !package.is_current,
                    "other" => package.is_current,
                    _ => true,
                };
                let query_matches = query.is_empty()
                    || [
                        package.published_name.as_str(),
                        package.original_name.as_str(),
                        package.provider.as_str(),
                        package.class_name.as_str(),
                        package.version.as_str(),
                        package.date.as_str(),
                        package.signer.as_str(),
                    ]
                    .iter()
                    .any(|value| value.to_ascii_lowercase().contains(&query));
                binding_matches && age_matches && query_matches
            })
            .collect::<Vec<_>>();
        let sort = self.inventory_sort;
        let descending = self.inventory_sort_descending;
        rows.sort_by(|left, right| {
            let order = match sort {
                InventorySort::PublishedName => left.published_name.cmp(&right.published_name),
                InventorySort::Provider => left.provider.cmp(&right.provider),
                InventorySort::ClassName => left.class_name.cmp(&right.class_name),
                InventorySort::Version => compare_inventory_versions(&left.version, &right.version),
                InventorySort::Size => left
                    .size_known
                    .cmp(&right.size_known)
                    .then_with(|| left.size_bytes.cmp(&right.size_bytes)),
            };
            if descending {
                order.reverse()
            } else {
                order
            }
        });
        let selected_count = self.inventory_selected.len();
        let visible_ids = rows
            .iter()
            .map(|package| package.id.clone())
            .collect::<Vec<_>>();
        let export_enabled = !host_busy
            && !self.is_busy()
            && self.export_confirmation.is_none()
            && self.confirmation.is_none()
            && self.restore_confirmation.is_none();
        let mut export_selected_clicked = false;
        let mut export_all_clicked = false;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    export_enabled && selected_count > 0 && selected_count <= 500,
                    egui::Button::new(format!("导出所选 ({selected_count})")),
                )
                .clicked()
            {
                export_selected_clicked = true;
            }
            if ui
                .add_enabled(
                    export_enabled && !self.packages.is_empty() && self.packages.len() <= 500,
                    egui::Button::new(format!("导出全部库存 ({})", self.packages.len())),
                )
                .clicked()
            {
                export_all_clicked = true;
            }
            if ui
                .add_enabled(!visible_ids.is_empty(), egui::Button::new("选中筛选结果"))
                .clicked()
            {
                for id in &visible_ids {
                    if self.inventory_selected.len() >= 500 {
                        break;
                    }
                    self.inventory_selected.insert(id.clone());
                }
            }
            if ui
                .add_enabled(
                    !self.inventory_selected.is_empty(),
                    egui::Button::new("清空选择"),
                )
                .clicked()
            {
                self.inventory_selected.clear();
            }
        });
        if selected_count > 500 || self.packages.len() > 500 {
            ui.small("单次最多导出 500 个驱动包；请筛选并分批选择。");
        }
        ui.label(format!(
            "显示 {} / {} 项 · 已选 {} 项",
            rows.len(),
            self.packages.len(),
            self.inventory_selected.len()
        ));
        if rows.is_empty() {
            ui.label("没有符合筛选条件的第三方驱动包。");
        } else {
            let inventory_selected = &mut self.inventory_selected;
            egui::ScrollArea::horizontal().show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (width, title) in [
                        (42.0, "选择"),
                        (88.0, "发布 INF"),
                        (150.0, "提供商"),
                        (135.0, "原始 INF"),
                        (105.0, "设备类"),
                        (105.0, "版本"),
                        (95.0, "日期"),
                        (155.0, "签名者"),
                        (120.0, "设备记录"),
                        (100.0, "目录大小"),
                        (125.0, "版本判断"),
                    ] {
                        ui.add_sized(
                            [width, 22.0],
                            egui::Label::new(RichText::new(title).strong()).truncate(true),
                        );
                    }
                });
                egui::ScrollArea::vertical().max_height(320.0).show_rows(
                    ui,
                    26.0,
                    rows.len(),
                    |ui, visible_rows| {
                        for row_index in visible_rows {
                            let package = rows[row_index];
                            ui.horizontal(|ui| {
                                let mut selected = inventory_selected.contains(&package.id);
                                if ui
                                    .add_enabled_ui(
                                        selected || inventory_selected.len() < 500,
                                        |ui| {
                                            ui.add_sized(
                                                [42.0, 22.0],
                                                egui::Checkbox::new(&mut selected, ""),
                                            )
                                        },
                                    )
                                    .inner
                                    .changed()
                                {
                                    if selected {
                                        inventory_selected.insert(package.id.clone());
                                    } else {
                                        inventory_selected.remove(&package.id);
                                    }
                                }
                                for (width, value) in [
                                    (88.0, package.published_name.as_str()),
                                    (150.0, package.provider.as_str()),
                                    (135.0, package.original_name.as_str()),
                                    (105.0, package.class_name.as_str()),
                                    (105.0, package.version.as_str()),
                                    (95.0, package.date.as_str()),
                                    (155.0, package.signer.as_str()),
                                ] {
                                    ui.add_sized(
                                        [width, 22.0],
                                        egui::Label::new(value).truncate(true),
                                    );
                                }
                                let binding_label = match package.binding_state {
                                    KuduDriverBindingState::BoundToDeviceRecord => "有设备记录",
                                    KuduDriverBindingState::NoDeviceRecord => "未发现记录",
                                    KuduDriverBindingState::Unknown => "未知",
                                };
                                ui.add_sized(
                                    [120.0, 22.0],
                                    egui::Label::new(binding_label).truncate(true),
                                );
                                let size_label = if package.size_known {
                                    format_bytes(package.size_bytes)
                                } else {
                                    "未知".to_owned()
                                };
                                ui.add_sized(
                                    [100.0, 22.0],
                                    egui::Label::new(size_label).truncate(true),
                                );
                                ui.add_sized(
                                    [125.0, 22.0],
                                    egui::Label::new(if package.is_current {
                                        "未判为旧版候选"
                                    } else {
                                        "已确认旧版候选"
                                    })
                                    .truncate(true),
                                );
                            });
                        }
                    },
                );
            });
        }
        if export_selected_clicked {
            let selection = self
                .packages
                .iter()
                .filter(|package| self.inventory_selected.contains(&package.id))
                .map(export_selection)
                .collect();
            self.choose_export_destination(selection);
        } else if export_all_clicked {
            let selection = self.packages.iter().map(export_selection).collect();
            self.choose_export_destination(selection);
        }
    }

    fn choose_export_destination(&mut self, packages: Vec<KuduDriverExportSelection>) {
        if packages.is_empty() {
            self.export_error = Some("请先选择要导出的驱动包。".to_owned());
            return;
        }
        if packages.len() > 500 {
            self.export_error = Some("单次最多导出 500 个驱动包。".to_owned());
            return;
        }
        if let Some(target_directory) = rfd::FileDialog::new().pick_folder() {
            self.export_error = None;
            self.export_confirmation = Some(KuduDriverExportRequest {
                confirmed: false,
                target_directory: target_directory.to_string_lossy().into_owned(),
                output_directory: None,
                packages,
            });
        }
    }

    fn render_export_result(&self, ui: &mut egui::Ui) {
        let Some(result) = &self.export_result else {
            return;
        };
        ui.add_space(10.0);
        ui.separator();
        ui.heading("最近一次驱动导出");
        if result.output_directory.is_empty() {
            ui.label("没有创建导出目录；所选包没有通过库存身份复核。 ");
        } else {
            ui.label(format!("导出位置：{}", result.output_directory));
        }
        if result.cancelled {
            ui.colored_label(
                Color32::from_rgb(220, 170, 70),
                "导出已取消；此前生成的文件已保留。",
            );
        }
        for item in &result.items {
            let status = match item.status {
                KuduDriverExportItemStatus::Exported => "已导出",
                KuduDriverExportItemStatus::Failed => "失败",
                KuduDriverExportItemStatus::SkippedChanged => "已跳过（库存信息变化）",
                KuduDriverExportItemStatus::Cancelled => "已取消",
                KuduDriverExportItemStatus::NotAttempted => "未处理",
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{} · {status}", item.published_name));
                if let Some(path) = &item.exported_inf_path {
                    ui.label(path);
                } else if let Some(error) = &item.error {
                    ui.colored_label(Color32::LIGHT_RED, error);
                }
            });
        }
    }

    fn render_export_confirmation(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        let Some(request) = self.export_confirmation.clone() else {
            return;
        };
        let mut open = true;
        let can_confirm = !host_busy && !self.is_busy();
        egui::Window::new("确认导出驱动包")
            .collapsible(false)
            .resizable(true)
            .open(&mut open)
            .show(ui.ctx(), |ui| {
                ui.label(format!("将导出 {} 个明确选择的第三方驱动包。", request.packages.len()));
                ui.label(format!("所选目录：{}", request.target_directory));
                ui.label("将创建新的专用子目录，不覆盖已有文件。此操作只导出驱动文件，不安装或删除驱动。");
                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    for package in &request.packages {
                        ui.label(format!(
                            "{} · {} · {} · {}",
                            package.published_name,
                            package.provider,
                            package.original_name,
                            package.version
                        ));
                    }
                });
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(can_confirm, egui::Button::new("确认并导出"))
                        .clicked()
                    {
                        self.export_confirmation = None;
                        let mut confirmed = request.clone();
                        confirmed.confirmed = true;
                        self.start_export(confirmed);
                    }
                    if ui.button("取消").clicked() {
                        self.export_confirmation = None;
                    }
                });
            });
        if !open {
            self.export_confirmation = None;
        }
    }

    fn start_export(&mut self, request: KuduDriverExportRequest) {
        if self.is_busy() || !request.confirmed {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let cancellation = Arc::new(AtomicBool::new(false));
        let worker_cancellation = Arc::clone(&cancellation);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Exporting);
        self.export_cancellation = Some(cancellation);
        self.export_result = None;
        self.export_error = None;
        self.task_outcome = None;
        self.progress = None;
        thread::spawn(move || {
            let progress_sender = sender.clone();
            let progress = move |progress| {
                let _ = progress_sender.send(WorkerMessage::Progress(progress));
            };
            let is_cancelled = || worker_cancellation.load(Ordering::Acquire);
            let result = provider.export_packages(&request, &progress, &is_cancelled);
            let _ = sender.send(WorkerMessage::ExportFinished(result));
        });
    }

    fn render_updates(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.add_space(12.0);
        ui.separator();
        ui.heading("Windows Update 驱动更新");
        if self.updates.is_empty() {
            ui.label(if self.update_scan_result.is_some() {
                "没有可安装的更新。"
            } else {
                "尚未扫描。"
            });
        }
        let controls_disabled = host_busy || self.is_busy() || self.confirmation.is_some();
        for update in &mut self.updates {
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!controls_disabled, |ui| {
                    ui.checkbox(&mut update.selected, "");
                });
                ui.vertical(|ui| {
                    ui.label(RichText::new(&update.device_name).strong());
                    ui.label(format!(
                        "{} · {} → {} · {} · {}",
                        update.provider,
                        if update.current_version.is_empty() {
                            "未知版本"
                        } else {
                            &update.current_version
                        },
                        update.available_version,
                        update.class_name,
                        update.download_size
                    ));
                    if update.is_hidden {
                        ui.label("已在 Windows Update 中隐藏");
                    }
                });
                if ui
                    .add_enabled(!controls_disabled, egui::Button::new("忽略"))
                    .clicked()
                {
                    self.confirmation = Some(PendingAction::Ignore(
                        update.update_id.clone(),
                        true,
                        format!("{} · {}", update.device_name, update.update_title),
                    ));
                }
            });
        }
        if !self.ignored_updates.is_empty() {
            ui.collapsing(
                format!("已忽略或隐藏 {} 项", self.ignored_updates.len()),
                |ui| {
                    for update in &self.ignored_updates {
                        ui.horizontal(|ui| {
                            ui.label(format!(
                                "{} · {} · {}",
                                update.device_name, update.provider, update.available_version
                            ));
                            if ui
                                .add_enabled(!controls_disabled, egui::Button::new("恢复显示"))
                                .clicked()
                            {
                                self.confirmation = Some(PendingAction::Ignore(
                                    update.update_id.clone(),
                                    false,
                                    format!("{} · {}", update.device_name, update.update_title),
                                ));
                            }
                        });
                    }
                },
            );
        }
    }

    fn render_stale_packages(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        ui.add_space(12.0);
        ui.separator();
        ui.heading("已替代的驱动包");
        let stale_count = self
            .packages
            .iter()
            .filter(|package| !package.is_current)
            .count();
        if stale_count == 0 {
            ui.label(if self.scan_result.is_some() {
                "没有确认可移除的过期驱动包。"
            } else {
                "尚未扫描。"
            });
        }
        let controls_disabled = host_busy || self.is_busy() || self.confirmation.is_some();
        for package in self
            .packages
            .iter_mut()
            .filter(|package| !package.is_current)
        {
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!controls_disabled, |ui| {
                    ui.checkbox(&mut package.selected, "");
                });
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(format!("{} · {}", package.provider, package.original_name))
                            .strong(),
                    );
                    ui.label(format!(
                        "{} · {} · {} · {}",
                        package.published_name,
                        package.version,
                        package.class_name,
                        if package.size_known {
                            format!("包内文件长度 {}", format_bytes(package.size_bytes))
                        } else {
                            "包内文件长度未知".to_owned()
                        }
                    ));
                });
            });
        }
        let selected_updates = self.updates.iter().filter(|update| update.selected).count();
        let selected_packages = self
            .packages
            .iter()
            .filter(|package| !package.is_current && package.selected)
            .count();
        if selected_updates + selected_packages > 0 {
            ui.add_space(6.0);
            if ui
                .add_enabled(
                    !host_busy && !self.is_busy() && self.confirmation.is_none(),
                    egui::Button::new(format!(
                        "审核并应用所选更新 / 移除（{} 项）",
                        selected_updates + selected_packages
                    )),
                )
                .clicked()
            {
                let request = KuduDriverApplyRequest {
                    confirmed: false,
                    update_ids: self
                        .updates
                        .iter()
                        .filter(|update| update.selected)
                        .map(|update| update.update_id.clone())
                        .collect(),
                    stale_published_names: self
                        .packages
                        .iter()
                        .filter(|package| !package.is_current && package.selected)
                        .map(|package| package.published_name.clone())
                        .collect(),
                };
                self.confirmation = Some(PendingAction::Apply(request));
            }
        }
    }

    fn render_action_result(&mut self, ui: &mut egui::Ui) {
        let Some(result) = &self.action_result else {
            return;
        };
        ui.add_space(10.0);
        ui.separator();
        ui.heading("最近一次操作");
        let space_summary = if result.space_recovered_complete {
            format!(
                "已移除包内文件长度估算 {}（非实际磁盘释放量）",
                format_bytes(result.space_recovered)
            )
        } else {
            format!(
                "已移除包内文件长度估算 {}（其余大小未知，非实际磁盘释放量）",
                format_bytes(result.space_recovered)
            )
        };
        let update_result_pending = result
            .errors
            .iter()
            .any(|error| error.item == "Windows Update 结果待定");
        if update_result_pending {
            ui.colored_label(
                Color32::from_rgb(230, 180, 80),
                "Windows Update 最终状态待定；本次未继续执行旧驱动包清理。",
            );
        }
        ui.label(format!(
            "安装 {} · 移除 {} · 失败 {} · {}",
            result.installed, result.removed, result.failed, space_summary
        ));
        if result.reboot_required {
            ui.colored_label(
                Color32::from_rgb(230, 180, 80),
                "Windows Update 要求重启后完成驱动更换。",
            );
        }
        for error in &result.errors {
            ui.colored_label(
                Color32::LIGHT_RED,
                format!("{}：{}", error.item, error.reason),
            );
        }
    }

    fn render_rollback_backups(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        if self.rollback_backups.is_empty() {
            return;
        }
        ui.add_space(10.0);
        ui.separator();
        ui.heading("驱动回滚副本");
        ui.label(
            "移除前已导出 INF 和关联文件。恢复操作会再次请求确认，并提交给 Windows Driver Store。",
        );
        let can_restore = !host_busy && !self.is_busy() && self.restore_confirmation.is_none();
        for backup in self.rollback_backups.clone() {
            ui.horizontal(|ui| {
                ui.label(&backup);
                if ui
                    .add_enabled(can_restore, egui::Button::new("恢复此驱动"))
                    .clicked()
                {
                    self.restore_confirmation = Some(backup);
                }
            });
        }
    }

    fn render_confirmation(&mut self, ui: &mut egui::Ui, host_busy: bool) {
        if let Some(path) = self.restore_confirmation.clone() {
            let can_restore = !host_busy && !self.is_busy();
            let mut open = true;
            egui::Window::new("确认恢复驱动")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    ui.label(
                        "此操作会将回滚副本重新提交给 Windows，可能更换当前设备驱动并需要重启。",
                    );
                    ui.label(&path);
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(can_restore, egui::Button::new("确认恢复"))
                            .clicked()
                        {
                            self.restore_confirmation = None;
                            self.start_restore(path.clone());
                        }
                        if ui.button("取消").clicked() {
                            self.restore_confirmation = None;
                        }
                    });
                });
            if !open {
                self.restore_confirmation = None;
            }
        }
        if let Some(action) = self.confirmation.clone() {
            let is_apply = matches!(&action, PendingAction::Apply(_));
            let apply_details = match &action {
                PendingAction::Apply(request) => {
                    let mut details = Vec::new();
                    for id in &request.update_ids {
                        details.push(
                            self.updates
                                .iter()
                                .find(|update| &update.update_id == id)
                                .map(|update| {
                                    format!(
                                        "安装：{} · {} → {}",
                                        update.update_title,
                                        if update.current_version.is_empty() {
                                            "未知版本"
                                        } else {
                                            &update.current_version
                                        },
                                        update.available_version
                                    )
                                })
                                .unwrap_or_else(|| format!("安装：{id}")),
                        );
                    }
                    for name in &request.stale_published_names {
                        details.push(
                            self.packages
                                .iter()
                                .find(|package| package.published_name.eq_ignore_ascii_case(name))
                                .map(|package| {
                                    format!(
                                        "移除：{} · {} · {} {}",
                                        package.provider,
                                        package.original_name,
                                        package.published_name,
                                        package.version
                                    )
                                })
                                .unwrap_or_else(|| format!("移除：{name}")),
                        );
                    }
                    details
                }
                PendingAction::Ignore(_, _, _) => Vec::new(),
            };
            let ignore_details = match &action {
                PendingAction::Ignore(_, ignored, title) => Some((*ignored, title.clone())),
                PendingAction::Apply(_) => None,
            };
            let can_confirm = !host_busy && !self.is_busy();
            let title = if is_apply {
                "审核驱动变更"
            } else {
                "确认忽略状态"
            };
            let mut open = true;
            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ui.ctx(), |ui| {
                    if is_apply {
                        let PendingAction::Apply(request) = &action else { return };
                        ui.label(format!("安装 Windows Update 驱动 {} 项；移除已替代驱动 {} 项。", request.update_ids.len(), request.stale_published_names.len()));
                        ui.label("安装可能要求重启。每个过期包会先导出回滚副本；若导出失败，该包不会被删除。移除前还会重新扫描并确认它未绑定设备。" );
                        egui::ScrollArea::vertical().max_height(200.0).show(ui, |ui| {
                            for detail in &apply_details {
                                ui.label(detail);
                            }
                        });
                    } else if let Some((ignored, title)) = &ignore_details {
                        ui.label(title);
                        ui.label(if *ignored { "将此更新加入 Kudu 忽略列表，并尝试在 Windows Update 中隐藏。" } else { "将此更新从 Kudu 忽略列表移除，并尝试在 Windows Update 中恢复显示。" });
                    }
                    ui.horizontal(|ui| {
                        let label = if is_apply { "确认并执行" } else { "确认" };
                        if ui.add_enabled(can_confirm, egui::Button::new(label)).clicked() {
                            let action = self.confirmation.take();
                            match action {
                                Some(PendingAction::Apply(mut request)) => {
                                    request.confirmed = true;
                                    self.start_apply(request);
                                }
                                Some(PendingAction::Ignore(id, ignored, _)) => self.start_ignore(id, ignored),
                                None => {}
                            }
                        }
                        if ui.button("取消").clicked() { self.confirmation = None; }
                    });
                });
            if !open {
                self.confirmation = None;
            }
        }
    }

    fn start_apply(&mut self, request: KuduDriverApplyRequest) {
        if self.is_busy() || !request.confirmed {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Applying);
        self.action_result = None;
        self.progress = None;
        thread::spawn(move || {
            let progress_sender = sender.clone();
            let progress = move |progress| {
                let _ = progress_sender.send(WorkerMessage::Progress(progress));
            };
            let result = provider.apply(&request, &progress);
            let _ = sender.send(WorkerMessage::ApplyFinished(result));
        });
    }

    fn start_restore(&mut self, path: String) {
        if self.is_busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Restoring);
        self.progress = None;
        self.action_result = None;
        thread::spawn(move || {
            let progress_sender = sender.clone();
            let progress = move |progress| {
                let _ = progress_sender.send(WorkerMessage::Progress(progress));
            };
            let request = KuduDriverRestoreRequest {
                confirmed: true,
                exported_inf_path: path.clone(),
            };
            let result = provider.restore_exported_driver(&request, &progress);
            let _ = sender.send(WorkerMessage::RestoreFinished(path, result));
        });
    }

    fn start_ignore(&mut self, id: String, ignored: bool) {
        if self.is_busy() {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Ignoring);
        self.progress = None;
        self.update_error = None;
        thread::spawn(move || {
            let result = provider.set_update_ignored(&id, ignored);
            let _ = sender.send(WorkerMessage::IgnoreFinished(id, ignored, result));
        });
    }

    fn move_ignored_update(&mut self, id: &str, ignored: bool) {
        if ignored {
            if let Some(index) = self
                .updates
                .iter()
                .position(|update| update.update_id == id)
            {
                let mut update = self.updates.remove(index);
                update.selected = false;
                self.ignored_updates.push(update);
            }
        } else if let Some(index) = self
            .ignored_updates
            .iter()
            .position(|update| update.update_id == id)
        {
            let mut update = self.ignored_updates.remove(index);
            update.is_hidden = false;
            update.selected = true;
            self.updates.push(update);
        }
        if let Some(result) = &mut self.update_scan_result {
            result.total_available = self.updates.len();
        }
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1_073_741_824 {
        format!("{:.1} GiB", bytes as f64 / 1_073_741_824.0)
    } else if bytes >= 1_048_576 {
        format!("{:.1} MiB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn export_selection(
    package: &app_core::kudu_driver_manager::KuduDriverPackage,
) -> KuduDriverExportSelection {
    KuduDriverExportSelection {
        published_name: package.published_name.clone(),
        original_name: package.original_name.clone(),
        provider: package.provider.clone(),
        class_name: package.class_name.clone(),
        version: package.version.clone(),
    }
}

fn compare_inventory_versions(left: &str, right: &str) -> std::cmp::Ordering {
    fn numeric_parts(value: &str) -> Option<Vec<u64>> {
        value
            .split('.')
            .map(|part| {
                (!part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
                    .then(|| part.parse::<u64>().ok())
                    .flatten()
            })
            .collect()
    }

    match (numeric_parts(left), numeric_parts(right)) {
        (Some(left_parts), Some(right_parts)) => {
            for index in 0..left_parts.len().max(right_parts.len()) {
                match left_parts
                    .get(index)
                    .copied()
                    .unwrap_or(0)
                    .cmp(&right_parts.get(index).copied().unwrap_or(0))
                {
                    std::cmp::Ordering::Equal => {}
                    order => return order,
                }
            }
            std::cmp::Ordering::Equal
        }
        _ => left.to_ascii_lowercase().cmp(&right.to_ascii_lowercase()),
    }
}

#[cfg(test)]
mod tests {
    use super::KuduDriverManagerPanel;
    use app_core::kudu_driver_manager::{
        KuduDriverActionResult, KuduDriverApplyRequest, KuduDriverEnumerationMode,
        KuduDriverIgnoreResult, KuduDriverManagerProvider, KuduDriverProgress,
        KuduDriverRestoreRequest, KuduDriverScanResult, KuduDriverUpdateScanResult,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    struct ConstructionScanProvider {
        update_scans: AtomicUsize,
        package_scans: AtomicUsize,
    }

    impl KuduDriverManagerProvider for ConstructionScanProvider {
        fn scan_packages(
            &self,
            _progress: &dyn Fn(KuduDriverProgress),
        ) -> Result<KuduDriverScanResult, String> {
            self.package_scans.fetch_add(1, Ordering::SeqCst);
            Ok(KuduDriverScanResult {
                packages: Vec::new(),
                total_stale_size: 0,
                total_stale_count: 0,
                total_current_count: 0,
                enumeration_mode: KuduDriverEnumerationMode::Unknown,
            })
        }

        fn scan_updates(
            &self,
            _progress: &dyn Fn(KuduDriverProgress),
        ) -> Result<KuduDriverUpdateScanResult, String> {
            self.update_scans.fetch_add(1, Ordering::SeqCst);
            Err("test scan failure".to_owned())
        }

        fn set_update_ignored(
            &self,
            _update_id: &str,
            _ignored: bool,
        ) -> Result<KuduDriverIgnoreResult, String> {
            unreachable!("startup scan must not modify ignored updates")
        }

        fn list_rollback_backups(&self) -> Result<Vec<String>, String> {
            unreachable!("startup scan must not enumerate rollback backups")
        }

        fn apply(
            &self,
            _request: &KuduDriverApplyRequest,
            _progress: &dyn Fn(KuduDriverProgress),
        ) -> Result<KuduDriverActionResult, String> {
            unreachable!("startup scan must not apply driver changes")
        }

        fn restore_exported_driver(
            &self,
            _request: &KuduDriverRestoreRequest,
            _progress: &dyn Fn(KuduDriverProgress),
        ) -> Result<KuduDriverActionResult, String> {
            unreachable!("startup scan must not restore drivers")
        }
    }

    #[test]
    fn panel_construction_does_not_start_windows_update_or_driver_scans() {
        let provider = Arc::new(ConstructionScanProvider {
            update_scans: AtomicUsize::new(0),
            package_scans: AtomicUsize::new(0),
        });

        let _panel = KuduDriverManagerPanel::new(provider.clone());

        assert_eq!(provider.update_scans.load(Ordering::SeqCst), 0);
        assert_eq!(provider.package_scans.load(Ordering::SeqCst), 0);
    }
}
