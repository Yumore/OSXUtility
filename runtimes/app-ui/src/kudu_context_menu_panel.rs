use app_core::cancellation::CancellationToken;
use app_core::kudu_config::KuduSettingsProvider;
use app_core::kudu_context_menu::{
    apply_kudu_context_menu_updates, filter_kudu_context_menu_entries,
    group_kudu_context_menu_entries, kudu_context_menu_base_entries,
    prepare_kudu_context_menu_apply, selected_kudu_context_menu_actions, KuduContextMenuAction,
    KuduContextMenuActionRequest, KuduContextMenuApplyProgress, KuduContextMenuApplyResult,
    KuduContextMenuEntry, KuduContextMenuFilters, KuduContextMenuProvider,
    KuduContextMenuScanProgress, KuduContextMenuScanResult, KuduContextMenuScope,
    KuduContextMenuSource, KuduContextMenuStatus,
};
use crate::responsive_layout;
use eframe::egui::{self, Color32, RichText, TextEdit};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::{mpsc, Arc};
use std::thread;

type ScanReceiver = mpsc::Receiver<Result<KuduContextMenuScanResult, String>>;
type ApplyReceiver = mpsc::Receiver<Result<KuduContextMenuApplyResult, String>>;

pub struct KuduContextMenuPanel {
    provider: Arc<dyn KuduContextMenuProvider>,
    settings_provider: Arc<dyn KuduSettingsProvider>,
    scan: Option<KuduContextMenuScanResult>,
    scan_receiver: Option<ScanReceiver>,
    scan_progress_receiver: Option<mpsc::Receiver<KuduContextMenuScanProgress>>,
    scan_cancellation: CancellationToken,
    scan_progress: Option<KuduContextMenuScanProgress>,
    apply_receiver: Option<ApplyReceiver>,
    apply_progress_receiver: Option<mpsc::Receiver<KuduContextMenuApplyProgress>>,
    apply_cancellation: CancellationToken,
    apply_progress: Option<KuduContextMenuApplyProgress>,
    filters: KuduContextMenuFilters,
    selected_ids: HashSet<String>,
    expanded_groups: HashSet<String>,
    pending_delete: Option<Vec<KuduContextMenuActionRequest>>,
    apply_result: Option<KuduContextMenuApplyResult>,
    error: Option<String>,
    notice_dismissed: bool,
    show_errors: bool,
    scan_started: bool,
}

impl KuduContextMenuPanel {
    pub fn new(
        provider: Arc<dyn KuduContextMenuProvider>,
        settings_provider: Arc<dyn KuduSettingsProvider>,
    ) -> Self {
        let notice_dismissed = read_notice_dismissed(settings_provider.as_ref());
        Self {
            provider,
            settings_provider,
            scan: None,
            scan_receiver: None,
            scan_progress_receiver: None,
            scan_cancellation: CancellationToken::default(),
            scan_progress: None,
            apply_receiver: None,
            apply_progress_receiver: None,
            apply_cancellation: CancellationToken::default(),
            apply_progress: None,
            filters: KuduContextMenuFilters::default(),
            selected_ids: HashSet::new(),
            expanded_groups: HashSet::new(),
            pending_delete: None,
            apply_result: None,
            error: None,
            notice_dismissed,
            show_errors: false,
            scan_started: false,
        }
    }

    pub fn poll(&mut self, context: &egui::Context) {
        self.poll_scan();
        self.poll_scan_progress();
        self.poll_apply();
        self.poll_apply_progress();
        if self.is_busy() {
            context.request_repaint_after(std::time::Duration::from_millis(150));
        }
    }

    pub fn is_busy(&self) -> bool {
        self.scan_receiver.is_some() || self.apply_receiver.is_some()
    }

    pub(crate) fn current_task_progress(&self) -> Option<crate::background_task_center::PanelTaskProgress> {
        if let Some(progress) = &self.apply_progress {
            return Some(crate::background_task_center::PanelTaskProgress::new(
                "更新右键菜单",
                Some(progress.current as u64),
                Some(progress.total as u64),
                progress.current_label.clone(),
            ));
        }
        self.scan_progress.as_ref().map(|progress| {
            crate::background_task_center::PanelTaskProgress::new(
                "扫描右键菜单",
                Some(progress.current as u64),
                Some(progress.total as u64),
                progress.current_label.clone(),
            )
        })
    }

