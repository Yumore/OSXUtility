use crate::activity_task_handle::ActivityTaskHandle;
use crate::activity_task_reporter::ActivityTaskReporter;
use crate::UnifiedApp;
use app_core::c_cleaner_leftovers::{
    UninstallLeftoverAudit, UninstallLeftoverCandidate, UninstallLeftoverKind,
    UninstallLeftoverOperationResult, UninstallLeftoverRisk, UNINSTALL_LEFTOVER_RISK_CONFIRMATION,
};
use app_core::c_cleaner_uninstall::{
    has_no_recent_launch, is_shared_component, SoftwareUninstallAudit, SoftwareUninstallEntry,
    UninstallRiskKind, RISKY_UNINSTALL_CONFIRMATION,
};
use app_core::cancellation::CancellationToken;
use app_core::status::OperationStatus;
use app_platform_windows::{
    quarantine_ccleaner_uninstall_leftovers, restore_ccleaner_uninstall_leftovers,
    run_ccleaner_force_uninstall_review, scan_ccleaner_uninstall_leftovers,
    scan_kudu_uninstaller_inventory, ScheduledStandardUninstallSummary,
    WindowsScheduledStandardUninstaller,
};
#[path = "windows_uninstaller/panel_activity.rs"]
mod panel_activity;
#[path = "windows_uninstaller/panel_message.rs"]
mod panel_message;
#[path = "windows_uninstaller/panel_operation.rs"]
mod panel_operation;
#[path = "windows_uninstaller/sort_field.rs"]
mod sort_field;
use eframe::egui::{self, ComboBox, TextEdit};
use panel_message::PanelMessage;
use panel_operation::PanelOperation;
use sort_field::SortField;
use std::collections::BTreeSet;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

const PAGE_SIZE: usize = 100;

pub struct KuduUninstallerPanel {
    activity_tasks: ActivityTaskHandle,
    activity: Option<ActivityTaskReporter>,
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
    pending_force_uninstall: Option<SoftwareUninstallEntry>,
    pending_batch: bool,
    dependency_acknowledged: bool,
    uninstall_confirmation: String,
    force_uninstall_confirmation: String,
    prefer_silent: bool,
    timeout_minutes: u32,
    last_attempts: Vec<SoftwareUninstallEntry>,
    uninstall_result: Option<ScheduledStandardUninstallSummary>,
    residue_application: Option<SoftwareUninstallEntry>,
    residue_audit: Option<Arc<UninstallLeftoverAudit>>,
    residue_shown: usize,
    residue_selected: BTreeSet<String>,
    residue_confirmation: String,
    residue_scan_error: Option<String>,
    restore_manifest: String,
    receipt_manifest: Option<String>,
    restored_manifest: Option<String>,
    operation_target: Option<String>,
    completion_history: Option<(String, String, String)>,
}

impl KuduUninstallerPanel {
    pub fn new(activity_tasks: ActivityTaskHandle) -> Self {
        Self {
            activity_tasks,
            activity: None,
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
            pending_force_uninstall: None,
            pending_batch: false,
            dependency_acknowledged: false,
            uninstall_confirmation: String::new(),
            force_uninstall_confirmation: String::new(),
            prefer_silent: false,
            timeout_minutes: 20,
            last_attempts: Vec::new(),
            uninstall_result: None,
            residue_application: None,
            residue_audit: None,
            residue_shown: PAGE_SIZE,
            residue_selected: BTreeSet::new(),
            residue_confirmation: String::new(),
            residue_scan_error: None,
            restore_manifest: String::new(),
            receipt_manifest: None,
            restored_manifest: None,
            operation_target: None,
            completion_history: None,
        }
    }
    pub fn set_search(&mut self, query: String) {
        self.search = query;
        self.shown = PAGE_SIZE;
    }

    pub fn is_busy(&self) -> bool {
        self.operation.is_some()
    }

    pub fn take_completion_history(&mut self) -> Option<(String, String, String)> {
        self.completion_history.take()
    }

