use crate::activity_task_handle::ActivityTaskHandle;
use app_core::cancellation::CancellationToken;
use app_core::cleanup_operation::ScheduledCleanupDispositionResult;
use app_core::drive_roots::DriveRootsProvider;
use app_core::large_file_scan::{LargeFileScanAudit, LargeFileScanRequest};
use app_platform_windows::{WindowsCleanupExecutor, WindowsDriveRoots, WindowsLargeFileScanner};
use eframe::egui;
use std::collections::BTreeSet;
use std::sync::mpsc::Receiver;
use std::sync::{mpsc, Arc};

const PERMANENT_DELETE_CONFIRMATION: &str = "DELETE-LARGE-FILES";
const DIRECTORY_LIMIT_CONFIGURATION_ERROR: &str =
    "扫描目录数量超过安全上限（4096），本次扫描结果已丢弃。";
const SCAN_ERRORS_OMITTED_MARKER: &str = "更多扫描错误因数量上限而省略。";

pub(super) struct FullDiskLargeFilesPanel {
    scanner: Arc<WindowsLargeFileScanner>,
    roots: Vec<String>,
    selected_roots: BTreeSet<String>,
    minimum_mib: String,
    result_limit: usize,
    skip_optional_images: bool,
    sort_mode: usize,
    pending_scan: Option<Receiver<LargeFileScanAudit>>,
    pending_disk_profile: Option<Receiver<String>>,
    disk_profile_summary: Option<String>,
    scan_cancellation: CancellationToken,
    audit: Option<LargeFileScanAudit>,
    selected_paths: BTreeSet<String>,
    scan_error: Option<String>,
    confirmation_open: bool,
    confirmation_is_permanent: bool,
    confirmation_phrase: String,
    pending_action: Option<Receiver<Result<ScheduledCleanupDispositionResult, String>>>,
    action_result: Option<ScheduledCleanupDispositionResult>,
    action_error: Option<String>,
    path_action_notice: Option<&'static str>,
    confirmation_candidates: Vec<app_core::cleanup_audit::CleanupCandidate>,
    history_events: Vec<(String, String, String)>,
}

impl Default for FullDiskLargeFilesPanel {
    fn default() -> Self {
        let roots = WindowsDriveRoots.available_roots();
        let selected_roots = roots
            .iter()
            .find(|root| root.eq_ignore_ascii_case("C:\\"))
            .or_else(|| roots.first())
            .cloned()
            .into_iter()
            .collect();
        Self {
            scanner: Arc::new(WindowsLargeFileScanner),
            roots,
            selected_roots,
            minimum_mib: "500".to_owned(),
            result_limit: 200,
            skip_optional_images: true,
            sort_mode: 0,
            pending_scan: None,
            pending_disk_profile: None,
            disk_profile_summary: None,
            scan_cancellation: CancellationToken::default(),
            audit: None,
            selected_paths: BTreeSet::new(),
            scan_error: None,
            confirmation_open: false,
            confirmation_is_permanent: false,
            confirmation_phrase: String::new(),
            pending_action: None,
            action_result: None,
            action_error: None,
            path_action_notice: None,
            confirmation_candidates: Vec::new(),
            history_events: Vec::new(),
        }
    }
}

impl FullDiskLargeFilesPanel {
    pub(super) fn is_busy(&self) -> bool {
        self.pending_scan.is_some() || self.pending_action.is_some() || self.confirmation_open
    }

