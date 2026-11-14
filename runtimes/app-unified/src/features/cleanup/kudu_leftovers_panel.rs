use crate::{language::Language, material_card};
use app_core::kudu_leftovers::{
    KuduLeftoverItem, KuduLeftoversCleanResult, KuduLeftoversCleaner, KuduLeftoversScanResult,
    KuduLeftoversScanner,
};
use app_material::ThemeMode;
use eframe::egui;
use std::collections::BTreeSet;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Operation {
    Scan,
    Clean,
}

enum WorkerMessage {
    Scan(Result<KuduLeftoversScanResult, String>),
    Clean(Result<KuduLeftoversCleanResult, String>),
}

/// Reviews and safely recycles candidate directories left by uninstalled software.
pub(super) struct KuduLeftoversPanel {
    scanner: Arc<dyn KuduLeftoversScanner>,
    cleaner: Arc<dyn KuduLeftoversCleaner>,
    scan: Option<KuduLeftoversScanResult>,
    selected_ids: BTreeSet<String>,
    confirmation_open: bool,
    result: Option<KuduLeftoversCleanResult>,
    error: Option<String>,
    operation: Option<Operation>,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
}

impl KuduLeftoversPanel {
    pub(super) fn new(
        scanner: Arc<dyn KuduLeftoversScanner>,
        cleaner: Arc<dyn KuduLeftoversCleaner>,
    ) -> Self {
        Self {
            scanner,
            cleaner,
            scan: None,
            selected_ids: BTreeSet::new(),
            confirmation_open: false,
            result: None,
            error: None,
            operation: None,
            receiver: None,
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.operation.is_some()
    }

    pub(super) fn refresh_on_entry(&mut self) {
        if !self.is_busy() {
            self.start_scan();
        }
    }

    pub(super) fn poll(&mut self, context: &egui::Context) {
        self.poll_worker();
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        host_busy: bool,
    ) {
        self.poll(ui.ctx());
        material_card(ui, theme, |ui| {
            let text = |key| crate::language::text(language, key);
            ui.label(text("leftovers_intro"));
            ui.colored_label(app_material::warning(), text("leftovers_safety"));

            let controls_busy = self.is_busy() || host_busy || self.confirmation_open;
            ui.horizontal(|ui| {
                let label = if self.scan.is_some() {
                    text("leftovers_rescan")
                } else {
                    text("leftovers_scan")
                };
                if ui
                    .add_enabled(!controls_busy, egui::Button::new(label))
                    .clicked()
                {
                    self.start_scan();
                }
                if let Some(scan) = &self.scan {
                    ui.label(render_leftovers_template(
                        text("leftovers_candidate_total"),
                        &[
                            ("count", &scan.total_items.to_string()),
                            ("size", &format_size(scan.total_size)),
                        ],
                    ));
                }
                if !self.selected_ids.is_empty() {
                    ui.label(render_leftovers_template(
                        text("leftovers_selected_count"),
                        &[("count", &self.selected_ids.len().to_string())],
                    ));
                }
            });

            if let Some(operation) = self.operation {
                crate::loading(
                    ui,
                    match operation {
                        Operation::Scan => text("leftovers_activity_scan"),
                        Operation::Clean => text("leftovers_activity_clean"),
                    },
                );
            }

            if let Some(error) = &self.error {
                ui.colored_label(
                    app_material::error(),
                    localize_leftovers_message(language, error),
                );
            }

            if let Some(scan) = self.scan.clone() {
                if scan.results.is_empty() {
                    ui.label(text("leftovers_no_candidates"));
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("kudu_leftovers_candidates")
                        .max_height(420.0)
                        .show(ui, |ui| {
                            for category in &scan.results {
                                ui.separator();
                                ui.strong(render_leftovers_template(
                                    text("leftovers_category_summary"),
                                    &[
                                        (
                                            "category",
                                            leftover_target_label(language, &category.subcategory),
                                        ),
                                        ("count", &category.items.len().to_string()),
                                        ("size", &format_size(category.total_size)),
                                    ],
                                ));
                                for item in &category.items {
                                    self.render_candidate(ui, language, item, controls_busy);
                                }
                            }
                        });
                }

                if !self.selected_ids.is_empty() {
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(
                                !controls_busy,
                                egui::Button::new(text("leftovers_clear_selection")),
                            )
                            .clicked()
                        {
                            self.selected_ids.clear();
                        }
                        if ui
                            .add_enabled(
                                !controls_busy && self.selected_count(&scan) > 0,
                                egui::Button::new(text("leftovers_review_selected")),
                            )
                            .clicked()
                        {
                            self.confirmation_open = true;
                        }
                    });
                }
            }

            if let Some(result) = &self.result {
                ui.separator();
                ui.strong(render_leftovers_template(
                    text("leftovers_clean_result"),
                    &[
                        ("processed", &result.files_deleted.to_string()),
                        ("skipped", &result.files_skipped.to_string()),
                        ("size", &format_size(result.total_cleaned)),
                    ],
                ));
                if result.needs_elevation {
                    ui.colored_label(app_material::warning(), text("leftovers_needs_elevation"));
                }
                for item_error in &result.errors {
                    ui.colored_label(
                        app_material::error(),
                        render_leftovers_template(
                            text("leftovers_item_error"),
                            &[
                                ("path", &item_error.path),
                                (
                                    "reason",
                                    &localize_leftovers_message(language, &item_error.reason),
                                ),
                            ],
                        ),
                    );
                }
            }
        });
        self.show_confirmation(ui.ctx(), language, host_busy);
    }

    fn render_candidate(
        &mut self,
        ui: &mut egui::Ui,
        language: Language,
        item: &KuduLeftoverItem,
        busy: bool,
    ) {
        let mut selected = self.selected_ids.contains(&item.id);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!busy, egui::Checkbox::new(&mut selected, ""))
                .changed()
            {
                if selected {
                    self.selected_ids.insert(item.id.clone());
                } else {
                    self.selected_ids.remove(&item.id);
                }
                self.result = None;
                self.error = None;
            }
            ui.vertical(|ui| {
                ui.strong(render_leftovers_template(
                    crate::language::text(language, "leftovers_candidate_summary"),
                    &[
                        (
                            "category",
                            leftover_target_label(language, &item.subcategory),
                        ),
                        ("size", &format_size(item.size)),
                    ],
                ));
                ui.label(render_leftovers_template(
                    crate::language::text(language, "leftovers_path"),
                    &[("path", &item.path)],
                ));
                ui.small(render_leftovers_template(
                    crate::language::text(language, "leftovers_modified"),
                    &[(
                        "time",
                        &format_unix_milliseconds(item.last_modified, language),
                    )],
                ));
            });
        });
    }

    fn show_confirmation(&mut self, context: &egui::Context, language: Language, host_busy: bool) {
        if !self.confirmation_open {
            return;
        }
        let selected = self
            .scan
            .as_ref()
            .map(|scan| selected_items(scan, &self.selected_ids))
            .unwrap_or_default();
        let selected_size = selected
            .iter()
            .fold(0_u64, |sum, item| sum.saturating_add(item.size));
        let mut open = self.confirmation_open;
        let mut cancel = false;
        let mut confirm = false;
        egui::Window::new(crate::language::text(
            language,
            "leftovers_confirmation_title",
        ))
        .collapsible(false)
        .resizable(true)
        .open(&mut open)
        .show(context, |ui| {
            ui.label(render_leftovers_template(
                crate::language::text(language, "leftovers_confirmation_summary"),
                &[
                    ("count", &selected.len().to_string()),
                    ("size", &format_size(selected_size)),
                ],
            ));
            egui::ScrollArea::vertical()
                .id_salt("kudu_leftovers_confirmation_paths")
                .max_height(260.0)
                .show(ui, |ui| {
                    for item in &selected {
                        ui.label(&item.path);
                    }
                });
            ui.colored_label(
                app_material::warning(),
                crate::language::text(language, "leftovers_confirmation_safety"),
            );
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !host_busy && !self.is_busy() && !selected.is_empty(),
                        egui::Button::new(crate::language::text(language, "leftovers_move_to_bin")),
                    )
                    .clicked()
                {
                    confirm = true;
                }
                if ui
                    .button(crate::language::text(language, "leftovers_back"))
                    .clicked()
                {
                    cancel = true;
                }
            });
        });
        self.confirmation_open = open && !cancel && !confirm;
        if confirm {
            self.start_clean();
        }
    }

    fn selected_count(&self, scan: &KuduLeftoversScanResult) -> usize {
        selected_items(scan, &self.selected_ids).len()
    }

    fn start_scan(&mut self) {
        if self.is_busy() {
            return;
        }
        let scanner = Arc::clone(&self.scanner);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(WorkerMessage::Scan(scanner.scan()));
        });
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Scan);
        self.scan = None;
        self.selected_ids.clear();
        self.confirmation_open = false;
        self.result = None;
        self.error = None;
    }

    fn start_clean(&mut self) {
        if self.is_busy() {
            return;
        }
        let Some(scan) = self.scan.as_ref() else {
            self.error =
                Some("No valid scan result is available. Scan again before cleanup.".to_owned());
            return;
        };
        if scan.session_id.trim().is_empty() {
            self.error = Some("The scan session expired. Scan again before cleanup.".to_owned());
            self.scan = None;
            self.selected_ids.clear();
            return;
        }
        let items = selected_items(scan, &self.selected_ids);
        if items.is_empty() {
            self.error = Some("Select at least one candidate directory first.".to_owned());
            return;
        }
        let scan_id = scan.session_id.clone();
        let paths: Vec<String> = items.into_iter().map(|item| item.path.clone()).collect();
        let cleaner = Arc::clone(&self.cleaner);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(WorkerMessage::Clean(
                cleaner.clean_selected_paths(&scan_id, &paths),
            ));
        });
        self.receiver = Some(receiver);
        self.operation = Some(Operation::Clean);
        self.error = None;
        self.result = None;
    }

    fn poll_worker(&mut self) {
        let received = self.receiver.as_ref().map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(WorkerMessage::Scan(Ok(scan)))) => {
                self.receiver = None;
                self.operation = None;
                self.selected_ids.clear();
                if scan.session_id.trim().is_empty() {
                    self.scan = None;
                    self.error = Some("The scanner returned no valid session ID. These candidates cannot be safely changed.".to_owned());
                } else {
                    self.scan = Some(scan);
                    self.error = None;
                }
            }
            Some(Ok(WorkerMessage::Scan(Err(error)))) => {
                self.receiver = None;
                self.operation = None;
                self.scan = None;
                self.selected_ids.clear();
                self.error = Some(error);
            }
            Some(Ok(WorkerMessage::Clean(Ok(result)))) => {
                self.receiver = None;
                self.operation = None;
                self.scan = None;
                self.selected_ids.clear();
                self.confirmation_open = false;
                self.result = Some(result);
            }
            Some(Ok(WorkerMessage::Clean(Err(error)))) => {
                self.receiver = None;
                self.operation = None;
                self.scan = None;
                self.selected_ids.clear();
                self.confirmation_open = false;
                self.error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                let error = match self.operation {
                    Some(Operation::Scan) => "The uninstall-leftovers scan stopped unexpectedly.",
                    Some(Operation::Clean) => {
                        "The uninstall-leftovers cleanup stopped unexpectedly."
                    }
                    None => return,
                };
                self.receiver = None;
                self.operation = None;
                self.scan = None;
                self.selected_ids.clear();
                self.confirmation_open = false;
                self.error = Some(error.to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
    }
}

