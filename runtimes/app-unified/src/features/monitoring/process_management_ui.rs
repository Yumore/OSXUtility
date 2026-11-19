use super::high_resource_process_ui::HighResourceProcessPanel;
use app_core::cancellation::CancellationToken;
use app_core::process_management::{
    build_process_management_snapshot, search_process_management, stop_selected_process_trees,
    OpenResourceMatch, OpenResourceSearcher, ProcessActionStatus, ProcessManagementEnvironment,
    ProcessManagementProvider, ProcessManagementRow, ProcessManagementSearchResult,
    StopProcessTreeResult,
};
use app_core::status::OperationStatus;
use app_material::{palette, ThemeMode};
use eframe::egui;
use std::collections::BTreeSet;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

pub(super) struct ProcessManagementPanel {
    activity_task_handle: crate::activity_task_handle::ActivityTaskHandle,
    provider: Arc<dyn ProcessManagementProvider>,
    resource_searcher: Arc<dyn OpenResourceSearcher>,
    high_resource: HighResourceProcessPanel,
    tab: ProcessManagementTab,
    keyword: String,
    rows: Vec<ProcessManagementRow>,
    resources: Vec<OpenResourceMatch>,
    resource_error: Option<String>,
    search_result_loaded: bool,
    search_receiver: Option<Receiver<Result<ProcessManagementSearchResult, String>>>,
    search_cancellation: Option<CancellationToken>,
    search_activity: Option<crate::activity_task_reporter::ActivityTaskReporter>,
    search_running: bool,
    search_error: Option<String>,
    selected_process_ids: BTreeSet<u32>,
    stop_confirmation_pending: bool,
    stop_receiver: Option<Receiver<Result<StopProcessTreeResult, String>>>,
    stop_activity: Option<crate::activity_task_reporter::ActivityTaskReporter>,
    stop_running: bool,
    stop_result: Option<StopProcessTreeResult>,
}

#[derive(Clone, Copy, PartialEq)]
enum ProcessManagementTab {
    OpenResources,
    HighResource,
}

impl ProcessManagementPanel {
    pub(super) fn new(
        activity_task_handle: crate::activity_task_handle::ActivityTaskHandle,
        provider: Arc<dyn ProcessManagementProvider>,
        resource_searcher: Arc<dyn OpenResourceSearcher>,
        high_resource_scanner: Arc<dyn app_core::high_resource_process::HighResourceProcessScanner>,
        process_remediation: Arc<dyn app_core::high_resource_process::ProcessRemediationProvider>,
    ) -> Self {
        let tool_root = provider.tool_root();
        let high_resource_activity_task_handle = activity_task_handle.clone();
        Self {
            activity_task_handle,
            provider,
            resource_searcher,
            high_resource: HighResourceProcessPanel::new(
                high_resource_activity_task_handle,
                high_resource_scanner,
                process_remediation,
                tool_root,
            ),
            tab: ProcessManagementTab::OpenResources,
            keyword: String::new(),
            rows: Vec::new(),
            resources: Vec::new(),
            resource_error: None,
            search_result_loaded: false,
            search_receiver: None,
            search_cancellation: None,
            search_activity: None,
            search_running: false,
            search_error: None,
            selected_process_ids: BTreeSet::new(),
            stop_confirmation_pending: false,
            stop_receiver: None,
            stop_activity: None,
            stop_running: false,
            stop_result: None,
        }
    }

    pub(super) fn is_running(&self) -> bool {
        self.search_running || self.stop_running || self.high_resource.is_running()
    }

    pub(super) fn has_pending_confirmation(&self) -> bool {
        self.stop_confirmation_pending || self.high_resource.has_pending_confirmation()
    }

    pub(super) fn cancel_pending_confirmation(&mut self) {
        self.stop_confirmation_pending = false;
        self.high_resource.cancel_pending_confirmation();
    }