    pub(super) fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
        if let Some(receiver) = &self.pending_disk_profile {
            match receiver.try_recv() {
                Ok(summary) => {
                    self.disk_profile_summary = Some(summary);
                    self.pending_disk_profile = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending_disk_profile = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.pending_scan {
            match receiver.try_recv() {
                Ok(audit) => {
                    self.scan_error = audit.configuration_error.as_deref().map(|error| {
                        if error == DIRECTORY_LIMIT_CONFIGURATION_ERROR {
                            crate::language::text(language, "full_disk_directory_limit").to_owned()
                        } else {
                            error.to_owned()
                        }
                    });
                    self.selected_paths.clear();
                    self.audit = Some(audit);
                    self.pending_scan = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.scan_error =
                        Some(crate::language::text(language, "full_disk_scan_stopped").to_owned());
                    self.audit = None;
                    self.pending_scan = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
        if let Some(receiver) = &self.pending_action {
            match receiver.try_recv() {
                Ok(Ok(result)) => {
                    let succeeded = result.items.iter().filter(|item| item.succeeded).count();
                    let total = result.items.len();
                    let action = if self.confirmation_is_permanent {
                        "Permanently delete full disk large files"
                    } else {
                        "Move full disk large files to Recycle Bin"
                    };
                    self.history_events.push((
                        action.to_owned(),
                        "Windows full disk large files".to_owned(),
                        format!("Processed {succeeded} of {total} selected files successfully."),
                    ));
                    self.action_result = Some(result);
                    self.action_error = None;
                    self.audit = None;
                    self.selected_paths.clear();
                    self.pending_action = None;
                }
                Ok(Err(error)) => {
                    self.action_error = Some(error);
                    self.pending_action = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.action_error = Some(
                        crate::language::text(language, "full_disk_action_stopped").to_owned(),
                    );
                    self.pending_action = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    context.request_repaint_after(std::time::Duration::from_millis(100));
                }
            }
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: crate::ThemeMode,
        language: crate::language::Language,
        activity_tasks: &ActivityTaskHandle,
        host_busy: bool,
    ) {
        ui.label(crate::language::text(
            language,
            "full_disk_large_files_description",
        ));
        ui.add_space(8.0);

        let controls_enabled = !host_busy
            && self.pending_scan.is_none()
            && self.pending_action.is_none()
            && !self.confirmation_open;
        let mut roots_changed = false;
        let mut request_changed = false;
        ui.add_enabled_ui(controls_enabled, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong(crate::language::text(language, "full_disk_select_drives"));
                for root in self.roots.clone() {
                    let mut checked = self.selected_roots.contains(&root);
                    if ui.checkbox(&mut checked, &root).changed() {
                        roots_changed = true;
                        if checked {
                            self.selected_roots.insert(root);
                        } else {
                            self.selected_roots.remove(&root);
                        }
                    }
                }
                if ui
                    .button(crate::language::text(language, "full_disk_refresh_drives"))
                    .clicked()
                {
                    self.refresh_roots();
                    roots_changed = true;
                }
            });

            ui.horizontal_wrapped(|ui| {
                ui.label(crate::language::text(language, "full_disk_minimum_mib"));
                request_changed |= ui
                    .add(egui::TextEdit::singleline(&mut self.minimum_mib).desired_width(90.0))
                    .changed();
                ui.label(crate::language::text(language, "full_disk_result_limit"));
                request_changed |= ui
                    .add(egui::DragValue::new(&mut self.result_limit).range(50..=2_000))
                    .changed();
                request_changed |= ui
                    .checkbox(
                        &mut self.skip_optional_images,
                        crate::language::text(language, "full_disk_skip_optional"),
                    )
                    .on_hover_text(full_disk_skip_optional_hint(language))
                    .changed();
                egui::ComboBox::from_id_salt("full_disk_large_file_sort")
                    .selected_text(crate::language::text(
                        language,
                        [
                            "full_disk_sort_default",
                            "full_disk_sort_name",
                            "full_disk_sort_size",
                            "full_disk_sort_path",
                        ][self.sort_mode.min(3)],
                    ))
                    .show_ui(ui, |ui| {
                        for (index, key) in [
                            "full_disk_sort_default",
                            "full_disk_sort_name",
                            "full_disk_sort_size",
                            "full_disk_sort_path",
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            ui.selectable_value(
                                &mut self.sort_mode,
                                index,
                                crate::language::text(language, key),
                            );
                        }
                    });
                if ui
                    .button(crate::language::text(language, "full_disk_scan"))
                    .clicked()
                {
                    self.start_scan(language, activity_tasks);
                }
            });
        });
        if self.pending_scan.is_some()
            && ui
                .button(crate::language::text(language, "full_disk_cancel"))
                .clicked()
        {
            self.scan_cancellation.cancel();
        }
        if roots_changed || request_changed {
            self.invalidate_audit();
        }

        if self.pending_scan.is_some() {
            crate::loading(ui, crate::language::text(language, "full_disk_loading"));
        }
        if let Some(summary) = &self.disk_profile_summary {
            ui.small(summary);
        }
        if self.roots.is_empty() {
            ui.colored_label(
                app_material::warning(),
                crate::language::text(language, "full_disk_no_drives"),
            );
        }
        if let Some(error) = &self.scan_error {
            ui.colored_label(app_material::warning(), error);
        }
        if let Some(error) = &self.action_error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(notice) = self.path_action_notice {
            ui.colored_label(
                app_material::success(),
                crate::language::text(language, notice),
            );
        }
        if let Some(result) = &self.action_result {
            let succeeded = result.items.iter().filter(|item| item.succeeded).count();
            ui.colored_label(
                if succeeded == result.items.len() {
                    app_material::success()
                } else {
                    app_material::warning()
                },
                crate::language::text(language, "full_disk_action_summary")
                    .replace("{succeeded}", &succeeded.to_string())
                    .replace("{total}", &result.items.len().to_string()),
            );
            for item in result.items.iter().filter(|item| !item.succeeded).take(5) {
                ui.small(format!("{}: {}", item.path, item.message));
            }
        }

        self.show_audit(ui, theme, language, host_busy);
        self.show_confirmation(ui.ctx(), language, activity_tasks, host_busy);
    }

    pub(super) fn take_history_events(&mut self) -> Vec<(String, String, String)> {
        std::mem::take(&mut self.history_events)
    }

    fn refresh_roots(&mut self) {
        let roots = WindowsDriveRoots.available_roots();
        self.selected_roots
            .retain(|selected| roots.iter().any(|root| root == selected));
        if self.selected_roots.is_empty() {
            if let Some(root) = roots
                .iter()
                .find(|root| root.eq_ignore_ascii_case("C:\\"))
                .or_else(|| roots.first())
            {
                self.selected_roots.insert(root.clone());
            }
        }
        self.roots = roots;
    }

    fn start_scan(
        &mut self,
        language: crate::language::Language,
        activity_tasks: &ActivityTaskHandle,
    ) {
        if self.selected_roots.is_empty() {
            self.scan_error =
                Some(crate::language::text(language, "full_disk_no_selection").to_owned());
            return;
        }
        let Ok(minimum_mib) = self.minimum_mib.trim().parse::<u64>() else {
            self.scan_error =
                Some(crate::language::text(language, "full_disk_invalid_minimum").to_owned());
            return;
        };
        if !(50..=10_240).contains(&minimum_mib) {
            self.scan_error =
                Some(crate::language::text(language, "full_disk_invalid_minimum").to_owned());
            return;
        }

        let request = LargeFileScanRequest {
            minimum_size_bytes: minimum_mib.saturating_mul(1024 * 1024),
            result_limit: self.result_limit.clamp(50, 2_000),
            skip_optional_images: self.skip_optional_images,
        };
        let roots = self.selected_roots.iter().cloned().collect::<Vec<_>>();
        let scanner = Arc::clone(&self.scanner);
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let mut activity = activity_tasks.begin_cancellable(
            crate::language::text(language, "full_disk_activity_title"),
            crate::language::text(language, "full_disk_activity_category"),
            cancellation.clone(),
        );
        activity.progress(
            crate::language::text(language, "full_disk_activity_stage"),
            None,
            None,
            crate::language::text_with_values(
                language,
                "full_disk_activity_started",
                &[("count", roots.len().to_string())],
            ),
        );
        let (sender, receiver) = mpsc::channel();
        let (profile_sender, profile_receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let (worker_counts, profile_summary) = disk_scan_profile_summary(&roots, language);
            let _ = profile_sender.send(profile_summary);
            let activity = std::sync::Mutex::new(activity);
            let audit = scanner.scan_with_worker_counts(
                &roots,
                &request,
                &worker_cancellation,
                &worker_counts,
                &|progress| {
                    let mut activity = activity
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    activity.progress(
                        crate::language::text(language, "full_disk_activity_progress_stage"),
                        Some(progress.entries_scanned),
                        None,
                        crate::language::text_with_values(
                            language,
                            "full_disk_activity_progress_message",
                            &[("count", progress.entries_scanned.to_string())],
                        ),
                    );
                },
            );
            let mut activity = activity
                .into_inner()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let issue_count = audit.scan_errors.len();
            let candidate_count = audit.candidates.len();
            let (status, summary) = if audit.cancelled {
                (
                    app_core::status::OperationStatus::Cancelled,
                    crate::language::text(language, "full_disk_activity_cancelled").to_owned(),
                )
            } else if audit.configuration_error.is_some() {
                (
                    app_core::status::OperationStatus::Failure,
                    crate::language::text(language, "full_disk_activity_failed").to_owned(),
                )
            } else if issue_count > 0 {
                (
                    app_core::status::OperationStatus::Partial,
                    crate::language::text_with_values(
                        language,
                        "full_disk_activity_partial",
                        &[
                            ("candidates", candidate_count.to_string()),
                            ("issues", issue_count.to_string()),
                        ],
                    ),
                )
            } else {
                (
                    app_core::status::OperationStatus::Success,
                    crate::language::text_with_values(
                        language,
                        "full_disk_activity_complete",
                        &[
                            ("candidates", candidate_count.to_string()),
                            ("issues", issue_count.to_string()),
                        ],
                    ),
                )
            };
            activity.progress(
                crate::language::text(language, "full_disk_activity_finished_stage"),
                Some(1),
                Some(1),
                summary.clone(),
            );
            if issue_count > 0 {
                activity.log(crate::language::text_with_values(
                    language,
                    "full_disk_activity_issue_count",
                    &[("count", issue_count.to_string())],
                ));
            }
            activity.finish(status, summary);
            let _ = sender.send(audit);
        });
        self.scan_cancellation = cancellation;
        self.pending_scan = Some(receiver);
        self.pending_disk_profile = Some(profile_receiver);
        self.disk_profile_summary = None;
        self.audit = None;
        self.selected_paths.clear();
        self.scan_error = None;
        self.action_result = None;
        self.action_error = None;
        self.path_action_notice = None;
    }

    fn invalidate_audit(&mut self) {
        if self.pending_scan.is_none() && self.pending_action.is_none() && !self.confirmation_open {
            self.audit = None;
            self.selected_paths.clear();
            self.scan_error = None;
            self.disk_profile_summary = None;
            self.action_result = None;
            self.action_error = None;
        }
    }

    fn show_audit(
        &mut self,
        ui: &mut egui::Ui,
        theme: crate::ThemeMode,
        language: crate::language::Language,
        host_busy: bool,
    ) {
        let Some(audit) = self.audit.as_ref() else {
            return;
        };
        if audit.cancelled {
            ui.colored_label(
                app_material::warning(),
                crate::language::text(language, "full_disk_cancelled"),
            );
            return;
        }
        if !audit.scan_errors.is_empty() {
            let errors_omitted = audit
                .scan_errors
                .iter()
                .any(|error| error == SCAN_ERRORS_OMITTED_MARKER);
            let error_message = if errors_omitted {
                crate::language::text(language, "full_disk_scan_errors_truncated").to_owned()
            } else {
                crate::language::text(language, "full_disk_scan_errors")
                    .replace("{count}", &audit.scan_errors.len().to_string())
            };
            ui.colored_label(app_material::warning(), error_message);
            for error in audit.scan_errors.iter().take(3) {
                ui.small(error);
            }
        }
        ui.label(
            crate::language::text(language, "full_disk_scan_summary")
                .replace("{count}", &audit.candidates.len().to_string()),
        );
        if audit.configuration_error.is_some() {
            return;
        }

        let mut candidates = audit.candidates.clone();
        match self.sort_mode {
            1 => candidates.sort_by_key(|candidate| {
                candidate
                    .path
                    .rsplit(['\\', '/'])
                    .next()
                    .unwrap_or_default()
                    .to_ascii_lowercase()
            }),
            2 => candidates.sort_by_key(|candidate| std::cmp::Reverse(candidate.byte_count)),
            3 => candidates.sort_by_key(|candidate| candidate.path.to_ascii_lowercase()),
            _ => {}
        }
        let all_selected = !candidates.is_empty()
            && candidates
                .iter()
                .all(|candidate| self.selected_paths.contains(&candidate.path));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !host_busy && !self.is_busy() && !candidates.is_empty(),
                    egui::Button::new(crate::language::text(
                        language,
                        if all_selected {
                            "full_disk_clear_selection"
                        } else {
                            "full_disk_select_all"
                        },
                    )),
                )
                .clicked()
            {
                if all_selected {
                    self.selected_paths.clear();
                } else {
                    self.selected_paths = candidates
                        .iter()
                        .map(|candidate| candidate.path.clone())
                        .collect();
                }
            }
            let selected_count = self.selected_paths.len();
            ui.label(
                crate::language::text(language, "full_disk_selected_count")
                    .replace("{count}", &selected_count.to_string()),
            );
            if ui
                .add_enabled(
                    !host_busy && !self.is_busy() && selected_count > 0,
                    egui::Button::new(crate::language::text(language, "full_disk_move_selected")),
                )
                .clicked()
            {
                self.open_confirmation(false);
            }
            if ui
                .add_enabled(
                    !host_busy && !self.is_busy() && selected_count > 0,
                    egui::Button::new(crate::language::text(
                        language,
                        "full_disk_delete_permanently",
                    )),
                )
                .clicked()
            {
                self.open_confirmation(true);
            }
        });