fn leftovers_text(language: Language, key: &str) -> &'static str {
    crate::language::text(language, key)
}

fn render_leftovers_template(template: &str, values: &[(&str, &str)]) -> String {
    let mut output = String::with_capacity(template.len());
    let mut remaining = template;
    while let Some(start) = remaining.find('{') {
        output.push_str(&remaining[..start]);
        let Some(end) = remaining[start + 1..].find('}') else {
            output.push_str(&remaining[start..]);
            return output;
        };
        let key_end = start + 1 + end;
        let key = &remaining[start + 1..key_end];
        if let Some((_, value)) = values.iter().find(|(name, _)| *name == key) {
            output.push_str(value);
        } else {
            output.push_str(&remaining[start..=key_end]);
        }
        remaining = &remaining[key_end + 1..];
    }
    output.push_str(remaining);
    output
}

fn leftover_target_label(language: Language, target: &str) -> &str {
    leftovers_text(
        language,
        match target {
            "AppData Local" => "leftovers_target_appdata_local",
            "AppData Roaming" => "leftovers_target_appdata_roaming",
            "Program Files" => "leftovers_target_program_files",
            "Program Files (x86)" => "leftovers_target_program_files_x86",
            "ProgramData" => "leftovers_target_program_data",
            _ => return target,
        },
    )
}