    pub(super) fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
        self.poll_search(context, language);
        self.poll_stop(context, language);
        self.high_resource.poll(context, language);
    }

    pub(super) fn take_history_events(&mut self) -> Vec<(String, String, String)> {
        self.high_resource.take_history_events()
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        other_operations_busy: bool,
        elevated: bool,
    ) {
        let text = |key| crate::language::text(language, key);

        let tabs_enabled = !self.is_running() && !self.has_pending_confirmation();
        ui.horizontal(|ui| {
            ui.add_enabled_ui(tabs_enabled, |ui| {
                ui.selectable_value(
                    &mut self.tab,
                    ProcessManagementTab::OpenResources,
                    text("process_management_tab_open_resources"),
                );
                ui.selectable_value(
                    &mut self.tab,
                    ProcessManagementTab::HighResource,
                    text("process_management_tab_high_resource"),
                );
            });
        });
        if self.tab == ProcessManagementTab::HighResource {
            let other_operations_busy = other_operations_busy
                || self.search_running
                || self.stop_running
                || self.stop_confirmation_pending;
            self.high_resource
                .show(ui, theme, language, other_operations_busy, elevated);
            return;
        }

        ui.heading(text("process_management_title"));
        ui.label(text("process_management_description"));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(text("process_management_keyword"));
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.keyword)
                    .desired_width(280.0)
                    .hint_text(text("process_management_keyword_hint")),
            );
            let submit =
                response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            let can_search = !other_operations_busy
                && !self.search_running
                && !self.stop_running
                && !self.stop_confirmation_pending
                && !self.high_resource.is_running()
                && !self.high_resource.has_pending_confirmation();
            let search_clicked = ui
                .add_enabled(
                    can_search,
                    egui::Button::new(text("process_management_search")),
                )
                .clicked();
            if search_clicked || (submit && can_search) {
                self.start_search(language);
            }
            if ui
                .add_enabled(
                    self.search_running,
                    egui::Button::new(text("process_management_cancel_search")),
                )
                .clicked()
            {
                if let Some(cancellation) = &self.search_cancellation {
                    cancellation.cancel();
                }
            }
            if ui
                .add_enabled(
                    !other_operations_busy
                        && !self.search_running
                        && !self.stop_running
                        && !self.stop_confirmation_pending
                        && !self.high_resource.is_running()
                        && !self.high_resource.has_pending_confirmation()
                        && !self.selected_process_ids.is_empty(),
                    egui::Button::new(text("process_management_stop_selected")),
                )
                .clicked()
            {
                self.request_stop(language);
            }
        });

        if other_operations_busy {
            ui.colored_label(app_material::warning(), text("process_management_busy"));
        }
        if self.search_running {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(text("process_management_search_loading"));
            });
        }
        if self.stop_running {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(text("process_management_stop_loading"));
            });
        }
        if let Some(error) = &self.search_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(error) = &self.resource_error {
            ui.colored_label(
                app_material::warning(),
                text("process_management_resource_error").replace("{}", error),
            );
        }
        if let Some(result) = &self.stop_result {
            ui.separator();
            ui.strong(
                text("process_management_stop_summary")
                    .replace("{stopped}", &result.stopped_count.to_string())
                    .replace("{not_stopped}", &result.failed_count.to_string()),
            );
            ui.colored_label(
                app_material::warning(),
                text("process_management_refresh_after_stop"),
            );
            for action in &result.results {
                ui.label(format!(
                    "PID {} · {} · {}",
                    action.process_id,
                    action.name,
                    action_status_label(language, action.status)
                ));
                if !action.message.is_empty() {
                    ui.small(&action.message);
                }
            }
        }
        if self.search_result_loaded {
            ui.label(
                text("process_management_search_summary")
                    .replace("{processes}", &self.rows.len().to_string())
                    .replace("{resources}", &self.resources.len().to_string()),
            );
            ui.small(text("process_management_parent_verification_note"));
            if self.rows.is_empty() {
                ui.label(text("process_management_search_empty"));
            }
        } else if !self.search_running {
            ui.label(text("process_management_search_prompt"));
        }

        let rows = &self.rows;
        let resources = &self.resources;
        let selected_process_ids = &mut self.selected_process_ids;
        let stop_running = self.stop_running
            || self.high_resource.is_running()
            || self.high_resource.has_pending_confirmation();
        egui::ScrollArea::vertical()
            .id_salt("process_management_results")
            .max_height(480.0)
            .show(ui, |ui| {
                for row in rows {
                    Self::show_process_row(
                        ui,
                        row,
                        resources,
                        selected_process_ids,
                        stop_running,
                        language,
                    );
                }
            });
        self.show_stop_confirmation(ui.ctx(), theme, language);
    }

    fn show_process_row(
        ui: &mut egui::Ui,
        row: &ProcessManagementRow,
        resources: &[OpenResourceMatch],
        selected_process_ids: &mut BTreeSet<u32>,
        stop_running: bool,
        language: crate::language::Language,
    ) {
        let process_id = row.process.process_id;
        let can_select = row.protection_reason.is_empty() && !stop_running;
        let mut selected = selected_process_ids.contains(&process_id);
        ui.separator();
        ui.horizontal(|ui| {
            ui.add_enabled_ui(can_select, |ui| {
                if ui.checkbox(&mut selected, "").changed() {
                    if selected {
                        selected_process_ids.insert(process_id);
                    } else {
                        selected_process_ids.remove(&process_id);
                    }
                }
            });
            ui.strong(format!(
                "{} · PID {}",
                row.process.name, row.process.process_id
            ));
            ui.label(
                crate::language::text(language, "process_management_descendant_count")
                    .replace("{}", &row.child_process_ids.len().to_string()),
            );
            ui.label(format!(
                "{} {:.1}% · {} {:.2}%",
                crate::language::text(language, "process_management_cpu"),
                row.cpu_percent,
                crate::language::text(language, "process_management_memory"),
                row.memory_percent
            ));
        });
        if let Some(parent_id) = row.verified_parent_process_id {
            ui.small(
                crate::language::text(language, "process_management_verified_parent_pid")
                    .replace("{}", &parent_id.to_string()),
            );
        }
        ui.label(
            crate::language::text(language, "process_management_image").replace(
                "{}",
                row.process.image_path.as_deref().unwrap_or_else(|| {
                    crate::language::text(language, "process_management_unknown")
                }),
            ),
        );
        if !row.protection_reason.is_empty() {
            ui.colored_label(
                app_material::text_secondary(),
                protection_reason_label(language, &row.protection_reason),
            );
        }
        for resource in resources
            .iter()
            .filter(|resource| resource.process_id == process_id)
        {
            ui.small(
                crate::language::text(language, "process_management_open_resource")
                    .replace("{}", &resource.resource_path),
            );
        }
    }

    fn start_search(&mut self, language: crate::language::Language) {
        let keyword = self.keyword.trim().to_owned();
        if keyword.is_empty() {
            self.search_error = Some(
                crate::language::text(language, "process_management_keyword_required").to_owned(),
            );
            return;
        }
        let provider = Arc::clone(&self.provider);
        let resource_searcher = Arc::clone(&self.resource_searcher);
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let mut activity = self.activity_task_handle.begin_cancellable(
            crate::language::text(language, "activity_task_process_search"),
            crate::language::text(language, "nav_process_management"),
            cancellation.clone(),
        );
        activity.progress(
            crate::language::text(language, "activity_task_process_search_stage"),
            None,
            None,
            String::new(),
        );
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = (|| {
                let before = provider.snapshot().map_err(|error| error.to_string())?;
                let sampling_started = Instant::now();
                for _ in 0..15 {
                    if worker_cancellation.is_cancelled() {
                        return Err(crate::language::text(
                            language,
                            "process_management_search_cancelled",
                        )
                        .to_owned());
                    }
                    thread::sleep(Duration::from_millis(50));
                }
                let after = provider.snapshot().map_err(|error| error.to_string())?;
                let environment = ProcessManagementEnvironment {
                    logical_processor_count: provider
                        .logical_processor_count()
                        .map_err(|error| error.to_string())?,
                    physical_memory_bytes: provider
                        .physical_memory_bytes()
                        .map_err(|error| error.to_string())?,
                    current_process_id: provider.current_process_id(),
                    windows_directory: provider.windows_directory(),
                    tool_root: provider.tool_root(),
                };
                let rows = build_process_management_snapshot(
                    &before,
                    &after,
                    sampling_started.elapsed().as_secs_f64(),
                    &environment,
                );
                let resources = resource_searcher.search(&keyword, &worker_cancellation);
                if worker_cancellation.is_cancelled() {
                    return Err(crate::language::text(
                        language,
                        "process_management_search_cancelled",
                    )
                    .to_owned());
                }
                search_process_management(&keyword, &rows, resources)
                    .map_err(|error| error.to_string())
            })();
            let _ = sender.send(result);
        });
        self.search_receiver = Some(receiver);
        self.search_cancellation = Some(cancellation);
        self.search_activity = Some(activity);
        self.search_running = true;
        self.search_result_loaded = false;
        self.search_error = None;
        self.resource_error = None;
        self.rows.clear();
        self.resources.clear();
        self.selected_process_ids.clear();
        self.stop_result = None;
    }

    fn poll_search(&mut self, context: &egui::Context, language: crate::language::Language) {
        let received = self
            .search_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(Ok(result))) => {
                self.search_receiver = None;
                self.search_cancellation = None;
                self.search_running = false;
                self.rows = result.rows;
                self.resources = result.resources;
                self.resource_error = result.resource_error;
                self.search_error = None;
                self.search_result_loaded = true;
                if let Some(activity) = self.search_activity.as_mut() {
                    let summary = crate::language::text_with_values(
                        language,
                        "activity_task_process_search_result",
                        &[
                            ("processes", self.rows.len().to_string()),
                            ("resources", self.resources.len().to_string()),
                        ],
                    );
                    activity.finish(
                        if self.resource_error.is_some() {
                            OperationStatus::Partial
                        } else {
                            OperationStatus::Success
                        },
                        summary,
                    );
                }
                self.search_activity = None;
            }
            Some(Ok(Err(error))) => {
                self.search_receiver = None;
                self.search_cancellation = None;
                self.search_running = false;
                if let Some(activity) = self.search_activity.as_mut() {
                    let cancelled = error
                        == crate::language::text(language, "process_management_search_cancelled");
                    activity.finish(
                        if cancelled {
                            OperationStatus::Cancelled
                        } else {
                            OperationStatus::Failure
                        },
                        crate::language::text(
                            language,
                            if cancelled {
                                "activity_task_process_search_cancelled"
                            } else {
                                "activity_task_process_failed"
                            },
                        ),
                    );
                }
                self.search_activity = None;
                self.search_error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.search_receiver = None;
                self.search_cancellation = None;
                self.search_running = false;
                if let Some(activity) = self.search_activity.as_mut() {
                    activity.finish(
                        OperationStatus::Failure,
                        crate::language::text(language, "activity_task_process_failed"),
                    );
                }
                self.search_activity = None;
                self.search_error = Some(
                    crate::language::text(language, "process_management_search_stopped").to_owned(),
                );
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.search_running {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn request_stop(&mut self, language: crate::language::Language) {
        self.selected_process_ids.retain(|process_id| {
            self.rows.iter().any(|row| {
                row.process.process_id == *process_id && row.protection_reason.is_empty()
            })
        });
        if self.selected_process_ids.is_empty() {
            self.search_error = Some(
                crate::language::text(language, "process_management_no_stoppable_selection")
                    .to_owned(),
            );
            return;
        }
        self.stop_confirmation_pending = true;
    }

    fn show_stop_confirmation(
        &mut self,
        context: &egui::Context,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
        if !self.stop_confirmation_pending {
            return;
        }
        let selected = self
            .rows
            .iter()
            .filter(|row| self.selected_process_ids.contains(&row.process.process_id))
            .map(|row| {
                (
                    row.process.process_id,
                    row.process.name.clone(),
                    row.child_process_ids.len(),
                )
            })
            .collect::<Vec<_>>();
        let mut confirm = false;
        let mut cancel = false;
        let mut dialog_open = true;
        egui::Window::new(crate::language::text(
            language,
            "process_management_stop_confirmation_title",
        ))
        .open(&mut dialog_open)
        .collapsible(false)
        .resizable(false)
        .frame(
            egui::Frame::new()
                .fill(palette(theme).surface_container)
                .corner_radius(egui::CornerRadius::same(18))
                .inner_margin(egui::Margin::same(16)),
        )
        .show(context, |ui| {
            ui.label(crate::language::text(
                language,
                "process_management_stop_confirmation_description",
            ));
            for (process_id, name, descendants) in &selected {
                ui.label(
                    crate::language::text(language, "process_management_selected_process")
                        .replace("{pid}", &process_id.to_string())
                        .replace("{name}", name)
                        .replace("{descendants}", &descendants.to_string()),
                );
            }
            ui.horizontal(|ui| {
                if ui
                    .button(crate::language::text(
                        language,
                        "process_management_confirm_stop",
                    ))
                    .clicked()
                {
                    confirm = true;
                }
                if ui
                    .button(crate::language::text(language, "process_management_cancel"))
                    .clicked()
                {
                    cancel = true;
                }
            });
        });
        if confirm {
            self.stop_confirmation_pending = false;
            self.start_stop(language);
        } else if cancel || !dialog_open {
            self.stop_confirmation_pending = false;
        }
    }

    fn start_stop(&mut self, language: crate::language::Language) {
        if self.stop_running {
            return;
        }
        let selected = self
            .rows
            .iter()
            .filter(|row| self.selected_process_ids.contains(&row.process.process_id))
            .map(|row| row.process.clone())
            .collect::<Vec<_>>();
        if selected.is_empty() {
            self.search_error = Some(
                crate::language::text(language, "process_management_no_stoppable_selection")
                    .to_owned(),
            );
            return;
        }
        let provider = Arc::clone(&self.provider);
        let mut activity = self.activity_task_handle.begin(
            crate::language::text(language, "activity_task_process_stop"),
            crate::language::text(language, "nav_process_management"),
        );
        activity.progress(
            crate::language::text(language, "activity_task_process_stop_stage"),
            None,
            None,
            String::new(),
        );
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = stop_selected_process_trees(provider.as_ref(), &selected)
                .map_err(|error| error.to_string());
            let _ = sender.send(result);
        });
        self.stop_receiver = Some(receiver);
        self.stop_activity = Some(activity);
        self.stop_running = true;
        self.search_error = None;
        self.stop_result = None;
    }

    fn poll_stop(&mut self, context: &egui::Context, language: crate::language::Language) {
        let received = self
            .stop_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(Ok(result))) => {
                self.stop_receiver = None;
                self.stop_running = false;
                if let Some(activity) = self.stop_activity.as_mut() {
                    let summary = crate::language::text_with_values(
                        language,
                        "process_management_stop_summary",
                        &[
                            ("stopped", result.stopped_count.to_string()),
                            (
                                "not_stopped",
                                result
                                    .results
                                    .len()
                                    .saturating_sub(result.stopped_count)
                                    .to_string(),
                            ),
                        ],
                    );
                    activity.finish(
                        if result.failed_count == 0 {
                            OperationStatus::Success
                        } else {
                            OperationStatus::Partial
                        },
                        summary,
                    );
                }
                self.stop_activity = None;
                self.stop_result = Some(result);
                self.selected_process_ids.clear();
            }
            Some(Ok(Err(error))) => {
                self.stop_receiver = None;
                self.stop_running = false;
                if let Some(activity) = self.stop_activity.as_mut() {
                    activity.finish(
                        OperationStatus::Failure,
                        crate::language::text(language, "activity_task_process_failed"),
                    );
                }
                self.stop_activity = None;
                self.search_error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.stop_receiver = None;
                self.stop_running = false;
                if let Some(activity) = self.stop_activity.as_mut() {
                    activity.finish(
                        OperationStatus::Failure,
                        crate::language::text(language, "activity_task_process_failed"),
                    );
                }
                self.stop_activity = None;
                self.search_error = Some(
                    crate::language::text(language, "process_management_stop_stopped").to_owned(),
                );
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.stop_running {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }
}