        let selection_enabled = !host_busy && !self.is_busy();
        let mut path_action = None;
        egui::ScrollArea::vertical()
            .id_salt("full_disk_large_file_results")
            .max_height(540.0)
            .show(ui, |ui| {
                for candidate in &candidates {
                    crate::material_card(ui, theme, |ui| {
                        let mut selected = self.selected_paths.contains(&candidate.path);
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    selection_enabled,
                                    egui::Checkbox::new(&mut selected, ""),
                                )
                                .changed()
                            {
                                if selected {
                                    self.selected_paths.insert(candidate.path.clone());
                                } else {
                                    self.selected_paths.remove(&candidate.path);
                                }
                            }
                            ui.strong(format!(
                                "{:.1} MiB",
                                candidate.byte_count as f64 / 1_048_576.0
                            ));
                            if ui
                                .button(crate::language::text(language, "full_disk_copy_path"))
                                .clicked()
                            {
                                ui.ctx().copy_text(candidate.path.clone());
                            }
                        });
                        let path_response = ui.small(&candidate.path);
                        path_response.context_menu(|ui| {
                            if ui
                                .button(crate::language::text(
                                    language,
                                    "cleanup_context_copy_path",
                                ))
                                .clicked()
                            {
                                path_action = Some((
                                    crate::file_context_actions::FileContextAction::Copy,
                                    std::path::PathBuf::from(&candidate.path),
                                ));
                                ui.close();
                            }
                            ui.separator();
                            if ui
                                .add_enabled(
                                    std::path::Path::new(&candidate.path).is_file(),
                                    egui::Button::new(crate::language::text(
                                        language,
                                        "cleanup_context_open_file",
                                    )),
                                )
                                .clicked()
                            {
                                path_action = Some((
                                    crate::file_context_actions::FileContextAction::Open,
                                    std::path::PathBuf::from(&candidate.path),
                                ));
                                ui.close();
                            }
                            if ui
                                .add_enabled(
                                    std::path::Path::new(&candidate.path).exists(),
                                    egui::Button::new(crate::language::text(
                                        language,
                                        "cleanup_context_reveal_path",
                                    )),
                                )
                                .clicked()
                            {
                                path_action = Some((
                                    crate::file_context_actions::FileContextAction::Reveal,
                                    std::path::PathBuf::from(&candidate.path),
                                ));
                                ui.close();
                            }
                        });
                    });
                    ui.add_space(6.0);
                }
            });
        if let Some((action, path)) = path_action {
            match action {
                crate::file_context_actions::FileContextAction::Copy => {
                    ui.ctx().copy_text(path.display().to_string());
                    self.path_action_notice = Some("cleanup_context_copy_succeeded");
                    self.action_error = None;
                }
                action => {
                    self.path_action_notice = None;
                    self.action_error = crate::file_context_actions::execute(action, &path).err();
                }
            }
        }
    }

    fn open_confirmation(&mut self, permanent: bool) {
        if self.audit.is_none() || self.selected_paths.is_empty() {
            return;
        }
        self.confirmation_is_permanent = permanent;
        self.confirmation_candidates = self
            .audit
            .as_ref()
            .into_iter()
            .flat_map(|audit| audit.candidates.iter())
            .filter(|candidate| self.selected_paths.contains(&candidate.path))
            .cloned()
            .collect();
        self.confirmation_phrase.clear();
        self.confirmation_open = true;
    }

    fn show_confirmation(
        &mut self,
        context: &egui::Context,
        language: crate::language::Language,
        activity_tasks: &ActivityTaskHandle,
        host_busy: bool,
    ) {
        if !self.confirmation_open {
            return;
        }
        let permanent = self.confirmation_is_permanent;
        let mut open = self.confirmation_open;
        let mut confirm = false;
        let mut cancel = false;
        egui::Window::new(crate::language::text(language, "full_disk_action_title"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                ui.label(
                    crate::language::text(language, "full_disk_selected_count")
                        .replace("{count}", &self.confirmation_candidates.len().to_string()),
                );
                ui.label(crate::language::text(
                    language,
                    if permanent {
                        "full_disk_permanent_warning"
                    } else {
                        "full_disk_recycle_warning"
                    },
                ));
                if permanent {
                    ui.label(crate::language::text(
                        language,
                        "full_disk_confirmation_phrase",
                    ));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.confirmation_phrase)
                            .hint_text(PERMANENT_DELETE_CONFIRMATION),
                    );
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !host_busy
                                && (!permanent
                                    || self.confirmation_phrase == PERMANENT_DELETE_CONFIRMATION),
                            egui::Button::new(crate::language::text(language, "full_disk_confirm")),
                        )
                        .clicked()
                    {
                        confirm = true;
                    }
                    if ui
                        .button(crate::language::text(language, "full_disk_cancel_action"))
                        .clicked()
                    {
                        cancel = true;
                    }
                });
            });
        self.confirmation_open = open && !cancel && !confirm;
        if !self.confirmation_open {
            self.confirmation_phrase.clear();
        }
        if confirm {
            let candidates = std::mem::take(&mut self.confirmation_candidates);
            self.start_disposition(permanent, candidates, language, activity_tasks);
        } else if cancel || !open {
            self.confirmation_candidates.clear();
        }
    }

    fn start_disposition(
        &mut self,
        permanent: bool,
        candidates: Vec<app_core::cleanup_audit::CleanupCandidate>,
        language: crate::language::Language,
        activity_tasks: &ActivityTaskHandle,
    ) {
        if candidates.is_empty() {
            return;
        }
        let candidate_count = candidates.len();
        let title_key = if permanent {
            "full_disk_activity_delete_title"
        } else {
            "full_disk_activity_recycle_title"
        };
        let mut activity = activity_tasks.begin(
            crate::language::text(language, title_key),
            crate::language::text(language, "full_disk_activity_category"),
        );
        activity.progress(
            crate::language::text(language, "full_disk_activity_disposition_stage"),
            Some(0),
            Some(candidate_count as u64),
            crate::language::text_with_values(
                language,
                "full_disk_activity_disposition_started",
                &[("count", candidate_count.to_string())],
            ),
        );
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = WindowsCleanupExecutor
                .dispose_for_scheduled_task(&candidates, permanent)
                .map_err(|error| error.to_string());
            if let Ok(result) = &result {
                const MAX_ACTIVITY_DETAILS: usize = 40;
                for item in result.items.iter().take(MAX_ACTIVITY_DETAILS) {
                    let outcome = if item.succeeded { "✓" } else { "✗" };
                    activity.log(crate::activity_task_reporter::bounded_activity_detail(
                        &format!("{outcome} {}: {}", item.path, item.message),
                    ));
                }
                if result.items.len() > MAX_ACTIVITY_DETAILS {
                    activity.log(
                        crate::activity_task_reporter::activity_output_truncated_notice(
                            language,
                            result.items.len() - MAX_ACTIVITY_DETAILS,
                        ),
                    );
                }
            } else if let Err(error) = &result {
                activity.log(crate::activity_task_reporter::bounded_activity_detail(
                    error,
                ));
            }
            let (status, summary, completed) = match &result {
                Ok(result) => {
                    let total = result.items.len();
                    let succeeded = result.items.iter().filter(|item| item.succeeded).count();
                    let status = if total > 0 && succeeded == total {
                        app_core::status::OperationStatus::Success
                    } else if succeeded > 0 {
                        app_core::status::OperationStatus::Partial
                    } else {
                        app_core::status::OperationStatus::Failure
                    };
                    let summary_key = match status {
                        app_core::status::OperationStatus::Success => {
                            "full_disk_activity_disposition_complete"
                        }
                        app_core::status::OperationStatus::Partial => {
                            "full_disk_activity_disposition_partial"
                        }
                        _ => "full_disk_activity_disposition_failed",
                    };
                    let summary = if matches!(
                        status,
                        app_core::status::OperationStatus::Success
                            | app_core::status::OperationStatus::Partial
                    ) {
                        crate::language::text_with_values(
                            language,
                            summary_key,
                            &[
                                ("succeeded", succeeded.to_string()),
                                ("total", total.to_string()),
                            ],
                        )
                    } else {
                        crate::language::text(language, summary_key).to_owned()
                    };
                    (status, summary, total.min(candidate_count))
                }
                Err(_) => (
                    app_core::status::OperationStatus::Failure,
                    crate::language::text(language, "full_disk_activity_disposition_failed")
                        .to_owned(),
                    0,
                ),
            };
            activity.progress(
                crate::language::text(language, "full_disk_activity_finished_stage"),
                Some(completed as u64),
                Some(candidate_count as u64),
                summary.clone(),
            );
            activity.finish(status, summary);
            let _ = sender.send(result);
        });
        self.pending_action = Some(receiver);
        self.action_result = None;
        self.action_error = None;
        self.selected_paths.clear();
    }
}