fn localize_leftovers_message(language: Language, message: &str) -> String {
    let text = |key| leftovers_text(language, key);
    if let Some(localized) = localize_leftover_process_hint(language, message) {
        return localized;
    }
    for (separator, _) in message.match_indices('；').rev() {
        let (base, hint_with_separator) = message.split_at(separator);
        let hint = &hint_with_separator['；'.len_utf8()..];
        if let Some(localized_hint) = localize_leftover_process_hint(language, hint) {
            return format!(
                "{}；{}",
                localize_leftovers_message(language, base),
                localized_hint
            );
        }
    }
    for (original, key) in [
        ("The scanner returned no valid session ID. These candidates cannot be safely changed.", "leftovers_error_invalid_session_result"),
        ("The uninstall-leftovers scan stopped unexpectedly.", "leftovers_error_scan_worker"),
        ("The uninstall-leftovers cleanup stopped unexpectedly.", "leftovers_error_clean_worker"),
        ("No valid scan result is available. Scan again before cleanup.", "leftovers_error_no_scan"),
        ("The scan session expired. Scan again before cleanup.", "leftovers_error_scan_expired"),
        ("Select at least one candidate directory first.", "leftovers_error_empty_selection"),
        ("Selected paths are not present in the current safe leftover scan. Run leftovers scan --json and review the paths again.", "leftovers_error_stale_selection"),
        ("Kudu uninstall leftovers scan is only available on Windows.", "leftovers_error_windows_only"),
        ("Kudu uninstall leftovers cleanup is only available on Windows.", "leftovers_error_windows_only"),
        ("Kudu 卸载残留扫描会话无效。", "leftovers_error_invalid_session"),
        ("Kudu 卸载残留路径选择无效或超过 300 项安全上限。", "leftovers_error_invalid_selection"),
        ("Kudu 卸载残留选择必须是完整的绝对路径。", "leftovers_error_absolute_paths"),
        ("Kudu 卸载残留选择包含重复或仅大小写不同的路径；请重新扫描并逐项选择。", "leftovers_error_duplicate_paths"),
        ("Kudu 卸载残留扫描状态锁已损坏。", "leftovers_error_state_lock"),
        ("卸载残留扫描会话已过期，请重新扫描。", "leftovers_error_scan_expired"),
        ("扫描结果含有仅大小写不同或重复的路径；为防止清理错选，已拒绝本次处置，请重新扫描。", "leftovers_error_duplicate_results"),
        ("残留缓存树内容、时效或受保护存档状态已变化。", "leftovers_error_tree_changed"),
        ("卸载残留扫描已达到安全预算。", "leftovers_error_scan_budget"),
        ("已安装程序清单为空，已停止卸载残留扫描。", "leftovers_error_empty_inventory"),
        ("没有可用于证明软件所有权的已安装程序记录，已停止扫描。", "leftovers_error_no_owner_records"),
        ("运行进程路径清单为空，已停止卸载残留扫描。", "leftovers_error_empty_process_paths"),
        ("无法定位当前用户目录，已停止卸载残留扫描。", "leftovers_error_missing_user_folder"),
        ("卸载残留扫描目录必须使用绝对路径。", "leftovers_error_scan_root_absolute"),
        ("未设置 APPDATA，无法定位 Kudu owner 历史。", "leftovers_error_missing_appdata"),
        ("Kudu owner 历史目录不在当前用户 APPDATA 下。", "leftovers_error_owner_history_outside_appdata"),
        ("Kudu leftover-owners.json 不是受支持的普通文件或超过 8 MiB。", "leftovers_error_owner_file_type"),
        ("Kudu leftover-owners.json 超过 8 MiB，已停止扫描。", "leftovers_error_owner_file_too_large_scan"),
        ("Kudu leftover-owners.json 条目或字段超过安全限制，已停止扫描。", "leftovers_error_owner_fields_scan"),
        ("Kudu owner 历史路径缺少父目录。", "leftovers_error_owner_parent_missing"),
        ("Kudu owner 历史条目或字段超过安全限制，未写入。", "leftovers_error_owner_fields_write"),
        ("Kudu leftover-owners.json 超过 8 MiB，未写入。", "leftovers_error_owner_file_too_large_write"),
        ("未设置 APPDATA，无法创建 Kudu owner 历史目录。", "leftovers_error_missing_appdata_create"),
        ("APPDATA 必须是绝对路径，无法创建 Kudu owner 历史目录。", "leftovers_error_appdata_absolute_create"),
        ("拒绝在 APPDATA 之外创建 Kudu owner 历史目录。", "leftovers_error_appdata_escape_create"),
        ("APPDATA 不是普通目录，拒绝创建 Kudu owner 历史。", "leftovers_error_appdata_type_create"),
        ("Kudu owner 历史目录包含不安全路径组件。", "leftovers_error_owner_unsafe_component"),
        ("Kudu owner 历史目录包含重解析点。", "leftovers_error_owner_reparse"),
        ("新建的 Kudu owner 历史目录不是普通目录。", "leftovers_error_owner_created_type"),
        ("未设置 APPDATA，无法读取 Kudu owner 历史目录。", "leftovers_error_missing_appdata_read"),
        ("APPDATA 必须是绝对路径，无法读取 Kudu owner 历史目录。", "leftovers_error_appdata_absolute_read"),
        ("拒绝读取 APPDATA 之外的 Kudu owner 历史目录。", "leftovers_error_appdata_escape_read"),
        ("APPDATA 不是普通目录，拒绝读取 Kudu owner 历史。", "leftovers_error_appdata_type_read"),
        ("Kudu leftover-owners.json 不是普通文件，拒绝覆盖。", "leftovers_error_owner_file_overwrite"),
        ("Kudu owner 历史父目录发生变化，拒绝原子替换。", "leftovers_error_owner_parent_changed"),
        ("候选没有有效的父目录。", "leftovers_error_candidate_parent"),
        ("清理暂存路径已存在，已跳过。", "leftovers_error_staging_exists"),
        ("候选文件身份已变化，请重新扫描。", "leftovers_error_identity_changed"),
        ("暂存后候选文件身份发生变化。", "leftovers_error_identity_changed_staged"),
        ("候选已恢复原路径。", "leftovers_error_candidate_restored"),
        ("候选已被排除规则保护。", "leftovers_error_candidate_excluded"),
        ("候选已变为重解析点，已跳过。", "leftovers_error_candidate_reparse"),
        ("候选修改时间已变化，请重新扫描。", "leftovers_error_candidate_modified"),
        ("候选大小或最近修改保护状态已变化。", "leftovers_error_candidate_size_or_age"),
        ("候选已不是普通文件或目录。", "leftovers_error_candidate_type"),
        ("候选目录最近有变化，已保留。", "leftovers_error_candidate_recent"),
        ("候选目录内容已变化，请重新扫描。", "leftovers_error_candidate_tree_changed"),
        ("候选目录超出扫描边界或包含排除路径。", "leftovers_error_candidate_boundary"),
        ("候选目录包含受保护的 Windows 事件日志。", "leftovers_error_protected_event_logs"),
        ("候选目录包含排除路径。", "leftovers_error_candidate_contains_excluded"),
        ("候选目录包含重解析点，已跳过。", "leftovers_error_candidate_contains_reparse"),
        ("候选目录包含近期文件或特殊文件。", "leftovers_error_candidate_recent_or_special"),
        ("未能定位到占用进程；请手动关闭占用程序后重新扫描", "leftovers_error_process_unknown"),
        ("占用进程列表持续变化；请手动关闭占用程序后重新扫描", "leftovers_error_process_list_changed"),
    ] {
        if message == original {
            return text(key).to_owned();
        }
    }

    for (prefix, key) in [
        (
            "扫描候选缺少稳定文件身份：",
            "leftovers_error_missing_identity",
        ),
        ("读取已安装程序清单失败：", "leftovers_error_read_inventory"),
        ("读取运行进程路径失败：", "leftovers_error_read_processes"),
        (
            "读取 Kudu owner 历史失败：",
            "leftovers_error_read_owner_history",
        ),
        (
            "打开 Kudu owner 历史失败：",
            "leftovers_error_open_owner_history",
        ),
        (
            "Kudu leftover-owners.json JSON 无效：",
            "leftovers_error_owner_json",
        ),
        (
            "序列化 Kudu owner 历史失败：",
            "leftovers_error_serialize_owner_history",
        ),
        (
            "创建 Kudu owner 历史目录失败：",
            "leftovers_error_create_owner_directory",
        ),
        (
            "检查 Kudu owner 历史目录失败：",
            "leftovers_error_check_owner_directory",
        ),
        (
            "检查 Kudu owner 历史目标失败：",
            "leftovers_error_check_owner_target",
        ),
        (
            "创建 Kudu owner 历史临时文件失败：",
            "leftovers_error_create_owner_temp",
        ),
        (
            "写入 Kudu owner 历史临时文件失败：",
            "leftovers_error_write_owner_temp",
        ),
        (
            "同步 Kudu owner 历史临时文件失败：",
            "leftovers_error_sync_owner_temp",
        ),
        (
            "原子替换 Kudu owner 历史失败：",
            "leftovers_error_replace_owner_history",
        ),
        ("暂存候选失败：", "leftovers_error_stage_candidate"),
        ("读取候选状态失败：", "leftovers_error_read_candidate"),
        (
            "解析 Kudu 清理保护规则失败：",
            "leftovers_error_parse_cleaner_rules",
        ),
        (
            "读取候选目录失败：",
            "leftovers_error_read_candidate_directory",
        ),
        (
            "枚举候选目录失败：",
            "leftovers_error_enumerate_candidate_directory",
        ),
        (
            "读取候选内容失败：",
            "leftovers_error_read_candidate_content",
        ),
    ] {
        if let Some(detail) = message.strip_prefix(prefix) {
            return render_leftovers_template(text(key), &[("detail", detail)]);
        }
    }

    if let Some(rest) = message.strip_prefix("无法验证 ") {
        if let Some((root, detail)) = rest.split_once(" 根目录：") {
            return render_leftovers_template(
                text("leftovers_error_verify_root"),
                &[
                    ("root", leftover_target_label(language, root)),
                    ("detail", detail),
                ],
            );
        }
        if let Some(root) = rest.strip_suffix(" 根目录是否为普通目录。") {
            return render_leftovers_template(
                text("leftovers_error_verify_root_type"),
                &[("root", leftover_target_label(language, root))],
            );
        }
    }
    for (prefix, key) in [("枚举 ", "leftovers_error_enumerate_root")] {
        if let Some(rest) = message.strip_prefix(prefix) {
            if let Some((root, detail)) = rest.split_once(" 根目录失败：") {
                return render_leftovers_template(
                    text(key),
                    &[
                        ("root", leftover_target_label(language, root)),
                        ("detail", detail),
                    ],
                );
            }
            if let Some((root, detail)) = rest.split_once(" 根目录项目失败：") {
                return render_leftovers_template(
                    text("leftovers_error_enumerate_root_entries"),
                    &[
                        ("root", leftover_target_label(language, root)),
                        ("detail", detail),
                    ],
                );
            }
        }
    }
    if let Some(rest) = message.strip_prefix("读取扫描路径失败 ") {
        if let Some((path, detail)) = rest.split_once("：") {
            return render_leftovers_template(
                text("leftovers_error_read_scan_path"),
                &[("path", path), ("detail", detail)],
            );
        }
    }
    if let Some(path) = message.strip_prefix("扫描路径是重解析点或文件身份不可用：")
    {
        return render_leftovers_template(
            text("leftovers_error_reparse_scan_path"),
            &[("path", path)],
        );
    }
    if let Some(rest) = message.strip_prefix("已安装程序清单不完整（") {
        if let Some((read_errors, rest)) = rest.split_once(" 项读取错误，") {
            if let Some((omitted, _)) = rest.split_once(" 项被省略），已停止扫描以避免误报。")
            {
                return render_leftovers_template(
                    text("leftovers_error_incomplete_inventory"),
                    &[("errors", read_errors), ("omitted", omitted)],
                );
            }
        }
    }
    if let Some(rest) = message.strip_prefix("卸载残留扫描超过 ") {
        if let Some(count) =
            rest.strip_suffix(" 项目录/文件安全上限，未更新 owner 历史；请缩小系统目录后重试。")
        {
            return render_leftovers_template(
                text("leftovers_error_scan_entry_limit"),
                &[("count", count)],
            );
        }
        if let Some(seconds) = rest.strip_suffix(" 秒时限，未更新 owner 历史；请稍后重试。")
        {
            return render_leftovers_template(
                text("leftovers_error_scan_time_limit"),
                &[("seconds", seconds)],
            );
        }
    }
    if let Some(code) = message
        .strip_prefix("移入回收站失败，Windows 错误代码 ")
        .and_then(|value| value.strip_suffix("。"))
    {
        return render_leftovers_template(text("leftovers_error_recycle_code"), &[("code", code)]);
    }
    if let Some(reason) = message.strip_suffix(" 暂存候选已不存在，请检查回收站和原路径。")
    {
        return render_leftovers_template(
            text("leftovers_error_restore_missing"),
            &[("reason", &localize_leftovers_message(language, reason))],
        );
    }
    if let Some((reason, path)) = message.split_once(" 无法覆盖已出现的原路径；请手动检查：")
    {
        return render_leftovers_template(
            text("leftovers_error_restore_conflict"),
            &[
                ("reason", &localize_leftovers_message(language, reason)),
                ("path", path),
            ],
        );
    }
    if let Some(rest) = message.strip_suffix(" 候选已恢复原路径。") {
        return render_leftovers_template(
            text("leftovers_error_restored_reason"),
            &[("reason", &localize_leftovers_message(language, rest))],
        );
    }
    if let Some((reason, rest)) = message.split_once(" 自动恢复失败（") {
        if let Some((detail, path)) = rest.split_once("）；请检查：") {
            return render_leftovers_template(
                text("leftovers_error_restore_failed"),
                &[
                    ("reason", &localize_leftovers_message(language, reason)),
                    ("detail", detail),
                    ("path", path),
                ],
            );
        }
    }

    let shared = crate::downloads_review::localize_downloads_message(language, message);
    if shared != message {
        return shared;
    }
    message.to_owned()
}

