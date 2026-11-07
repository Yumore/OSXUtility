use app_core::c_cleaner_leftovers::{
    UninstallLeftoverAudit, UninstallLeftoverCandidate, UninstallLeftoverOperationResult,
    UninstallLeftoverRisk, UNINSTALL_LEFTOVER_RISK_CONFIRMATION,
};
use app_core::c_cleaner_uninstall::{
    has_no_recent_launch, is_shared_component, SoftwareUninstallAudit, SoftwareUninstallEntry,
    UninstallRiskKind, RISKY_UNINSTALL_CONFIRMATION,
};
use app_core::cancellation::CancellationToken;
use app_platform_windows::{
    quarantine_ccleaner_uninstall_leftovers, restore_ccleaner_uninstall_leftovers,
    scan_ccleaner_uninstall_leftovers, scan_kudu_uninstaller_inventory,
    ScheduledStandardUninstallSummary, WindowsScheduledStandardUninstaller,
};
use crate::responsive_layout;
use eframe::egui::{self, ComboBox, TextEdit};
use std::collections::BTreeSet;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

const PAGE_SIZE: usize = 100;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SortField {
    Name,
    Size,
    InstallDate,
    Publisher,
    Risk,
}

impl SortField {
    fn label(self) -> &'static str {
        match self {
            Self::Name => "名称",
            Self::Size => "体积",
            Self::InstallDate => "安装日期",
            Self::Publisher => "发布者",
            Self::Risk => "本地风险提示",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PanelOperation {
    InventoryScan,
    Uninstall,
    ResidueScan,
    Quarantine,
    Restore,
}

enum PanelMessage {
    Inventory(Result<SoftwareUninstallAudit, String>),
    Uninstall(Result<ScheduledStandardUninstallSummary, String>),
    Residues(Result<UninstallLeftoverAudit, String>),
    Quarantine(Result<UninstallLeftoverOperationResult, String>),
    Restore(Result<UninstallLeftoverOperationResult, String>),
}

pub struct KuduUninstallerPanel {
    audit: Option<Arc<SoftwareUninstallAudit>>,
    operation: Option<PanelOperation>,
    receiver: Option<mpsc::Receiver<PanelMessage>>,
    cancellation: CancellationToken,
    error: Option<String>,
    message: Option<String>,
    search: String,
    sort: SortField,
    descending: bool,
    inactive_only: bool,
    selected_registry_paths: BTreeSet<String>,
    shown: usize,
    pending_uninstall: Option<SoftwareUninstallEntry>,
    pending_batch: bool,
    dependency_acknowledged: bool,
    uninstall_confirmation: String,
    last_attempts: Vec<SoftwareUninstallEntry>,
    uninstall_result: Option<ScheduledStandardUninstallSummary>,
    residue_application: Option<SoftwareUninstallEntry>,
    residue_audit: Option<Arc<UninstallLeftoverAudit>>,
    residue_shown: usize,
    residue_selected: BTreeSet<String>,
    residue_confirmation: String,
    restore_manifest: String,
    receipt_manifest: Option<String>,
    restored_manifest: Option<String>,
}

impl Default for KuduUninstallerPanel {
    fn default() -> Self {
        Self {
            audit: None,
            operation: None,
            receiver: None,
            cancellation: CancellationToken::default(),
            error: None,
            message: None,
            search: String::new(),
            sort: SortField::Name,
            descending: false,
            inactive_only: false,
            selected_registry_paths: BTreeSet::new(),
            shown: PAGE_SIZE,
            pending_uninstall: None,
            pending_batch: false,
            dependency_acknowledged: false,
            uninstall_confirmation: String::new(),
            last_attempts: Vec::new(),
            uninstall_result: None,
            residue_application: None,
            residue_audit: None,
            residue_shown: PAGE_SIZE,
            residue_selected: BTreeSet::new(),
            residue_confirmation: String::new(),
            restore_manifest: String::new(),
            receipt_manifest: None,
            restored_manifest: None,
        }
    }
}

impl KuduUninstallerPanel {
    pub fn set_search(&mut self, query: String) {
        self.search = query;
        self.shown = PAGE_SIZE;
    }

    pub fn is_busy(&self) -> bool {
        self.operation.is_some()
    }

    pub fn refresh_on_entry(&mut self) {
        self.start_inventory_scan();
    }

    pub fn show(&mut self, ui: &mut egui::Ui, external_busy: bool) {
        self.poll();

        ui.label("列出 Windows 卸载注册表中的应用；标准卸载优先调用软件自身卸载程序。残留处置会先复核并保存还原清单。");
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.operation.is_none() && !external_busy,
                    egui::Button::new("重新扫描"),
                )
                .clicked()
            {
                self.start_inventory_scan();
            }
            let cancellable = matches!(
                self.operation,
                Some(
                    PanelOperation::Uninstall
                        | PanelOperation::ResidueScan
                        | PanelOperation::Quarantine
                )
            );
            if ui
                .add_enabled(cancellable, egui::Button::new("取消当前操作"))
                .clicked()
            {
                self.cancellation.cancel();
            }
        });
        if let Some(error) = &self.error {
            ui.colored_label(crate::material::error(), error);
        }
        if let Some(message) = &self.message {
            ui.colored_label(crate::material::success(), message);
        }
        ui.colored_label(
            egui::Color32::from_rgb(143, 91, 16),
            "Kudu 云端安全评分尚未接入；此处仅显示本地风险规则，不会伪造云端评分。",
        );
        let Some(audit) = self.audit.clone() else {
            if self.operation.is_none() {
                ui.label("扫描 Windows 已安装软件清单后可管理卸载。");
            }
            self.show_residue_workflow(ui, external_busy);
            return;
        };
        let now_ms = now_unix_ms();
        let mut indices = matching_indices(
            &audit,
            &self.search,
            self.sort,
            self.descending,
            self.inactive_only,
            now_ms,
        );
        let has_launch_filter = has_launch_evidence(&audit);
        if !has_launch_filter {
            self.inactive_only = false;
        }
        responsive_layout::field_row(ui, |ui| {
            responsive_layout::field_group(ui, "搜索", 210.0, |ui, width| {
                ui.add(
                    TextEdit::singleline(&mut self.search)
                        .desired_width(width.min(260.0))
                        .hint_text("按软件名称或发布者搜索"),
                );
            });
            responsive_layout::field_group(ui, "排序", 170.0, |ui, width| {
                ui.horizontal(|ui| {
                    ComboBox::from_id_source("kudu_uninstaller_sort")
                        .width((width - 64.0).clamp(80.0, 200.0))
                        .selected_text(self.sort.label())
                        .show_ui(ui, |ui| {
                            for field in [
                                SortField::Name,
                                SortField::Size,
                                SortField::InstallDate,
                                SortField::Publisher,
                                SortField::Risk,
                            ] {
                                ui.selectable_value(&mut self.sort, field, field.label());
                            }
                        });
                    if ui
                        .button(if self.descending { "降序" } else { "升序" })
                        .clicked()
                    {
                        self.descending = !self.descending;
                    }
                });
            });
            responsive_layout::field_group(ui, "启动筛选", 170.0, |ui, _| {
                ui.add_enabled(
                    has_launch_filter,
                    egui::Checkbox::new(&mut self.inactive_only, "90 天以上未启动"),
                );
            });
        });
        ui.label(format!(
            "当前筛选 {} 项 · 卸载器可用软件 {} 项 · 扫描错误 {} 项{}",
            indices.len(),
            matching_indices(&audit, "", self.sort, false, false, now_ms).len(),
            audit.scan_error_count,
            if audit.omitted_count > 0 {
                format!(" · 因扫描上限省略 {} 项", audit.omitted_count)
            } else {
                String::new()
            }
        ));
        if !audit.scan_errors.is_empty() {
            ui.collapsing("扫描错误详情", |ui| {
                for error in &audit.scan_errors {
                    ui.small(error);
                }
            });
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.operation.is_none() && !external_busy,
                    egui::Button::new("批量卸载所选非共享组件"),
                )
                .clicked()
            {
                self.pending_batch = true;
                self.pending_uninstall = None;
                self.dependency_acknowledged = false;
                self.uninstall_confirmation.clear();
            }
            if ui.small_button("清除选择").clicked() {
                self.selected_registry_paths.clear();
            }
            ui.label(format!("已选 {} 项", self.selected_registry_paths.len()));
        });
        let selected_entries = self.selected_entries();
        if self.pending_batch {
            self.show_uninstall_confirmation(ui, &selected_entries, external_busy);
        }

        indices.truncate(self.shown.min(indices.len()));
        egui::ScrollArea::vertical()
            .id_source("kudu_uninstaller_inventory")
            .max_height(460.0)
            .show(ui, |ui| {
                let mut pending = None;
                for index in &indices {
                    let entry = &audit.entries[*index];
                    let shared = is_shared_component(entry);
                    let selected = self.selected_registry_paths.contains(&entry.registry_path);
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            if !shared {
                                let mut checked = selected;
                                if ui
                                    .add_enabled(
                                        self.operation.is_none() && !external_busy,
                                        egui::Checkbox::new(&mut checked, ""),
                                    )
                                    .changed()
                                {
                                    if checked {
                                        self.selected_registry_paths
                                            .insert(entry.registry_path.clone());
                                    } else {
                                        self.selected_registry_paths.remove(&entry.registry_path);
                                    }
                                }
                            } else {
                                ui.label("🔒");
                            }
                            ui.strong(&entry.name);
                            if !entry.version.is_empty() {
                                ui.small(format!("v{}", entry.version));
                            }
                            if let Some(size) = entry.estimated_size_bytes {
                                ui.small(format_size(size));
                            }
                            if ui
                                .add_enabled(
                                    self.operation.is_none() && !external_busy,
                                    egui::Button::new("标准卸载"),
                                )
                                .clicked()
                            {
                                pending = Some(entry.clone());
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.small(format!("发布者：{}", empty_as_unknown(&entry.publisher)));
                            ui.small(format!(
                                "安装日期：{}",
                                format_install_date(&entry.install_date)
                            ));
                            ui.small(format!("类别：{}", entry.category));
                            ui.small(format!(
                                "最近启动：{}",
                                format_last_used(entry.last_used_ms, now_ms)
                            ));
                        });
                        if shared {
                            ui.colored_label(
                                egui::Color32::from_rgb(143, 91, 16),
                                "疑似共享运行库或驱动；禁止批量卸载，单项操作需要额外确认。",
                            );
                        }
                        if entry.risk_kind != UninstallRiskKind::None {
                            ui.colored_label(
                                crate::material::error(),
                                format!("本地风险提示：{}", entry.risk_reason),
                            );
                        }
                    });
                }
                if let Some(entry) = pending {
                    self.pending_uninstall = Some(entry);
                    self.pending_batch = false;
                    self.dependency_acknowledged = false;
                    self.uninstall_confirmation.clear();
                }
            });
        if self.shown
            < matching_indices(
                &audit,
                &self.search,
                self.sort,
                self.descending,
                self.inactive_only,
                now_ms,
            )
            .len()
            && ui.button("继续显示更多软件").clicked()
        {
            self.shown = self.shown.saturating_add(PAGE_SIZE);
        }
        if let Some(entry) = self.pending_uninstall.clone() {
            self.show_uninstall_confirmation(ui, std::slice::from_ref(&entry), external_busy);
        }
        self.show_uninstall_result(ui);
        self.show_residue_workflow(ui, external_busy);
    }

    fn show_uninstall_confirmation(
        &mut self,
        ui: &mut egui::Ui,
        entries: &[SoftwareUninstallEntry],
        external_busy: bool,
    ) {
        if entries.is_empty() {
            if self.pending_batch {
                ui.colored_label(
                    crate::material::error(),
                    "请选择至少一个非共享组件。",
                );
                if ui.small_button("关闭确认").clicked() {
                    self.pending_batch = false;
                }
            }
            return;
        }
        let has_shared = entries.iter().any(is_shared_component);
        let has_risk = entries
            .iter()
            .any(|entry| entry.risk_kind != UninstallRiskKind::None);
        ui.group(|ui| {
            ui.strong(if self.pending_batch {
                format!("确认批量卸载 {} 项", entries.len())
            } else {
                format!("确认卸载：{}", entries[0].name)
            });
            ui.colored_label(
                egui::Color32::from_rgb(143, 91, 16),
                "标准卸载会启动所选软件登记的卸载程序；卸载程序可能修改系统或删除用户数据。",
            );
            if self.pending_batch {
                ui.collapsing("查看批量项目", |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(140.0)
                        .show(ui, |ui| {
                            for entry in entries {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(&entry.name);
                                    if entry.risk_kind != UninstallRiskKind::None {
                                        ui.colored_label(
                                            crate::material::error(),
                                            &entry.risk_reason,
                                        );
                                    }
                                });
                            }
                        });
                });
            }
            if has_shared {
                ui.checkbox(
                    &mut self.dependency_acknowledged,
                    "我理解该软件可能被其他应用共享使用，仍要单独卸载",
                );
            }
            if has_risk {
                ui.label(format!("高风险项目需输入：{RISKY_UNINSTALL_CONFIRMATION}"));
                ui.add(
                    TextEdit::singleline(&mut self.uninstall_confirmation)
                        .desired_width(280.0)
                        .hint_text(RISKY_UNINSTALL_CONFIRMATION),
                );
            }
            ui.horizontal(|ui| {
                let authorized = (!has_shared || self.dependency_acknowledged)
                    && (!has_risk
                        || self.uninstall_confirmation.trim() == RISKY_UNINSTALL_CONFIRMATION)
                    && !external_busy
                    && self.operation.is_none();
                if ui
                    .add_enabled(authorized, egui::Button::new("运行标准卸载"))
                    .clicked()
                {
                    let selected = entries.to_vec();
                    let confirmation = if has_risk {
                        RISKY_UNINSTALL_CONFIRMATION.to_owned()
                    } else {
                        String::new()
                    };
                    self.pending_uninstall = None;
                    self.pending_batch = false;
                    self.start_uninstall(selected, confirmation);
                }
                if ui.button("取消").clicked() {
                    self.pending_uninstall = None;
                    self.pending_batch = false;
                    self.dependency_acknowledged = false;
                    self.uninstall_confirmation.clear();
                }
            });
        });
    }

    fn show_uninstall_result(&mut self, ui: &mut egui::Ui) {
        if let Some(result) = &self.uninstall_result {
            ui.collapsing("最近一次标准卸载结果", |ui| {
                ui.label(format!(
                    "成功 {} · 失败 {} · 跳过 {} · 残留待检查 {}{}",
                    result.succeeded,
                    result.failed,
                    result.skipped,
                    result.leftover_scan_entries.len(),
                    if result.cancelled {
                        " · 已取消"
                    } else {
                        ""
                    }
                ));
                for detail in &result.details {
                    ui.small(detail);
                }
            });
        }
    }

    fn show_residue_workflow(&mut self, ui: &mut egui::Ui, external_busy: bool) {
        if !self.last_attempts.is_empty() {
            ui.separator();
            ui.strong("卸载后残留检查");
            ui.label("这些软件已运行过标准卸载；扫描结果仅提供候选。处置会把确认的文件、注册表项、任务或服务移入可还原隔离区。");
            let mut scan = None;
            for application in &self.last_attempts {
                ui.horizontal(|ui| {
                    ui.label(&application.name);
                    if ui
                        .add_enabled(
                            self.operation.is_none() && !external_busy,
                            egui::Button::new("扫描残留"),
                        )
                        .clicked()
                    {
                        scan = Some(application.clone());
                    }
                });
            }
            if let Some(application) = scan {
                self.start_residue_scan(application);
            }
        }

        if let Some(audit) = self.residue_audit.clone() {
            ui.separator();
            ui.strong(format!("{} 的残留候选", audit.app_name));
            ui.label(format!(
                "候选 {} 项 · 扫描错误 {} 项。关键词推断和高风险候选需要输入确认短语。",
                audit.candidates.len(),
                audit.scan_error_count
            ));
            if !audit.scan_errors.is_empty() {
                ui.collapsing("残留扫描错误", |ui| {
                    for error in &audit.scan_errors {
                        ui.small(error);
                    }
                });
            }
            ui.horizontal(|ui| {
                if ui.small_button("选择当前页默认候选").clicked() {
                    for candidate in audit
                        .candidates
                        .iter()
                        .take(self.residue_shown.min(audit.candidates.len()))
                        .filter(|candidate| {
                            candidate.default_selected
                                && candidate.risk != UninstallLeftoverRisk::Blocked
                        })
                    {
                        self.residue_selected.insert(leftover_key(candidate));
                    }
                }
                if ui.small_button("清除残留选择").clicked() {
                    self.residue_selected.clear();
                }
            });
            let indices = (0..self.residue_shown.min(audit.candidates.len())).collect::<Vec<_>>();
            egui::ScrollArea::vertical()
                .id_source("kudu_uninstaller_residues")
                .max_height(300.0)
                .show(ui, |ui| {
                    for index in &indices {
                        let candidate = &audit.candidates[*index];
                        let key = leftover_key(candidate);
                        let mut selected = self.residue_selected.contains(&key);
                        ui.horizontal(|ui| {
                            ui.add_enabled(
                                candidate.risk != UninstallLeftoverRisk::Blocked
                                    && self.operation.is_none()
                                    && !external_busy,
                                egui::Checkbox::new(&mut selected, ""),
                            );
                            if selected {
                                self.residue_selected.insert(key.clone());
                            } else {
                                self.residue_selected.remove(&key);
                            }
                            ui.strong(&candidate.name);
                            ui.label(candidate.kind.as_str());
                            ui.label(candidate.risk.as_str());
                        });
                        ui.monospace(&candidate.target);
                        if !candidate.protection_reason.is_empty() {
                            ui.small(&candidate.protection_reason);
                        }
                    }
                });
            if self.residue_shown < audit.candidates.len()
                && ui
                    .button(format!(
                        "继续显示更多残留（当前 {}/{}）",
                        self.residue_shown.min(audit.candidates.len()),
                        audit.candidates.len()
                    ))
                    .clicked()
            {
                self.residue_shown = self.residue_shown.saturating_add(PAGE_SIZE);
            }
            ui.horizontal(|ui| {
                ui.label(format!("已选 {} 项", self.residue_selected.len()));
                ui.add(
                    TextEdit::singleline(&mut self.residue_confirmation)
                        .desired_width(280.0)
                        .hint_text(UNINSTALL_LEFTOVER_RISK_CONFIRMATION),
                );
                let selected_has_risk = audit.candidates.iter().any(|candidate| {
                    self.residue_selected.contains(&leftover_key(candidate))
                        && candidate.risk == UninstallLeftoverRisk::High
                });
                let may_run = !self.residue_selected.is_empty()
                    && (!selected_has_risk
                        || self.residue_confirmation.trim()
                            == UNINSTALL_LEFTOVER_RISK_CONFIRMATION)
                    && self.operation.is_none()
                    && !external_busy;
                if ui
                    .add_enabled(may_run, egui::Button::new("可恢复隔离所选残留"))
                    .clicked()
                {
                    let selected = audit
                        .candidates
                        .iter()
                        .filter(|candidate| {
                            self.residue_selected.contains(&leftover_key(candidate))
                        })
                        .cloned()
                        .collect::<Vec<_>>();
                    let Some(application) = self.residue_application.clone() else {
                        self.error = Some("卸载软件上下文已丢失，请重新扫描残留。".to_owned());
                        return;
                    };
                    let confirmation = if selected_has_risk {
                        UNINSTALL_LEFTOVER_RISK_CONFIRMATION.to_owned()
                    } else {
                        String::new()
                    };
                    self.start_quarantine(
                        application,
                        audit.as_ref().clone(),
                        selected,
                        confirmation,
                    );
                }
            });
        }

        if let Some(manifest) = self.receipt_manifest.clone() {
            ui.horizontal(|ui| {
                ui.label("隔离还原清单：");
                ui.monospace(&manifest);
                if ui
                    .add_enabled(
                        self.operation.is_none() && !external_busy,
                        egui::Button::new("还原本次隔离"),
                    )
                    .clicked()
                {
                    self.start_restore(manifest.clone());
                }
            });
        }
        ui.horizontal(|ui| {
            ui.label("还原其他清单：");
            ui.add(
                TextEdit::singleline(&mut self.restore_manifest)
                    .desired_width(420.0)
                    .hint_text("粘贴隔离清单完整路径"),
            );
            if ui
                .add_enabled(
                    !self.restore_manifest.trim().is_empty()
                        && self.operation.is_none()
                        && !external_busy,
                    egui::Button::new("还原"),
                )
                .clicked()
            {
                let path = self.restore_manifest.trim().to_owned();
                self.start_restore(path);
            }
        });
        if let Some(path) = &self.restored_manifest {
            ui.colored_label(
                crate::material::success(),
                format!("已处理还原清单：{path}"),
            );
        }
    }

    fn selected_entries(&self) -> Vec<SoftwareUninstallEntry> {
        let Some(audit) = &self.audit else {
            return Vec::new();
        };
        audit
            .entries
            .iter()
            .filter(|entry| self.selected_registry_paths.contains(&entry.registry_path))
            .cloned()
            .collect()
    }

    pub fn poll(&mut self) {
        let received = self.receiver.as_ref().map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(message)) => {
                self.receiver = None;
                self.operation = None;
                self.handle_message(message);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.receiver = None;
                self.operation = None;
                self.error = Some("后台卸载任务意外退出。".to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
    }

    fn handle_message(&mut self, message: PanelMessage) {
        match message {
            PanelMessage::Inventory(Ok(audit)) => {
                self.selected_registry_paths.clear();
                self.audit = Some(Arc::new(audit));
                self.error = None;
                self.message = Some("软件清单扫描完成。".to_owned());
            }
            PanelMessage::Inventory(Err(error))
            | PanelMessage::Residues(Err(error))
            | PanelMessage::Quarantine(Err(error))
            | PanelMessage::Restore(Err(error))
            | PanelMessage::Uninstall(Err(error)) => {
                self.error = Some(error);
            }
            PanelMessage::Uninstall(Ok(result)) => {
                self.last_attempts = result.leftover_scan_entries.clone();
                self.uninstall_result = Some(result.clone());
                self.message = Some(format!(
                    "标准卸载已结束：成功 {}，失败 {}，跳过 {}。",
                    result.succeeded, result.failed, result.skipped
                ));
                self.audit = None;
                self.start_inventory_scan();
            }
            PanelMessage::Residues(Ok(audit)) => {
                self.residue_shown = PAGE_SIZE;
                self.residue_selected = audit
                    .candidates
                    .iter()
                    .take(PAGE_SIZE)
                    .filter(|candidate| {
                        candidate.default_selected
                            && candidate.risk != UninstallLeftoverRisk::Blocked
                    })
                    .map(leftover_key)
                    .collect();
                self.residue_audit = Some(Arc::new(audit));
                self.error = None;
                self.message = Some("残留扫描完成；未执行任何处置。".to_owned());
            }
            PanelMessage::Quarantine(Ok(result)) => {
                self.receipt_manifest = Some(result.manifest_path.clone());
                self.residue_audit = None;
                self.residue_selected.clear();
                self.residue_confirmation.clear();
                self.message = Some(format!(
                    "已处理 {} 项；还原清单：{}",
                    result.items.len(),
                    result.manifest_path
                ));
            }
            PanelMessage::Restore(Ok(result)) => {
                self.restored_manifest = Some(result.manifest_path.clone());
                self.message = Some(format!("还原操作完成，处理 {} 项。", result.items.len()));
            }
        }
    }

    fn start_inventory_scan(&mut self) {
        if self.operation.is_some() {
            return;
        }
        self.begin_operation(PanelOperation::InventoryScan);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = scan_kudu_uninstaller_inventory().map_err(|error| error.to_string());
            let _ = sender.send(PanelMessage::Inventory(result));
        });
        self.receiver = Some(receiver);
    }

    fn start_uninstall(&mut self, entries: Vec<SoftwareUninstallEntry>, confirmation: String) {
        if entries.is_empty() || self.operation.is_some() {
            return;
        }
        self.uninstall_result = None;
        self.begin_operation(PanelOperation::Uninstall);
        let cancellation = self.cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = WindowsScheduledStandardUninstaller
                .run_interactive(&entries, false, 600, &confirmation, &cancellation)
                .map_err(|error| error.to_string());
            let _ = sender.send(PanelMessage::Uninstall(result));
        });
        self.receiver = Some(receiver);
    }

    fn start_residue_scan(&mut self, application: SoftwareUninstallEntry) {
        if self.operation.is_some() {
            return;
        }
        self.residue_application = Some(application.clone());
        self.residue_audit = None;
        self.residue_shown = PAGE_SIZE;
        self.begin_operation(PanelOperation::ResidueScan);
        let cancellation = self.cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = scan_ccleaner_uninstall_leftovers(&application, &cancellation)
                .map_err(|error| error.to_string());
            let _ = sender.send(PanelMessage::Residues(result));
        });
        self.receiver = Some(receiver);
    }

    fn start_quarantine(
        &mut self,
        application: SoftwareUninstallEntry,
        audit: UninstallLeftoverAudit,
        selected: Vec<UninstallLeftoverCandidate>,
        confirmation: String,
    ) {
        if self.operation.is_some() {
            return;
        }
        self.begin_operation(PanelOperation::Quarantine);
        let cancellation = self.cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = quarantine_ccleaner_uninstall_leftovers(
                &application,
                &audit,
                &selected,
                &confirmation,
                &cancellation,
            )
            .map_err(|error| error.to_string());
            let _ = sender.send(PanelMessage::Quarantine(result));
        });
        self.receiver = Some(receiver);
    }

    fn start_restore(&mut self, manifest_path: String) {
        if self.operation.is_some() {
            return;
        }
        self.begin_operation(PanelOperation::Restore);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = restore_ccleaner_uninstall_leftovers(&manifest_path)
                .map_err(|error| error.to_string());
            let _ = sender.send(PanelMessage::Restore(result));
        });
        self.receiver = Some(receiver);
    }

    fn begin_operation(&mut self, operation: PanelOperation) {
        self.operation = Some(operation);
        self.cancellation = CancellationToken::default();
        self.error = None;
        self.message = None;
    }
}