    pub fn refresh_on_entry(&mut self) {
        self.start_scan();
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        self.poll(ui.ctx());
        ui.label("管理安装程序留下的右键菜单项。可禁用、重新启用或删除这些项目。");
        ui.add_space(8.0);
        if !self.notice_dismissed {
            self.render_windows_11_notice(ui);
        }
        if let Some(error) = &self.error {
            ui.colored_label(crate::material::error(), error);
        }
        self.render_scan_controls(ui);
        self.render_apply_result(ui);

        let Some(scan) = &self.scan else {
            if !self.scan_started {
                ui.add_space(20.0);
                ui.group(|ui| {
                    ui.label(RichText::new("扫描您的右键菜单").strong());
                    ui.label("查找已安装应用添加的右键菜单项，并选择要保留的项目。");
                    if ui.button("扫描").clicked() && !self.is_busy() {
                        self.start_scan();
                    }
                });
            }
            self.render_delete_confirmation(ui);
            return;
        };

        if scan.cancelled {
            ui.colored_label(
                crate::material::error(),
                "扫描已取消；这些部分结果仅供查看，请重新扫描后再操作。",
            );
        }
        let base_entries = kudu_context_menu_base_entries(&scan.entries);
        self.render_filters(ui, &base_entries);
        let visible = filter_kudu_context_menu_entries(&base_entries, &self.filters);
        if visible.is_empty() {
            ui.group(|ui| {
                ui.label(RichText::new("未找到项目").strong());
                ui.label("请尝试调整筛选条件，或点击“重新扫描”。");
            });
        } else {
            let groups = group_kudu_context_menu_entries(&visible);
            for group in groups {
                self.render_group(ui, group.binary, group.entries);
            }
        }
        self.render_admin_prompt(ui);
        self.render_bulk_actions(ui);
        self.render_delete_confirmation(ui);
    }