fn localize_leftover_process_hint(language: Language, message: &str) -> Option<String> {
    let text = |key| leftovers_text(language, key);
    if message == "未能定位到占用进程；请手动关闭占用程序后重新扫描" {
        return Some(text("leftovers_error_process_unknown").to_owned());
    }
    if message == "占用进程列表持续变化；请手动关闭占用程序后重新扫描" {
        return Some(text("leftovers_error_process_list_changed").to_owned());
    }
    if let Some(rest) = message.strip_prefix("检测到至少 ") {
        if let Some(count) =
            rest.strip_suffix(" 个相关进程，超过显示上限；请手动关闭占用程序后重新扫描")
        {
            return Some(render_leftovers_template(
                text("leftovers_error_process_count"),
                &[("count", count)],
            ));
        }
    }
    let rest = message.strip_prefix("检测到占用该文件的进程：")?;
    let names = rest.strip_suffix("。请手动关闭后重新扫描；本工具不会结束这些进程")?;
    if let Some((names, remaining)) = names
        .split_once("，另有 ")
        .and_then(|(names, remaining)| remaining.strip_suffix(" 个进程未显示").map(|n| (names, n)))
    {
        return Some(render_leftovers_template(
            text("leftovers_error_process_names_more"),
            &[("names", names), ("remaining", remaining)],
        ));
    }
    Some(render_leftovers_template(
        text("leftovers_error_process_names"),
        &[("names", names)],
    ))
}