fn matching_indices(
    audit: &SoftwareUninstallAudit,
    query: &str,
    sort: SortField,
    descending: bool,
    inactive_only: bool,
    now_ms: u64,
) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    let mut seen = BTreeSet::new();
    let mut indices = audit
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| {
            !entry.system_component
                && !entry.uninstall_command.trim().is_empty()
                && (query.is_empty()
                    || entry.name.to_lowercase().contains(&query)
                    || entry.publisher.to_lowercase().contains(&query))
                && (!inactive_only || has_no_recent_launch(entry, now_ms))
                && seen.insert((entry.name.to_lowercase(), entry.publisher.to_lowercase()))
        })
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    indices.sort_by(|left, right| {
        let left = &audit.entries[*left];
        let right = &audit.entries[*right];
        let order = match sort {
            SortField::Name => left.name.to_lowercase().cmp(&right.name.to_lowercase()),
            SortField::Size => left.estimated_size_bytes.cmp(&right.estimated_size_bytes),
            SortField::InstallDate => left.install_date.cmp(&right.install_date),
            SortField::Publisher => left
                .publisher
                .to_lowercase()
                .cmp(&right.publisher.to_lowercase()),
            SortField::Risk => risk_order(left.risk_kind).cmp(&risk_order(right.risk_kind)),
        };
        if descending {
            order.reverse()
        } else {
            order
        }
    });
    indices
}