fn full_disk_skip_optional_hint(language: crate::language::Language) -> &'static str {
    match language.effective() {
        crate::language::Language::SimplifiedChinese => {
            "pagefile.sys 和所有 .sys 文件始终跳过；勾选此项还会跳过 hiberfil.sys、swapfile.sys、MEMORY.DMP 及常见虚拟机磁盘镜像（VHD/VHDX、VMDK、VDI、QCOW、OVA 等）。"
        }
        crate::language::Language::TraditionalChinese => {
            "pagefile.sys 和所有 .sys 檔案一律略過；勾選此項還會略過 hiberfil.sys、swapfile.sys、MEMORY.DMP 及常見虛擬機磁碟映像（VHD/VHDX、VMDK、VDI、QCOW、OVA 等）。"
        }
        _ => {
            "pagefile.sys and all .sys files are always skipped. When enabled, this option also skips hiberfil.sys, swapfile.sys, MEMORY.DMP, and common virtual-machine disk images (VHD/VHDX, VMDK, VDI, QCOW, OVA, etc.)."
        }
    }
}

fn disk_scan_profile_summary(
    roots: &[String],
    language: crate::language::Language,
) -> (Vec<usize>, String) {
    use crate::disk_scan_profile::DiskMediaKind;

    let mut worker_counts = Vec::with_capacity(roots.len());
    let mut media_kinds = Vec::new();
    for root in roots {
        let (media_kind, workers) = match crate::disk_scan_profile::profile_for_path(root, false) {
            Ok(profile) => (profile.media_kind, profile.workers),
            Err(_) => (
                DiskMediaKind::Unknown,
                DiskMediaKind::Unknown.worker_count(),
            ),
        };
        worker_counts.push(workers.clamp(1, 24));
        if !media_kinds.contains(&media_kind) {
            media_kinds.push(media_kind);
        }
    }
    let total_workers = worker_counts
        .iter()
        .copied()
        .fold(0usize, usize::saturating_add);
    let workers = worker_counts
        .iter()
        .copied()
        .max()
        .unwrap_or(DiskMediaKind::Unknown.worker_count())
        .max(total_workers)
        .clamp(1, 24);
    let media_type = media_kinds
        .iter()
        .map(|kind| crate::language::text(language, kind.label_key()))
        .collect::<Vec<_>>()
        .join(" / ");
    let media_type = if media_type.is_empty() {
        crate::language::text(language, DiskMediaKind::Unknown.label_key())
    } else {
        &media_type
    };
    let summary = crate::language::text_with_values(
        language,
        "cleanup_disk_profile_summary",
        &[
            ("type", media_type.to_owned()),
            ("workers", workers.to_string()),
        ],
    );
    (worker_counts, summary)
}

impl Drop for FullDiskLargeFilesPanel {
    fn drop(&mut self) {
        self.scan_cancellation.cancel();
    }
}