fn selected_items<'a>(
    scan: &'a KuduLeftoversScanResult,
    selected_ids: &BTreeSet<String>,
) -> Vec<&'a KuduLeftoverItem> {
    scan.results
        .iter()
        .flat_map(|category| &category.items)
        .filter(|item| selected_ids.contains(&item.id))
        .collect()
}

fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", bytes, UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

fn format_unix_milliseconds(milliseconds: u64, language: Language) -> String {
    const DAY_SECONDS: i64 = 86_400;
    let timestamp_seconds = milliseconds / 1_000;
    let Ok(timestamp_seconds) = i64::try_from(timestamp_seconds) else {
        return render_leftovers_template(
            leftovers_text(language, "leftovers_unix_milliseconds"),
            &[("value", &milliseconds.to_string())],
        );
    };
    let days = timestamp_seconds.div_euclid(DAY_SECONDS);
    let seconds_of_day = timestamp_seconds.rem_euclid(DAY_SECONDS);
    let shifted_days = days.saturating_add(719_468);
    let era = if shifted_days >= 0 {
        shifted_days
    } else {
        shifted_days.saturating_sub(146_096)
    }
    .div_euclid(146_097);
    let day_of_era = shifted_days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += if month <= 2 { 1 } else { 0 };
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC",
        seconds_of_day / 3_600,
        (seconds_of_day % 3_600) / 60,
        seconds_of_day % 60
    )
}