fn has_launch_evidence(audit: &SoftwareUninstallAudit) -> bool {
    audit.entries.iter().any(|entry| {
        !entry.system_component
            && !entry.uninstall_command.trim().is_empty()
            && entry
                .last_used_ms
                .is_some_and(|timestamp_ms| timestamp_ms > 0)
    })
}

fn risk_order(risk: UninstallRiskKind) -> u8 {
    match risk {
        UninstallRiskKind::None => 0,
        UninstallRiskKind::Impact => 1,
        UninstallRiskKind::System => 2,
        UninstallRiskKind::Critical => 3,
    }
}

fn leftover_key(candidate: &UninstallLeftoverCandidate) -> String {
    format!(
        "{:?}:{}:{}",
        candidate.kind, candidate.target, candidate.secondary_target
    )
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(u128::from(u64::MAX)) as u64)
        .unwrap_or(0)
}

fn format_install_date(raw: &str) -> String {
    if raw.len() == 8 && raw.bytes().all(|byte| byte.is_ascii_digit()) {
        format!("{}-{}-{}", &raw[..4], &raw[4..6], &raw[6..])
    } else {
        empty_as_unknown(raw).to_owned()
    }
}

fn format_last_used(timestamp_ms: Option<u64>, now_ms: u64) -> String {
    match timestamp_ms {
        None => "未知（Prefetch 不可用）".to_owned(),
        Some(0) => "未找到启动记录".to_owned(),
        Some(timestamp_ms) => {
            let days = now_ms.saturating_sub(timestamp_ms) / (24 * 60 * 60 * 1_000);
            match days {
                0 => "今天".to_owned(),
                1 => "昨天".to_owned(),
                days if days < 30 => format!("{days} 天前"),
                days if days < 365 => format!("{} 个月前", days / 30),
                days => format!("{} 年前", days / 365),
            }
        }
    }
}