    pub fn refresh_on_entry(&mut self, external_busy: bool, language: crate::language::Language) {
        if !external_busy {
            self.start_inventory_scan(language);
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        external_busy: bool,
        language: crate::language::Language,
    ) {
        let text = |key| crate::language::text(language, key);
        self.poll(language);

        ui.label(text("windows_uninstaller_intro"));
        self.timeout_minutes = self.timeout_minutes.clamp(1, 240);
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(
                &mut self.prefer_silent,
                text("windows_uninstaller_prefer_silent"),
            );
            ui.label(text("windows_uninstaller_timeout_minutes"));
            ui.add(egui::DragValue::new(&mut self.timeout_minutes).range(1..=240));
        });
        ui.small(text("windows_uninstaller_silent_preference_note"));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.operation.is_none() && !external_busy,
                    egui::Button::new(text("windows_uninstaller_rescan")),
                )
                .clicked()
            {
                self.start_inventory_scan(language);
            }
            let cancellable = self.operation.is_some_and(PanelOperation::is_cancellable);
            if ui
                .add_enabled(
                    cancellable,
                    egui::Button::new(text("windows_uninstaller_cancel_operation")),
                )
                .clicked()
            {
                self.cancellation.cancel();
            }
        });
        if let Some(operation) = self.operation {
            let status = match operation {
                PanelOperation::InventoryScan => text("windows_uninstaller_status_scan"),
                PanelOperation::Uninstall => text("windows_uninstaller_status_uninstall"),
                PanelOperation::ForceUninstall => {
                    text("windows_uninstaller_status_force_uninstall")
                }
                PanelOperation::ResidueScan => text("windows_uninstaller_status_residue_scan"),
                PanelOperation::Quarantine => text("windows_uninstaller_status_quarantine"),
                PanelOperation::Restore => text("windows_uninstaller_status_restore"),
            };
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(status);
            });
        }
        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(message) = &self.message {
            ui.colored_label(app_material::success(), message);
        }
        ui.colored_label(
            egui::Color32::from_rgb(143, 91, 16),
            text("windows_uninstaller_local_risk_only"),
        );
        let Some(audit) = self.audit.clone() else {
            if self.operation.is_none() {
                ui.label(text("windows_uninstaller_scan_first"));
            }
            self.show_residue_workflow(ui, external_busy, language);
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
        ui.horizontal_wrapped(|ui| {
            ui.label(text("windows_uninstaller_search"));
            ui.add(
                TextEdit::singleline(&mut self.search)
                    .desired_width(240.0)
                    .hint_text(text("windows_uninstaller_search_hint")),
            );
            ui.separator();
            ui.label(text("windows_uninstaller_sort"));
            ComboBox::from_id_salt("kudu_uninstaller_sort")
                .width(140.0)
                .selected_text(self.sort.label(language))
                .show_ui(ui, |ui| {
                    for field in [
                        SortField::Name,
                        SortField::Size,
                        SortField::InstallDate,
                        SortField::Publisher,
                        SortField::Risk,
                    ] {
                        ui.selectable_value(&mut self.sort, field, field.label(language));
                    }
                });
            if ui
                .button(if self.descending {
                    text("windows_uninstaller_descending")
                } else {
                    text("windows_uninstaller_ascending")
                })
                .clicked()
            {
                self.descending = !self.descending;
            }
            ui.add_enabled(
                has_launch_filter,
                egui::Checkbox::new(
                    &mut self.inactive_only,
                    text("windows_uninstaller_inactive_90_days"),
                ),
            );
        });
        let omitted = if audit.omitted_count > 0 {
            text("windows_uninstaller_omitted_suffix")
                .replace("{count}", &audit.omitted_count.to_string())
        } else {
            String::new()
        };
        ui.label(
            text("windows_uninstaller_inventory_summary")
                .replace("{filtered}", &indices.len().to_string())
                .replace(
                    "{available}",
                    &matching_indices(&audit, "", self.sort, false, false, now_ms)
                        .len()
                        .to_string(),
                )
                .replace("{errors}", &audit.scan_error_count.to_string())
                .replace("{omitted}", &omitted),
        );
        if !audit.scan_errors.is_empty() {
            ui.collapsing(text("windows_uninstaller_scan_errors"), |ui| {
                for error in &audit.scan_errors {
                    ui.small(error);
                }
            });
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.operation.is_none() && !external_busy,
                    egui::Button::new(text("windows_uninstaller_batch_uninstall_selected")),
                )
                .clicked()
            {
                self.pending_batch = true;
                self.pending_uninstall = None;
                self.pending_force_uninstall = None;
                self.dependency_acknowledged = false;
                self.uninstall_confirmation.clear();
            }
            if ui
                .small_button(text("windows_uninstaller_clear_selection"))
                .clicked()
            {
                self.selected_registry_paths.clear();
            }
            ui.label(
                text("windows_uninstaller_selected_count")
                    .replace("{count}", &self.selected_registry_paths.len().to_string()),
            );
        });
        let selected_entries = self.selected_entries();
        if self.pending_batch {
            self.show_uninstall_confirmation(ui, &selected_entries, external_busy, language);
        }

        indices.truncate(self.shown.min(indices.len()));
        egui::ScrollArea::vertical()
            .id_salt("kudu_uninstaller_inventory")
            .max_height(460.0)
            .show(ui, |ui| {
                let mut pending = None;
                let mut pending_force = None;
                for index in &indices {
                    let entry = &audit.entries[*index];
                    let shared = is_shared_component(entry);
                    let selected = self.selected_registry_paths.contains(&entry.registry_path);
                    ui.group(|ui| {
                        ui.horizontal_wrapped(|ui| {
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
                                    egui::Button::new(text(
                                        "windows_uninstaller_standard_uninstall",
                                    )),
                                )
                                .clicked()
                            {
                                pending = Some(entry.clone());
                            }
                            let critical = entry.risk_kind == UninstallRiskKind::Critical;
                            let force_button = ui.add_enabled(
                                self.operation.is_none() && !external_busy && !critical,
                                egui::Button::new(text(
                                    "windows_uninstaller_force_uninstall_and_scan",
                                )),
                            );
                            if force_button.clicked() {
                                pending_force = Some(entry.clone());
                            }
                            if critical {
                                force_button.on_disabled_hover_text(text(
                                    "windows_uninstaller_force_critical_blocked",
                                ));
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.small(text("windows_uninstaller_publisher").replace(
                                "{publisher}",
                                empty_as_unknown(&entry.publisher, language),
                            ));
                            ui.small(text("windows_uninstaller_install_date").replace(
                                "{date}",
                                &format_install_date(&entry.install_date, language),
                            ));
                            ui.small(
                                text("windows_uninstaller_category")
                                    .replace("{category}", &entry.category),
                            );
                            ui.small(text("windows_uninstaller_last_launch").replace(
                                "{date}",
                                &format_last_used(entry.last_used_ms, now_ms, language),
                            ));
                        });
                        if shared {
                            ui.colored_label(
                                egui::Color32::from_rgb(143, 91, 16),
                                text("windows_uninstaller_shared_component_warning"),
                            );
                        }
                        if entry.risk_kind != UninstallRiskKind::None {
                            ui.colored_label(
                                app_material::error(),
                                text("windows_uninstaller_local_risk_reason")
                                    .replace("{reason}", &entry.risk_reason),
                            );
                        }
                    });
                }
                if let Some(entry) = pending {
                    self.pending_uninstall = Some(entry);
                    self.pending_force_uninstall = None;
                    self.pending_batch = false;
                    self.dependency_acknowledged = false;
                    self.uninstall_confirmation.clear();
                }
                if let Some(entry) = pending_force {
                    self.pending_force_uninstall = Some(entry);
                    self.pending_uninstall = None;
                    self.pending_batch = false;
                    self.force_uninstall_confirmation.clear();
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
            && ui
                .button(text("windows_uninstaller_show_more_apps"))
                .clicked()
        {
            self.shown = self.shown.saturating_add(PAGE_SIZE);
        }
        if let Some(entry) = self.pending_uninstall.clone() {
            self.show_uninstall_confirmation(
                ui,
                std::slice::from_ref(&entry),
                external_busy,
                language,
            );
        }
        if let Some(entry) = self.pending_force_uninstall.clone() {
            self.show_force_uninstall_confirmation(&entry, ui, external_busy, language);
        }
        self.show_uninstall_result(ui, language);
        self.show_residue_workflow(ui, external_busy, language);
    }

    fn show_uninstall_confirmation(
        &mut self,
        ui: &mut egui::Ui,
        entries: &[SoftwareUninstallEntry],
        external_busy: bool,
        language: crate::language::Language,
    ) {
        let text = |key| crate::language::text(language, key);
        if entries.is_empty() {
            if self.pending_batch {
                ui.colored_label(
                    app_material::error(),
                    text("windows_uninstaller_select_non_shared_error"),
                );
                if ui
                    .small_button(text("windows_uninstaller_close_confirmation"))
                    .clicked()
                {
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
                text("windows_uninstaller_confirm_batch_title")
                    .replace("{count}", &entries.len().to_string())
            } else {
                text("windows_uninstaller_confirm_single_title").replace("{name}", &entries[0].name)
            });
            ui.colored_label(
                egui::Color32::from_rgb(143, 91, 16),
                text("windows_uninstaller_confirmation_warning"),
            );
            if self.pending_batch {
                ui.collapsing(text("windows_uninstaller_view_batch_items"), |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(140.0)
                        .show(ui, |ui| {
                            for entry in entries {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(&entry.name);
                                    if entry.risk_kind != UninstallRiskKind::None {
                                        ui.colored_label(app_material::error(), &entry.risk_reason);
                                    }
                                });
                            }
                        });
                });
            }
            if has_shared {
                ui.checkbox(
                    &mut self.dependency_acknowledged,
                    text("windows_uninstaller_shared_component_ack"),
                );
            }
            if has_risk {
                ui.label(
                    text("windows_uninstaller_risk_confirmation_prompt")
                        .replace("{token}", RISKY_UNINSTALL_CONFIRMATION),
                );
                ui.add(
                    TextEdit::singleline(&mut self.uninstall_confirmation)
                        .desired_width(280.0)
                        .hint_text(
                            text("windows_uninstaller_risk_confirmation_hint")
                                .replace("{token}", RISKY_UNINSTALL_CONFIRMATION),
                        ),
                );
            }
            ui.horizontal(|ui| {
                let authorized = (!has_shared || self.dependency_acknowledged)
                    && (!has_risk
                        || self.uninstall_confirmation.trim() == RISKY_UNINSTALL_CONFIRMATION)
                    && !external_busy
                    && self.operation.is_none();
                if ui
                    .add_enabled(
                        authorized,
                        egui::Button::new(text("windows_uninstaller_run_standard_uninstall")),
                    )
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
                    self.start_uninstall(selected, confirmation, language);
                }
                if ui.button(text("cancel")).clicked() {
                    self.pending_uninstall = None;
                    self.pending_batch = false;
                    self.dependency_acknowledged = false;
                    self.uninstall_confirmation.clear();
                }
            });
        });
    }

    fn show_force_uninstall_confirmation(
        &mut self,
        application: &SoftwareUninstallEntry,
        ui: &mut egui::Ui,
        external_busy: bool,
        language: crate::language::Language,
    ) {
        let text = |key| crate::language::text(language, key);
        let has_risk = application.risk_kind != UninstallRiskKind::None;
        ui.group(|ui| {
            ui.strong(
                text("windows_uninstaller_force_confirmation_title")
                    .replace("{name}", &application.name),
            );
            ui.colored_label(
                egui::Color32::from_rgb(143, 91, 16),
                text("windows_uninstaller_force_confirmation_warning"),
            );
            if has_risk {
                ui.label(
                    text("windows_uninstaller_risk_confirmation_prompt")
                        .replace("{token}", RISKY_UNINSTALL_CONFIRMATION),
                );
                ui.add(
                    TextEdit::singleline(&mut self.force_uninstall_confirmation)
                        .desired_width(280.0)
                        .hint_text(
                            text("windows_uninstaller_risk_confirmation_hint")
                                .replace("{token}", RISKY_UNINSTALL_CONFIRMATION),
                        ),
                );
            }
            ui.horizontal(|ui| {
                let authorized = (!has_risk
                    || self.force_uninstall_confirmation.trim() == RISKY_UNINSTALL_CONFIRMATION)
                    && !external_busy
                    && self.operation.is_none();
                if ui
                    .add_enabled(
                        authorized,
                        egui::Button::new(text("windows_uninstaller_force_uninstall_confirm")),
                    )
                    .clicked()
                {
                    let confirmation = if has_risk {
                        RISKY_UNINSTALL_CONFIRMATION.to_owned()
                    } else {
                        String::new()
                    };
                    self.pending_force_uninstall = None;
                    self.force_uninstall_confirmation.clear();
                    self.start_force_uninstall(application.clone(), confirmation, language);
                }
                if ui.button(text("cancel")).clicked() {
                    self.pending_force_uninstall = None;
                    self.force_uninstall_confirmation.clear();
                }
            });
        });
    }

    fn show_uninstall_result(&mut self, ui: &mut egui::Ui, language: crate::language::Language) {
        let text = |key| crate::language::text(language, key);
        if let Some(result) = &self.uninstall_result {
            ui.collapsing(text("windows_uninstaller_latest_uninstall_result"), |ui| {
                let cancelled = if result.cancelled {
                    text("windows_uninstaller_cancelled_suffix")
                } else {
                    ""
                };
                ui.label(
                    text("windows_uninstaller_result_summary")
                        .replace("{succeeded}", &result.succeeded.to_string())
                        .replace("{failed}", &result.failed.to_string())
                        .replace("{skipped}", &result.skipped.to_string())
                        .replace(
                            "{leftovers}",
                            &result.leftover_scan_entries.len().to_string(),
                        )
                        .replace("{cancelled}", cancelled),
                );
                for detail in &result.details {
                    ui.small(detail);
                }
            });
        }
    }

    fn show_residue_workflow(
        &mut self,
        ui: &mut egui::Ui,
        external_busy: bool,
        language: crate::language::Language,
    ) {
        let text = |key| crate::language::text(language, key);
        if !self.last_attempts.is_empty() {
            ui.separator();
            ui.strong(text("windows_uninstaller_residue_review"));
            ui.label(text("windows_uninstaller_residue_review_description"));
            let mut scan = None;
            for application in &self.last_attempts {
                ui.horizontal(|ui| {
                    ui.label(&application.name);
                    if ui
                        .add_enabled(
                            self.operation.is_none() && !external_busy,
                            egui::Button::new(text("windows_uninstaller_scan_residues")),
                        )
                        .clicked()
                    {
                        scan = Some(application.clone());
                    }
                });
            }
            if let Some(application) = scan {
                self.start_residue_scan(application, language);
            }
        }

        if let Some(error) = &self.residue_scan_error {
            ui.colored_label(
                egui::Color32::from_rgb(143, 91, 16),
                text("windows_uninstaller_force_residue_scan_error").replace("{error}", error),
            );
        }

        if let Some(audit) = self.residue_audit.clone() {
            ui.separator();
            ui.strong(
                text("windows_uninstaller_residue_candidates_title")
                    .replace("{name}", &audit.app_name),
            );
            ui.label(
                text("windows_uninstaller_residue_summary")
                    .replace("{candidates}", &audit.candidates.len().to_string())
                    .replace("{errors}", &audit.scan_error_count.to_string()),
            );
            if !audit.scan_errors.is_empty() {
                ui.collapsing(text("windows_uninstaller_residue_errors"), |ui| {
                    for error in &audit.scan_errors {
                        ui.small(error);
                    }
                });
            }
            ui.horizontal(|ui| {
                if ui
                    .small_button(text("windows_uninstaller_select_defaults"))
                    .clicked()
                {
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
                if ui
                    .small_button(text("windows_uninstaller_clear_residue_selection"))
                    .clicked()
                {
                    self.residue_selected.clear();
                }
            });
            let indices = (0..self.residue_shown.min(audit.candidates.len())).collect::<Vec<_>>();
            egui::ScrollArea::vertical()
                .id_salt("kudu_uninstaller_residues")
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
                            ui.label(leftover_kind_label(candidate.kind, language));
                            ui.label(leftover_risk_label(candidate.risk, language));
                        });
                        ui.monospace(&candidate.target);
                        if !candidate.protection_reason.is_empty() {
                            ui.small(&candidate.protection_reason);
                        }
                    }
                });
            if self.residue_shown < audit.candidates.len()
                && ui
                    .button(
                        text("windows_uninstaller_show_more_residues")
                            .replace(
                                "{shown}",
                                &self.residue_shown.min(audit.candidates.len()).to_string(),
                            )
                            .replace("{total}", &audit.candidates.len().to_string()),
                    )
                    .clicked()
            {
                self.residue_shown = self.residue_shown.saturating_add(PAGE_SIZE);
            }
            ui.horizontal(|ui| {
                ui.label(
                    text("windows_uninstaller_selected_count")
                        .replace("{count}", &self.residue_selected.len().to_string()),
                );
                ui.add(
                    TextEdit::singleline(&mut self.residue_confirmation)
                        .desired_width(280.0)
                        .hint_text(
                            text("windows_uninstaller_risk_confirmation_hint")
                                .replace("{token}", UNINSTALL_LEFTOVER_RISK_CONFIRMATION),
                        ),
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
                    .add_enabled(
                        may_run,
                        egui::Button::new(text("windows_uninstaller_quarantine_selected")),
                    )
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
                        self.error =
                            Some(text("windows_uninstaller_residue_context_lost").to_owned());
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
                        language,
                    );
                }
            });
        }

        if let Some(manifest) = self.receipt_manifest.clone() {
            ui.horizontal(|ui| {
                ui.label(text("windows_uninstaller_receipt_manifest"));
                ui.monospace(&manifest);
                if ui
                    .add_enabled(
                        self.operation.is_none() && !external_busy,
                        egui::Button::new(text("windows_uninstaller_restore_receipt")),
                    )
                    .clicked()
                {
                    self.start_restore(manifest.clone(), language);
                }
            });
        }
        ui.horizontal(|ui| {
            ui.label(text("windows_uninstaller_restore_other_manifest"));
            ui.add(
                TextEdit::singleline(&mut self.restore_manifest)
                    .desired_width(420.0)
                    .hint_text(text("windows_uninstaller_restore_path_hint")),
            );
            if ui
                .add_enabled(
                    !self.restore_manifest.trim().is_empty()
                        && self.operation.is_none()
                        && !external_busy,
                    egui::Button::new(text("windows_uninstaller_restore")),
                )
                .clicked()
            {
                let path = self.restore_manifest.trim().to_owned();
                self.start_restore(path, language);
            }
        });
        if let Some(path) = &self.restored_manifest {
            ui.colored_label(
                app_material::success(),
                text("windows_uninstaller_restored_manifest").replace("{path}", path),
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

    pub fn poll(&mut self, language: crate::language::Language) {
        let text = |key| crate::language::text(language, key);
        let received = self.receiver.as_ref().map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(message)) => {
                let cancelled = self.cancellation.is_cancelled();
                if let Some(mut activity) = self.activity.take() {
                    let (status, summary) = panel_activity::result(&message, language, cancelled);
                    panel_activity::record_details(&mut activity, &message, language);
                    activity.finish(status, summary);
                }
                self.receiver = None;
                self.operation = None;
                self.handle_message(message, language);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.receiver = None;
                if let Some(mut activity) = self.activity.take() {
                    activity.finish(
                        OperationStatus::Failure,
                        text("windows_uninstaller_activity_failed").to_owned(),
                    );
                }
                if let Some(operation) = self.operation.take() {
                    let action = operation.history_label(language);
                    self.record_completion(
                        action,
                        text("windows_uninstaller_background_operation_terminated").to_owned(),
                        language,
                    );
                }
                self.error =
                    Some(text("windows_uninstaller_background_task_terminated").to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
    }

    fn handle_message(&mut self, message: PanelMessage, language: crate::language::Language) {
        let text = |key| crate::language::text(language, key);
        match message {
            PanelMessage::Inventory(Ok(audit)) => {
                self.record_completion(
                    PanelOperation::InventoryScan.history_label(language),
                    text("windows_uninstaller_inventory_completion")
                        .replace("{count}", &audit.entries.len().to_string())
                        .replace("{errors}", &audit.scan_error_count.to_string()),
                    language,
                );
                self.selected_registry_paths.clear();
                self.audit = Some(Arc::new(audit));
                self.error = None;
                self.message = Some(text("windows_uninstaller_inventory_complete").to_owned());
            }
            PanelMessage::Inventory(Err(error)) => {
                self.record_completion(
                    PanelOperation::InventoryScan.history_label(language),
                    error.clone(),
                    language,
                );
                self.error = Some(error);
            }
            PanelMessage::Uninstall(Err(error)) => {
                self.record_completion(
                    PanelOperation::Uninstall.history_label(language),
                    error.clone(),
                    language,
                );
                self.error = Some(error);
            }
            PanelMessage::Uninstall(Ok(result)) => {
                let cancel_status = if result.cancelled {
                    text("windows_uninstaller_cancel_status_yes")
                } else {
                    text("windows_uninstaller_cancel_status_no")
                };
                let details = result
                    .details
                    .iter()
                    .take(10)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" | ");
                let detail = text("windows_uninstaller_completion_detail")
                    .replace("{succeeded}", &result.succeeded.to_string())
                    .replace("{failed}", &result.failed.to_string())
                    .replace("{skipped}", &result.skipped.to_string())
                    .replace("{cancelled}", cancel_status)
                    .replace("{details}", &details);
                self.record_completion(
                    PanelOperation::Uninstall.history_label(language),
                    detail,
                    language,
                );
                self.last_attempts = result.leftover_scan_entries.clone();
                self.uninstall_result = Some(result.clone());
                self.message = Some(
                    text("windows_uninstaller_uninstall_complete")
                        .replace("{succeeded}", &result.succeeded.to_string())
                        .replace("{failed}", &result.failed.to_string())
                        .replace("{skipped}", &result.skipped.to_string()),
                );
                self.audit = None;
                self.start_inventory_scan(language);
            }
            PanelMessage::ForceUninstall(_, Err(error)) => {
                self.record_completion(
                    PanelOperation::ForceUninstall.history_label(language),
                    text("windows_uninstaller_force_failed_history").to_owned(),
                    language,
                );
                self.error = Some(error);
            }
            PanelMessage::ForceUninstall(application, Ok(review)) => {
                let summary = review.uninstall_summary;
                let candidate_count = review
                    .leftover_audit
                    .as_ref()
                    .map_or(0, |audit| audit.candidates.len());
                let scan_error_count = review
                    .leftover_audit
                    .as_ref()
                    .map_or(0, |audit| audit.scan_error_count)
                    + if review.leftover_scan_error.is_some() {
                        1
                    } else {
                        0
                    };
                let has_residue_audit = review.leftover_audit.is_some();
                let cancelled = if summary.cancelled {
                    text("windows_uninstaller_cancel_status_yes")
                } else {
                    text("windows_uninstaller_cancel_status_no")
                };
                self.record_completion(
                    PanelOperation::ForceUninstall.history_label(language),
                    text("windows_uninstaller_force_completion_detail")
                        .replace("{succeeded}", &summary.succeeded.to_string())
                        .replace("{failed}", &summary.failed.to_string())
                        .replace("{skipped}", &summary.skipped.to_string())
                        .replace("{cancelled}", cancelled)
                        .replace("{candidates}", &candidate_count.to_string())
                        .replace("{errors}", &scan_error_count.to_string()),
                    language,
                );
                self.last_attempts = if has_residue_audit {
                    Vec::new()
                } else {
                    summary.leftover_scan_entries.clone()
                };
                self.uninstall_result = Some(summary);
                self.residue_scan_error = review.leftover_scan_error;
                self.residue_audit = review.leftover_audit.map(Arc::new);
                self.residue_application = Some(application);
                self.residue_shown = PAGE_SIZE;
                self.residue_selected = self
                    .residue_audit
                    .as_ref()
                    .map(|audit| {
                        audit
                            .candidates
                            .iter()
                            .take(PAGE_SIZE)
                            .filter(|candidate| {
                                candidate.default_selected
                                    && candidate.risk != UninstallLeftoverRisk::Blocked
                            })
                            .map(leftover_key)
                            .collect()
                    })
                    .unwrap_or_default();
                self.start_inventory_scan(language);
            }
            PanelMessage::Residues(Err(error)) => {
                self.record_completion(
                    PanelOperation::ResidueScan.history_label(language),
                    error.clone(),
                    language,
                );
                self.error = Some(error);
            }
            PanelMessage::Residues(Ok(audit)) => {
                self.record_completion(
                    PanelOperation::ResidueScan.history_label(language),
                    text("windows_uninstaller_residue_completion")
                        .replace("{candidates}", &audit.candidates.len().to_string())
                        .replace("{errors}", &audit.scan_error_count.to_string()),
                    language,
                );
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
                self.message = Some(text("windows_uninstaller_residue_scan_complete").to_owned());
            }
            PanelMessage::Quarantine(Err(error)) => {
                self.record_completion(
                    PanelOperation::Quarantine.history_label(language),
                    error.clone(),
                    language,
                );
                self.error = Some(error);
            }
            PanelMessage::Quarantine(Ok(result)) => {
                self.record_completion(
                    PanelOperation::Quarantine.history_label(language),
                    text("windows_uninstaller_quarantine_completion")
                        .replace("{count}", &result.items.len().to_string())
                        .replace("{path}", &result.manifest_path),
                    language,
                );
                self.receipt_manifest = Some(result.manifest_path.clone());
                self.residue_audit = None;
                self.residue_selected.clear();
                self.residue_confirmation.clear();
                self.message = Some(
                    text("windows_uninstaller_quarantine_complete")
                        .replace("{count}", &result.items.len().to_string())
                        .replace("{path}", &result.manifest_path),
                );
            }
            PanelMessage::Restore(Err(error)) => {
                self.record_completion(
                    PanelOperation::Restore.history_label(language),
                    error.clone(),
                    language,
                );
                self.error = Some(error);
            }
            PanelMessage::Restore(Ok(result)) => {
                self.record_completion(
                    PanelOperation::Restore.history_label(language),
                    text("windows_uninstaller_restore_completion")
                        .replace("{count}", &result.items.len().to_string())
                        .replace("{path}", &result.manifest_path),
                    language,
                );
                self.restored_manifest = Some(result.manifest_path.clone());
                self.message = Some(
                    text("windows_uninstaller_restore_complete")
                        .replace("{count}", &result.items.len().to_string()),
                );
            }
        }
    }

    fn start_inventory_scan(&mut self, language: crate::language::Language) {
        if self.operation.is_some() {
            return;
        }
        self.operation_target = Some(
            crate::language::text(language, "windows_uninstaller_inventory_target").to_owned(),
        );
        self.begin_operation(PanelOperation::InventoryScan, language);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = scan_kudu_uninstaller_inventory().map_err(|error| error.to_string());
            let _ = sender.send(PanelMessage::Inventory(result));
        });
        self.receiver = Some(receiver);
    }

    fn start_uninstall(
        &mut self,
        entries: Vec<SoftwareUninstallEntry>,
        confirmation: String,
        language: crate::language::Language,
    ) {
        if entries.is_empty() || self.operation.is_some() {
            return;
        }
        self.operation_target = Some(
            crate::language::text(language, "windows_uninstaller_selected_target")
                .replace("{count}", &entries.len().to_string()),
        );
        self.uninstall_result = None;
        self.residue_scan_error = None;
        self.begin_operation(PanelOperation::Uninstall, language);
        let cancellation = self.cancellation.clone();
        let prefer_silent = self.prefer_silent;
        let timeout_seconds = u64::from(self.timeout_minutes.clamp(1, 240)) * 60;
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = WindowsScheduledStandardUninstaller
                .run_interactive(
                    &entries,
                    prefer_silent,
                    timeout_seconds,
                    &confirmation,
                    &cancellation,
                )
                .map_err(|error| error.to_string());
            let _ = sender.send(PanelMessage::Uninstall(result));
        });
        self.receiver = Some(receiver);
    }

    fn start_force_uninstall(
        &mut self,
        application: SoftwareUninstallEntry,
        confirmation: String,
        language: crate::language::Language,
    ) {
        if self.operation.is_some() || application.risk_kind == UninstallRiskKind::Critical {
            return;
        }
        self.operation_target = Some(application.name.clone());
        self.uninstall_result = None;
        self.last_attempts.clear();
        self.residue_application = None;
        self.residue_audit = None;
        self.residue_selected.clear();
        self.residue_confirmation.clear();
        self.residue_scan_error = None;
        self.begin_operation(PanelOperation::ForceUninstall, language);
        let cancellation = self.cancellation.clone();
        let worker_application = application.clone();
        let prefer_silent = self.prefer_silent;
        let timeout_seconds = u64::from(self.timeout_minutes.clamp(1, 240)) * 60;
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = run_ccleaner_force_uninstall_review(
                &worker_application,
                prefer_silent,
                timeout_seconds,
                &confirmation,
                &cancellation,
            )
            .map_err(|error| error.to_string());
            let _ = sender.send(PanelMessage::ForceUninstall(application, result));
        });
        self.receiver = Some(receiver);
    }

    fn start_residue_scan(
        &mut self,
        application: SoftwareUninstallEntry,
        language: crate::language::Language,
    ) {
        if self.operation.is_some() {
            return;
        }
        self.residue_application = Some(application.clone());
        self.operation_target = Some(application.name.clone());
        self.residue_audit = None;
        self.residue_scan_error = None;
        self.residue_shown = PAGE_SIZE;
        self.begin_operation(PanelOperation::ResidueScan, language);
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
        language: crate::language::Language,
    ) {
        if self.operation.is_some() {
            return;
        }
        self.operation_target = Some(application.name.clone());
        self.begin_operation(PanelOperation::Quarantine, language);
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

    fn start_restore(&mut self, manifest_path: String, language: crate::language::Language) {
        if self.operation.is_some() {
            return;
        }
        self.operation_target = Some(manifest_path.clone());
        self.begin_operation(PanelOperation::Restore, language);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = restore_ccleaner_uninstall_leftovers(&manifest_path)
                .map_err(|error| error.to_string());
            let _ = sender.send(PanelMessage::Restore(result));
        });
        self.receiver = Some(receiver);
    }

    fn begin_operation(&mut self, operation: PanelOperation, language: crate::language::Language) {
        self.operation = Some(operation);
        self.cancellation = CancellationToken::default();
        let title = operation.history_label(language);
        let category = crate::language::text(language, "nav_applications");
        self.activity = Some(if operation.is_cancellable() {
            self.activity_tasks
                .begin_cancellable(title, category, self.cancellation.clone())
        } else {
            self.activity_tasks.begin(title, category)
        });
        self.error = None;
        self.message = None;
    }

    fn record_completion(
        &mut self,
        action: &str,
        detail: String,
        language: crate::language::Language,
    ) {
        let target = self.operation_target.take().unwrap_or_else(|| {
            crate::language::text(language, "windows_uninstaller_default_target").to_owned()
        });
        self.completion_history = Some((action.to_owned(), target, detail));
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

fn format_install_date(raw: &str, language: crate::language::Language) -> String {
    if raw.len() == 8 && raw.bytes().all(|byte| byte.is_ascii_digit()) {
        format!("{}-{}-{}", &raw[..4], &raw[4..6], &raw[6..])
    } else {
        empty_as_unknown(raw, language).to_owned()
    }
}

fn format_last_used(
    timestamp_ms: Option<u64>,
    now_ms: u64,
    language: crate::language::Language,
) -> String {
    let text = |key| crate::language::text(language, key);
    match timestamp_ms {
        None => text("windows_uninstaller_last_used_unknown").to_owned(),
        Some(0) => text("windows_uninstaller_last_used_not_found").to_owned(),
        Some(timestamp_ms) => {
            let days = now_ms.saturating_sub(timestamp_ms) / (24 * 60 * 60 * 1_000);
            match days {
                0 => text("windows_uninstaller_last_used_today").to_owned(),
                1 => text("windows_uninstaller_last_used_yesterday").to_owned(),
                days if days < 30 => {
                    text("windows_uninstaller_days_ago").replace("{count}", &days.to_string())
                }
                days if days < 365 => text("windows_uninstaller_months_ago")
                    .replace("{count}", &(days / 30).to_string()),
                days => text("windows_uninstaller_years_ago")
                    .replace("{count}", &(days / 365).to_string()),
            }
        }
    }
}

fn leftover_kind_label(
    kind: UninstallLeftoverKind,
    language: crate::language::Language,
) -> &'static str {
    let key = match kind {
        UninstallLeftoverKind::File => "windows_uninstaller_kind_file",
        UninstallLeftoverKind::RegistryKey => "windows_uninstaller_kind_registry",
        UninstallLeftoverKind::Service => "windows_uninstaller_kind_service",
        UninstallLeftoverKind::ScheduledTask => "windows_uninstaller_kind_task",
    };
    crate::language::text(language, key)
}