fn action_status_label(
    language: crate::language::Language,
    status: ProcessActionStatus,
) -> &'static str {
    let key = match status {
        ProcessActionStatus::Stopped => "process_management_status_stopped",
        ProcessActionStatus::AlreadyExited => "process_management_status_already_exited",
        ProcessActionStatus::IdentityChanged => "process_management_status_identity_changed",
        ProcessActionStatus::Protected => "process_management_status_protected",
        ProcessActionStatus::Failed => "process_management_status_failed",
    };
    crate::language::text(language, key)
}

fn protection_reason_label(language: crate::language::Language, reason: &str) -> String {
    let key = match reason {
        "AntiDefender 当前进程树受保护" => "process_management_protection_process_tree",
        "Windows 关键进程受保护" => "process_management_protection_critical_process",
        "无法验证进程身份，禁止结束" => {
            "process_management_protection_identity_unverified"
        }
        "AntiDefender 当前进程受保护" => "process_management_protection_current_process",
        "无法验证进程路径，禁止结束" => {
            "process_management_protection_path_unverified"
        }
        "无法验证 Windows 目录，禁止结束" => {
            "process_management_protection_windows_directory"
        }
        "无法验证程序目录，禁止结束" => "process_management_protection_tool_directory",
        "Windows 系统目录进程受保护" => "process_management_protection_system_directory",
        "AntiDefender 文件受保护" => "process_management_protection_tool_files",
        _ => return reason.to_owned(),
    };
    crate::language::text(language, key).to_owned()
}