fn format_size(bytes: u64) -> String {
    if bytes >= 1_073_741_824 {
        format!("{:.1} GiB", bytes as f64 / 1_073_741_824.0)
    } else if bytes >= 1_048_576 {
        format!("{:.1} MiB", bytes as f64 / 1_048_576.0)
    } else {
        format!("{:.1} KiB", bytes as f64 / 1_024.0)
    }
}

fn empty_as_unknown(value: &str) -> &str {
    if value.trim().is_empty() {
        "未知"
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::{format_install_date, has_launch_evidence, matching_indices, SortField};
    use app_core::c_cleaner_uninstall::{
        SoftwareUninstallAudit, SoftwareUninstallEntry, UninstallRiskKind,
    };

    fn entry(
        name: &str,
        publisher: &str,
        size: Option<u64>,
        install_date: &str,
    ) -> SoftwareUninstallEntry {
        SoftwareUninstallEntry {
            name: name.to_owned(),
            version: String::new(),
            install_date: install_date.to_owned(),
            publisher: publisher.to_owned(),
            estimated_size_bytes: size,
            system_component: false,
            windows_installer: false,
            direct_install_location: String::new(),
            install_location: String::new(),
            uninstall_command: "uninstaller.exe".to_owned(),
            quiet_uninstall_command: String::new(),
            icon_path: String::new(),
            registry_path: name.to_owned(),
            last_used_ms: Some(0),
            category: String::new(),
            risk_kind: UninstallRiskKind::None,
            risk_reason: String::new(),
        }
    }

    #[test]
    fn inventory_search_matches_name_and_publisher_and_sorts_by_size() {
        let audit = SoftwareUninstallAudit {
            entries: vec![
                entry("Photo Editor", "Northwind", Some(30), "20260101"),
                entry("Browser", "Photo Labs", Some(10), "20250101"),
            ],
            ..Default::default()
        };
        assert_eq!(
            matching_indices(&audit, "photo", SortField::Size, false, false, 10),
            vec![1, 0]
        );
    }

    #[test]
    fn inactive_filter_does_not_treat_missing_prefetch_as_unused() {
        let mut known = entry("Old App", "Publisher", None, "");
        known.last_used_ms = Some(1);
        let audit = SoftwareUninstallAudit {
            entries: vec![known, entry("Unknown App", "Publisher", None, "")],
            ..Default::default()
        };
        assert_eq!(
            matching_indices(&audit, "", SortField::Name, false, true, 100_000_000_000),
            vec![0]
        );
    }

    #[test]
    fn inventory_hides_system_components_and_entries_without_standard_uninstallers() {
        let mut system = entry("Windows Component", "Microsoft", Some(10), "20260101");
        system.system_component = true;
        let mut no_uninstaller = entry("Portable App", "Vendor", Some(20), "20260101");
        no_uninstaller.uninstall_command.clear();
        let audit = SoftwareUninstallAudit {
            entries: vec![
                system,
                no_uninstaller,
                entry("Normal App", "Vendor", Some(30), "20260101"),
            ],
            ..Default::default()
        };
        assert_eq!(
            matching_indices(&audit, "", SortField::Name, false, false, 10),
            vec![2]
        );
    }

    #[test]
    fn recent_launch_filter_requires_evidence_for_a_visible_uninstaller_entry() {
        let mut system = entry("System App", "Microsoft", None, "");
        system.system_component = true;
        system.last_used_ms = Some(1);
        let mut portable = entry("Portable App", "Vendor", None, "");
        portable.uninstall_command.clear();
        portable.last_used_ms = Some(1);
        let audit = SoftwareUninstallAudit {
            entries: vec![system, portable],
            ..Default::default()
        };
        assert!(!has_launch_evidence(&audit));
    }

    #[test]
    fn install_date_format_rejects_malformed_input() {
        assert_eq!(format_install_date("20261023"), "2026-10-23");
        assert_eq!(format_install_date("bad"), "bad");
    }
}