fn leftover_risk_label(
    risk: UninstallLeftoverRisk,
    language: crate::language::Language,
) -> &'static str {
    let key = match risk {
        UninstallLeftoverRisk::Normal => "windows_uninstaller_risk_normal",
        UninstallLeftoverRisk::High => "windows_uninstaller_risk_high",
        UninstallLeftoverRisk::Blocked => "windows_uninstaller_risk_blocked",
    };
    crate::language::text(language, key)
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

fn empty_as_unknown(value: &str, language: crate::language::Language) -> &str {
    if value.trim().is_empty() {
        crate::language::text(language, "windows_uninstaller_unknown")
    } else {
        value
    }
}

impl UnifiedApp {
    pub(super) fn show_windows_uninstaller_page(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        let external_busy = self.security_operation_running()
            || self.windows_package_operations_busy()
            || self.engine_settings_operations.is_busy();
        let theme = self.theme;
        let panel = &mut self.windows_uninstaller_panel;
        ui.heading(crate::language::text(language, "windows_uninstaller_title"));
        ui.small(crate::language::text(
            language,
            "windows_uninstaller_description",
        ));
        egui::ScrollArea::vertical()
            .id_salt("windows_uninstaller_page")
            .show(ui, |ui| {
                crate::material_card(ui, theme, |ui| panel.show(ui, external_busy, language));
            });
    }
}