    fn poll_scan(&mut self) {
        let Some(receiver) = &self.scan_receiver else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(scan)) => {
                self.scan = Some(scan);
                self.selected_ids.clear();
                self.expanded_groups.clear();
                self.scan_receiver = None;
                self.scan_progress_receiver = None;
                self.scan_progress = None;
                self.apply_result = None;
                self.error = None;
            }
            Ok(Err(error)) => {
                self.error = Some(error);
                self.scan_receiver = None;
                self.scan_progress_receiver = None;
                self.scan_progress = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error = Some("扫描右键菜单的线程意外结束。".to_owned());
                self.scan_receiver = None;
                self.scan_progress_receiver = None;
                self.scan_progress = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn poll_scan_progress(&mut self) {
        let Some(receiver) = &self.scan_progress_receiver else {
            return;
        };
        while let Ok(progress) = receiver.try_recv() {
            self.scan_progress = Some(progress);
        }
    }

    fn poll_apply(&mut self) {
        let Some(receiver) = &self.apply_receiver else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(result)) => {
                if let Some(scan) = &mut self.scan {
                    apply_kudu_context_menu_updates(scan, &result);
                }
                for update in &result.updates {
                    self.selected_ids.remove(&update.entry_id);
                }
                self.apply_result = Some(result);
                self.apply_receiver = None;
                self.apply_progress_receiver = None;
                self.apply_progress = None;
                self.error = None;
            }
            Ok(Err(error)) => {
                self.error = Some(error);
                self.apply_receiver = None;
                self.apply_progress_receiver = None;
                self.apply_progress = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error = Some("执行右键菜单操作的线程意外结束。".to_owned());
                self.apply_receiver = None;
                self.apply_progress_receiver = None;
                self.apply_progress = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn poll_apply_progress(&mut self) {
        let Some(receiver) = &self.apply_progress_receiver else {
            return;
        };
        while let Ok(progress) = receiver.try_recv() {
            self.apply_progress = Some(progress);
        }
    }

    fn start_scan(&mut self) {
        if self.is_busy() {
            return;
        }
        self.scan_started = true;
        self.scan = None;
        self.selected_ids.clear();
        self.apply_result = None;
        self.error = None;
        self.scan_progress = None;
        self.scan_cancellation = CancellationToken::default();
        let cancellation = self.scan_cancellation.clone();
        let provider = Arc::clone(&self.provider);
        let (result_tx, result_rx) = mpsc::channel();
        let (progress_tx, progress_rx) = mpsc::channel();
        thread::spawn(move || {
            let result = provider.scan(&cancellation, &|progress| {
                let _ = progress_tx.send(progress);
            });
            let _ = result_tx.send(result);
        });
        self.scan_receiver = Some(result_rx);
        self.scan_progress_receiver = Some(progress_rx);
    }

    fn cancel_scan(&mut self) {
        self.scan_cancellation.cancel();
    }

    fn begin_apply(&mut self, actions: Vec<KuduContextMenuActionRequest>, delete_confirmed: bool) {
        if self.is_busy() {
            return;
        }
        let Some(scan) = &self.scan else {
            return;
        };
        let request = match prepare_kudu_context_menu_apply(scan, &actions, delete_confirmed) {
            Ok(request) => request,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        self.error = None;
        self.apply_result = None;
        self.apply_progress = None;
        self.apply_cancellation = CancellationToken::default();
        let cancellation = self.apply_cancellation.clone();
        let provider = Arc::clone(&self.provider);
        let (result_tx, result_rx) = mpsc::channel();
        let (progress_tx, progress_rx) = mpsc::channel();
        thread::spawn(move || {
            let result = provider.apply(&request, &cancellation, &|progress| {
                let _ = progress_tx.send(progress);
            });
            let _ = result_tx.send(result);
        });
        self.apply_receiver = Some(result_rx);
        self.apply_progress_receiver = Some(progress_rx);
    }

    fn request_action(&mut self, actions: Vec<KuduContextMenuActionRequest>) {
        if actions
            .iter()
            .any(|action| action.action == KuduContextMenuAction::Delete)
        {
            self.pending_delete = Some(actions);
        } else {
            self.begin_apply(actions, false);
        }
    }

    fn render_windows_11_notice(&mut self, ui: &mut egui::Ui) {
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Windows 11 提示").strong());
                    ui.label("在 Windows 11 上，经典右键菜单项显示在“显示更多选项”下（或按 Shift+F10）。");
                });
                if ui.button("知道了").clicked() {
                    self.notice_dismissed = true;
                    if let Err(error) = self
                        .settings_provider
                        .update_setting("ui.contextMenuWin11NoticeDismissed", Value::Bool(true))
                    {
                        self.error = Some(format!("保存提示设置失败：{error}"));
                    }
                }
            });
        });
        ui.add_space(8.0);
    }

    fn render_scan_controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let label = if self.scan.is_some() {
                "重新扫描"
            } else {
                "扫描"
            };
            if ui
                .add_enabled(!self.is_busy(), egui::Button::new(label))
                .clicked()
            {
                self.start_scan();
            }
            if self.scan_receiver.is_some() && ui.button("取消").clicked() {
                self.cancel_scan();
            }
            if let Some(scan) = &self.scan {
                ui.label(format!(
                    "已扫描 {} 项，耗时 {} ms",
                    scan.scanned, scan.scan_duration_ms
                ));
            }
        });
    }

    fn render_apply_result(&mut self, ui: &mut egui::Ui) {
        let Some(result) = self.apply_result.clone() else {
            return;
        };
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "已更新 {} 项，失败 {} 项。",
                        result.succeeded, result.failed
                    ))
                    .strong(),
                );
                if result.failed > 0
                    && ui
                        .button(if self.show_errors {
                            "隐藏失败详情"
                        } else {
                            "显示失败详情"
                        })
                        .clicked()
                {
                    self.show_errors = !self.show_errors;
                }
            });
            if self.show_errors {
                for error in &result.errors {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(crate::material::error(), &error.display_name);
                        ui.label(&error.reason);
                    });
                }
            }
        });
    }

    fn render_filters(&mut self, ui: &mut egui::Ui, entries: &[KuduContextMenuEntry]) {
        responsive_layout::field_row(ui, |ui| {
            responsive_layout::field_group(ui, "搜索", 220.0, |ui, width| {
                ui.add(
                    TextEdit::singleline(&mut self.filters.search)
                        .hint_text("按名称、命令或 DLL 搜索…")
                        .desired_width(width.min(260.0)),
                );
            });
            responsive_layout::field_group(ui, "范围", 100.0, |ui, width| {
                egui::ComboBox::from_id_source("kudu_context_menu_scope")
                    .width(width.min(150.0))
                    .selected_text(
                        self.filters
                            .scope
                            .map(KuduContextMenuScope::as_str)
                            .unwrap_or("所有范围"),
                    )
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.filters.scope, None, "所有范围");
                        for scope in available_scopes(entries) {
                            ui.selectable_value(&mut self.filters.scope, Some(scope), scope.as_str());
                        }
                    });
            });
            responsive_layout::field_group(ui, "来源", 100.0, |ui, width| {
                egui::ComboBox::from_id_source("kudu_context_menu_source")
                    .width(width.min(150.0))
                    .selected_text(
                        self.filters
                            .source
                            .map(KuduContextMenuSource::as_str)
                            .unwrap_or("所有来源"),
                    )
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.filters.source, None, "所有来源");
                        for source in available_sources(entries) {
                            ui.selectable_value(
                                &mut self.filters.source,
                                Some(source),
                                source.as_str(),
                            );
                        }
                    });
            });
            responsive_layout::field_group(ui, "状态", 100.0, |ui, width| {
                egui::ComboBox::from_id_source("kudu_context_menu_status")
                    .width(width.min(140.0))
                    .selected_text(
                        self.filters
                            .status
                            .map(KuduContextMenuStatus::as_str)
                            .unwrap_or("全部状态"),
                    )
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.filters.status, None, "全部状态");
                        ui.selectable_value(
                            &mut self.filters.status,
                            Some(KuduContextMenuStatus::Enabled),
                            "已启用",
                        );
                        ui.selectable_value(
                            &mut self.filters.status,
                            Some(KuduContextMenuStatus::Disabled),
                            "已禁用",
                        );
                    });
            });
        });
    }

    fn render_group(
        &mut self,
        ui: &mut egui::Ui,
        binary: String,
        entries: Vec<KuduContextMenuEntry>,
    ) {
        let group_id = format!("bin:{binary}");
        let expanded = self.expanded_groups.contains(&group_id);
        let selectable = entries
            .iter()
            .filter(|entry| !entry.protected)
            .collect::<Vec<_>>();
        let all_selected = !selectable.is_empty()
            && selectable
                .iter()
                .all(|entry| self.selected_ids.contains(&entry.id));
        ui.group(|ui| {
            ui.horizontal(|ui| {
                if !selectable.is_empty() {
                    let mut selected = all_selected;
                    if ui.checkbox(&mut selected, "").changed() {
                        for entry in &selectable {
                            if selected {
                                self.selected_ids.insert(entry.id.clone());
                            } else {
                                self.selected_ids.remove(&entry.id);
                            }
                        }
                    }
                }
                ui.label(RichText::new(&binary).strong());
                ui.label(format!("{} 项", entries.len()));
                if ui.button(if expanded { "收起" } else { "展开" }).clicked() {
                    if expanded {
                        self.expanded_groups.remove(&group_id);
                    } else {
                        self.expanded_groups.insert(group_id.clone());
                    }
                }
            });
            if expanded {
                ui.separator();
                for entry in &entries {
                    self.render_entry(ui, entry);
                }
            }
        });
        ui.add_space(4.0);
    }

    fn render_entry(&mut self, ui: &mut egui::Ui, entry: &KuduContextMenuEntry) {
        ui.horizontal_wrapped(|ui| {
            let mut selected = self.selected_ids.contains(&entry.id);
            if ui
                .add_enabled(
                    !entry.protected && self.apply_receiver.is_none(),
                    egui::Checkbox::new(&mut selected, ""),
                )
                .changed()
            {
                if selected {
                    self.selected_ids.insert(entry.id.clone());
                } else {
                    self.selected_ids.remove(&entry.id);
                }
            }
            ui.label(RichText::new(&entry.display_name).strong());
            ui.small(entry.scope.as_str());
            if entry.kind == app_core::kudu_context_menu::KuduContextMenuKind::Handler {
                ui.small("处理程序");
            }
            if entry.requires_admin {
                ui.colored_label(Color32::from_rgb(176, 112, 0), "管理员");
            }
            ui.small(entry.status.as_str());
            ui.small(entry.source.as_str());
            let subline = entry
                .command
                .as_deref()
                .or(entry.dll_path.as_deref())
                .or(entry.clsid.as_deref())
                .unwrap_or(&entry.key_path);
            ui.label(RichText::new(subline).monospace().small().weak());
            if !entry.protected {
                if entry.status == KuduContextMenuStatus::Enabled {
                    if ui
                        .add_enabled(self.apply_receiver.is_none(), egui::Button::new("禁用"))
                        .clicked()
                    {
                        self.request_action(vec![KuduContextMenuActionRequest {
                            entry_id: entry.id.clone(),
                            action: KuduContextMenuAction::Disable,
                        }]);
                    }
                } else if ui
                    .add_enabled(self.apply_receiver.is_none(), egui::Button::new("启用"))
                    .clicked()
                {
                    self.request_action(vec![KuduContextMenuActionRequest {
                        entry_id: entry.id.clone(),
                        action: KuduContextMenuAction::Enable,
                    }]);
                }
                if ui
                    .add_enabled(self.apply_receiver.is_none(), egui::Button::new("删除"))
                    .clicked()
                {
                    self.request_action(vec![KuduContextMenuActionRequest {
                        entry_id: entry.id.clone(),
                        action: KuduContextMenuAction::Delete,
                    }]);
                }
            }
        });
        ui.separator();
    }

    fn render_bulk_actions(&mut self, ui: &mut egui::Ui) {
        let count = self.selected_ids.len();
        if count == 0 || self.apply_receiver.is_some() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("已选择 {count} 项"));
            if ui.button("禁用所选项目").clicked() {
                self.start_selected_action(KuduContextMenuAction::Disable);
            }
            if ui.button("启用所选项目").clicked() {
                self.start_selected_action(KuduContextMenuAction::Enable);
            }
            if ui.button("删除所选项目").clicked() {
                self.start_selected_action(KuduContextMenuAction::Delete);
            }
        });
    }

    fn start_selected_action(&mut self, action: KuduContextMenuAction) {
        let Some(scan) = &self.scan else {
            return;
        };
        let actions = selected_kudu_context_menu_actions(&scan.entries, &self.selected_ids, action);
        self.request_action(actions);
    }

    fn render_admin_prompt(&mut self, ui: &mut egui::Ui) {
        if self.selected_ids.is_empty() || self.provider.is_elevated() {
            return;
        }
        let needs_admin = self.scan.as_ref().is_some_and(|scan| {
            scan.entries.iter().any(|entry| {
                self.selected_ids.contains(&entry.id) && entry.requires_admin && !entry.protected
            })
        });
        if !needs_admin {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                Color32::from_rgb(176, 112, 0),
                "部分所选项目需要管理员权限。",
            );
            if ui.button("以管理员身份重新启动").clicked() {
                if let Err(error) = self.provider.relaunch_as_admin() {
                    self.error = Some(error);
                }
            }
        });
    }

    fn render_delete_confirmation(&mut self, ui: &mut egui::Ui) {
        let Some(requests) = self.pending_delete.as_ref() else {
            return;
        };
        let count = requests.len();
        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new("确认删除右键菜单项？")
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                ui.label(format!(
                    "这将永久删除 {count} 个项目。只能通过导入注册表备份或重新安装来源应用撤销。"
                ));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    confirm = ui.button("删除").clicked();
                    cancel = ui.button("取消").clicked();
                });
            });
        if confirm {
            if let Some(actions) = self.pending_delete.take() {
                self.begin_apply(actions, true);
            }
        } else if cancel {
            self.pending_delete = None;
        }
    }
}

fn available_scopes(entries: &[KuduContextMenuEntry]) -> Vec<KuduContextMenuScope> {
    let mut scopes = entries.iter().map(|entry| entry.scope).collect::<Vec<_>>();
    scopes.sort_by_key(|scope| scope.as_str());
    scopes.dedup();
    scopes
}

fn available_sources(entries: &[KuduContextMenuEntry]) -> Vec<KuduContextMenuSource> {
    let mut sources = entries.iter().map(|entry| entry.source).collect::<Vec<_>>();
    sources.sort_by_key(|source| source.as_str());
    sources.dedup();
    sources
}

fn read_notice_dismissed(provider: &dyn KuduSettingsProvider) -> bool {
    provider
        .read_config()
        .ok()
        .flatten()
        .and_then(|config| config.get("settings").cloned())
        .and_then(|settings| settings.get("ui").cloned())
        .and_then(|ui| ui.get("contextMenuWin11NoticeDismissed").cloned())
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
}
