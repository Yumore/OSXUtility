use app_core::drive_roots::DriveRootsProvider;
use app_core::user_data_migration::{
    UserDataMigrationAudit, UserDataMigrationProvider, UserDataMigrationStatus,
};
use app_material::ThemeMode;
use eframe::egui;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

const APPLY_CONFIRMATION: &str = "MOVE-USER-DATA";

pub(super) struct UserDataMigrationPanel {
    provider: Arc<dyn UserDataMigrationProvider>,
    drive_roots_provider: Arc<dyn DriveRootsProvider>,
    drive_roots: Vec<String>,
    target_drive: String,
    confirmation: String,
    audit: Option<UserDataMigrationAudit>,
    receiver: Option<Receiver<Result<UserDataMigrationAudit, String>>>,
    running: bool,
    running_apply: bool,
    entry_preview_pending: bool,
    error: Option<String>,
    history_events: Vec<(bool, bool, usize)>,
}

impl UserDataMigrationPanel {
    pub(super) fn new(
        provider: Arc<dyn UserDataMigrationProvider>,
        drive_roots_provider: Arc<dyn DriveRootsProvider>,
    ) -> Self {
        let mut panel = Self {
            drive_roots: Vec::new(),
            provider,
            drive_roots_provider,
            target_drive: "D:\\".to_owned(),
            confirmation: String::new(),
            audit: None,
            receiver: None,
            running: false,
            running_apply: false,
            entry_preview_pending: false,
            error: None,
            history_events: Vec::new(),
        };
        panel.refresh_drive_roots();
        panel
    }

    pub(super) fn is_busy(&self) -> bool {
        self.running
    }

    pub(super) fn on_entry(&mut self) {
        if self.running {
            return;
        }
        self.refresh_drive_roots();
        self.audit = None;
        self.confirmation.clear();
        self.error = None;
        self.entry_preview_pending = true;
    }

    pub(super) fn take_history_events(
        &mut self,
        language: crate::language::Language,
    ) -> Vec<(String, String, String)> {
        std::mem::take(&mut self.history_events)
            .into_iter()
            .map(|(apply, success, count)| {
                let action_key = if apply {
                    "user_data_history_apply"
                } else {
                    "user_data_history_preview"
                };
                let detail_key = match (apply, success) {
                    (true, true) => "user_data_history_apply_success",
                    (true, false) => "user_data_history_apply_failure",
                    (false, true) => "user_data_history_preview_success",
                    (false, false) => "user_data_history_preview_failure",
                };
                (
                    crate::language::text(language, action_key).to_owned(),
                    crate::language::text(language, "user_data_history_target").to_owned(),
                    crate::language::text(language, detail_key)
                        .replace("{count}", &count.to_string()),
                )
            })
            .collect()
    }

    pub(super) fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
        let received = self.receiver.as_ref().map(|receiver| receiver.try_recv());
        let result = match received {
            Some(Ok(result)) => Some(result),
            Some(Err(TryRecvError::Disconnected)) => Some(Err(crate::language::text(
                language,
                "user_data_worker_stopped",
            )
            .to_owned())),
            Some(Err(TryRecvError::Empty)) | None => None,
        };
        if let Some(result) = result {
            self.receiver = None;
            self.running = false;
            let was_apply = self.running_apply;
            self.running_apply = false;
            match result {
                Ok(audit) => {
                    self.history_events
                        .push((was_apply, true, audit.items.len()));
                    self.audit = Some(audit);
                    self.error = None;
                }
                Err(error) => {
                    self.history_events.push((was_apply, false, 0));
                    self.error = Some(localized_message(language, &error));
                    self.audit = None;
                }
            }
        }
        if self.running {
            context.request_repaint_after(Duration::from_millis(100));
        }
    }

    pub(super) fn render(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        host_busy: bool,
    ) {
        if self.entry_preview_pending && !host_busy && !self.running {
            self.entry_preview_pending = false;
            if self.target_is_known_local() {
                self.start_operation(false, language);
            } else {
                self.error = Some(
                    crate::language::text(language, "user_data_entry_target_required").to_owned(),
                );
            }
        }

        crate::material_card(ui, theme, |ui| {
            ui.label(crate::language::text(language, "user_data_description"));
            ui.colored_label(
                app_material::warning(),
                crate::language::text(language, "user_data_warning"),
            );
        });

        let mut refresh_drives = false;
        let mut start_preview = false;
        let mut start_apply = false;
        let target_before = self.target_drive.clone();
        crate::material_card(ui, theme, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::language::text(language, "user_data_target_drive"));
                let selected_drive = if self.drive_roots.is_empty() {
                    crate::language::text(language, "user_data_no_drives").to_owned()
                } else if self
                    .drive_roots
                    .iter()
                    .any(|root| same_drive(root, &self.target_drive))
                {
                    self.target_drive.clone()
                } else {
                    crate::language::text(language, "user_data_select_drive").to_owned()
                };
                ui.add_enabled_ui(!self.running, |ui| {
                    egui::ComboBox::from_id_salt("unified_user_data_target_drive")
                        .selected_text(selected_drive)
                        .show_ui(ui, |ui| {
                            for root in &self.drive_roots {
                                ui.selectable_value(
                                    &mut self.target_drive,
                                    root.clone(),
                                    root.as_str(),
                                );
                            }
                        });
                });
                let target_response = ui.add_enabled(
                    !self.running,
                    egui::TextEdit::singleline(&mut self.target_drive)
                        .desired_width(105.0)
                        .hint_text(crate::language::text(language, "user_data_target_hint")),
                );
                if !host_busy
                    && !self.running
                    && target_response.lost_focus()
                    && ui.input(|input| input.key_pressed(egui::Key::Enter))
                {
                    start_preview = true;
                }
                if ui
                    .add_enabled(
                        !host_busy && !self.running,
                        egui::Button::new(crate::language::text(
                            language,
                            "user_data_refresh_drives",
                        )),
                    )
                    .clicked()
                {
                    refresh_drives = true;
                }
                if ui
                    .add_enabled(
                        !host_busy && !self.running && !self.target_drive.trim().is_empty(),
                        egui::Button::new(crate::language::text(
                            language,
                            "user_data_preview_button",
                        )),
                    )
                    .clicked()
                {
                    start_preview = true;
                }
            });

            ui.horizontal_wrapped(|ui| {
                ui.label(crate::language::text(
                    language,
                    "user_data_confirmation_label",
                ));
                ui.add_enabled(
                    !host_busy && !self.running,
                    egui::TextEdit::singleline(&mut self.confirmation)
                        .desired_width(210.0)
                        .hint_text(APPLY_CONFIRMATION),
                );
                let preview_matches_target = self.audit.as_ref().is_some_and(|audit| {
                    !audit.apply_requested && same_drive(&audit.target_drive, &self.target_drive)
                });
                if ui
                    .add_enabled(
                        !host_busy
                            && !self.running
                            && preview_matches_target
                            && self.confirmation == APPLY_CONFIRMATION,
                        egui::Button::new(crate::language::text(
                            language,
                            "user_data_apply_button",
                        )),
                    )
                    .clicked()
                {
                    start_apply = true;
                }
            });

            if self.running {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::language::text(
                        language,
                        if self.running_apply {
                            "user_data_apply_running"
                        } else {
                            "user_data_preview_running"
                        },
                    ));
                });
            } else if self.entry_preview_pending && host_busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::language::text(
                        language,
                        "user_data_waiting_for_operations",
                    ));
                });
            }
            if let Some(error) = &self.error {
                ui.colored_label(app_material::error(), error);
            }
        });

        if self.target_drive != target_before {
            self.confirmation.clear();
            self.audit = None;
            self.error = None;
        }
        if refresh_drives {
            self.refresh_drive_roots();
        }
        if start_preview {
            self.start_operation(false, language);
        } else if start_apply {
            self.start_operation(true, language);
        }

        if let Some(audit) = &self.audit {
            crate::material_card(ui, theme, |ui| {
                ui.strong(
                    crate::language::text(
                        language,
                        if audit.apply_requested {
                            "user_data_result_apply"
                        } else {
                            "user_data_result_preview"
                        },
                    )
                    .replace("{target}", &audit.target_drive),
                );
                for item in &audit.items {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        let status_color = match item.status {
                            UserDataMigrationStatus::Success
                            | UserDataMigrationStatus::AlreadyOnTarget => app_material::success(),
                            UserDataMigrationStatus::Partial
                            | UserDataMigrationStatus::Preview
                            | UserDataMigrationStatus::Skipped => app_material::warning(),
                            UserDataMigrationStatus::Failure => app_material::error(),
                        };
                        let heading = format!(
                            "{} · {}",
                            folder_label(language, &item.label),
                            crate::language::text(language, status_key(item.status))
                        );
                        ui.colored_label(status_color, egui::RichText::new(heading).strong());
                        ui.label(format!(
                            "{} · {}",
                            crate::language::text(language, "user_data_source"),
                            item.source_path
                        ));
                        ui.label(format!(
                            "{} · {}",
                            crate::language::text(language, "user_data_destination"),
                            item.target_path
                        ));
                        ui.label(format!(
                            "{} · {} · {}",
                            crate::language::text(language, "user_data_size"),
                            item.byte_count,
                            localized_message(language, &item.message)
                        ));
                    });
                }
            });
        }
    }

    fn refresh_drive_roots(&mut self) {
        self.drive_roots = self.drive_roots_provider.available_roots();
        let system_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_owned());
        self.drive_roots
            .retain(|root| !same_drive(root, &system_drive));
    }

    fn target_is_known_local(&self) -> bool {
        self.drive_roots
            .iter()
            .any(|root| same_drive(root, &self.target_drive))
    }

    fn start_operation(&mut self, apply: bool, language: crate::language::Language) {
        if self.running || self.target_drive.trim().is_empty() {
            return;
        }
        if apply {
            let preview_matches_target = self.audit.as_ref().is_some_and(|audit| {
                !audit.apply_requested && same_drive(&audit.target_drive, &self.target_drive)
            });
            if !preview_matches_target {
                self.error =
                    Some(crate::language::text(language, "user_data_preview_required").to_owned());
                return;
            }
            if self.confirmation != APPLY_CONFIRMATION {
                self.error = Some(
                    crate::language::text(language, "user_data_confirmation_required").to_owned(),
                );
                return;
            }
            self.confirmation.clear();
        }

        let provider = Arc::clone(&self.provider);
        let target_drive = self.target_drive.trim().to_owned();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = provider
                .run(&target_drive, apply)
                .map_err(|error| error.to_string());
            let _ = sender.send(result);
        });
        self.receiver = Some(receiver);
        self.audit = None;
        self.running = true;
        self.running_apply = apply;
        self.error = None;
        self.entry_preview_pending = false;
    }
}

fn same_drive(left: &str, right: &str) -> bool {
    left.trim()
        .trim_matches('"')
        .trim_end_matches(['\\', '/'])
        .eq_ignore_ascii_case(right.trim().trim_matches('"').trim_end_matches(['\\', '/']))
}

fn folder_label(language: crate::language::Language, label: &str) -> String {
    let key = match label {
        "Desktop" => "user_data_folder_desktop",
        "Downloads" => "user_data_folder_downloads",
        "Documents" => "user_data_folder_documents",
        "Favorites" => "user_data_folder_favorites",
        "Pictures" => "user_data_folder_pictures",
        "Music" => "user_data_folder_music",
        "Videos" => "user_data_folder_videos",
        _ => return label.to_owned(),
    };
    crate::language::text(language, key).to_owned()
}

fn status_key(status: UserDataMigrationStatus) -> &'static str {
    match status {
        UserDataMigrationStatus::Preview => "user_data_status_preview",
        UserDataMigrationStatus::AlreadyOnTarget => "user_data_status_already_target",
        UserDataMigrationStatus::Success => "user_data_status_success",
        UserDataMigrationStatus::Partial => "user_data_status_partial",
        UserDataMigrationStatus::Skipped => "user_data_status_skipped",
        UserDataMigrationStatus::Failure => "user_data_status_failure",
    }
}

fn localized_message(language: crate::language::Language, message: &str) -> String {
    if let Some(detail) = message.strip_prefix("目标盘空间不足：需要 ") {
        let (required, available) = detail
            .split_once(" 字节，可用 ")
            .unwrap_or((detail, "未知"));
        let available = available.trim_end_matches(" 字节。");
        return crate::language::text(language, "user_data_error_space_insufficient")
            .replace("{required}", required)
            .replace("{available}", available);
    }
    if let Some(detail) = message.strip_prefix("注册表写入失败：") {
        if let Some((write_error, rollback_error)) = detail.split_once("；恢复原值也失败：")
        {
            return crate::language::text(language, "user_data_error_registry_rollback")
                .replace("{write_error}", &localized_message(language, write_error))
                .replace(
                    "{rollback_error}",
                    &localized_message(language, rollback_error),
                );
        }
    }
    for (prefix, separator, key, first_placeholder, second_placeholder) in [
        (
            "复制目标清单读取失败：",
            "；清理临时目标失败：",
            "user_data_error_target_manifest_cleanup",
            "{read_error}",
            "{cleanup_error}",
        ),
        (
            "复制验证后读取源目录失败，源目录保留：",
            "；清理临时目标失败：",
            "user_data_error_source_recheck_cleanup",
            "{read_error}",
            "{cleanup_error}",
        ),
        (
            "注册表更新失败：",
            "；清理已校验的目标副本失败：",
            "user_data_error_registry_update_cleanup",
            "{registry_error}",
            "{cleanup_error}",
        ),
        (
            "启动 robocopy 失败：",
            "；清理空目标目录失败：",
            "user_data_error_start_copy_cleanup",
            "{start_error}",
            "{cleanup_error}",
        ),
    ] {
        if let Some(detail) = message.strip_prefix(prefix) {
            if let Some((first, second)) = detail.split_once(separator) {
                return crate::language::text(language, key)
                    .replace(first_placeholder, &localized_message(language, first))
                    .replace(second_placeholder, &localized_message(language, second));
            }
        }
    }
    if let Some(detail) = message.strip_prefix("robocopy 复制失败（退出码 ") {
        if let Some(code) = detail.strip_suffix("）；源目录保留。") {
            return crate::language::text(language, "user_data_error_robocopy_copy")
                .replace("{code}", code);
        }
        if let Some((code, cleanup_error)) = detail.split_once("）；源目录保留，临时目标清理失败：")
        {
            return crate::language::text(language, "user_data_error_robocopy_copy_cleanup")
                .replace("{code}", code)
                .replace("{detail}", &localized_message(language, cleanup_error));
        }
    }
    for (prefix, key) in [
        (
            "注册表已指向并验证目标，但清理旧目录链接失败：",
            "user_data_error_old_link_cleanup",
        ),
        (
            "复制后 SHA-256 清单不匹配；源目录保留，临时目标清理失败：",
            "user_data_error_hash_cleanup",
        ),
        (
            "复制期间源文件发生变化，停止迁移；清理临时目标失败：",
            "user_data_error_source_changed_cleanup",
        ),
        ("启动 robocopy 失败：", "user_data_error_start_copy"),
        ("注册表写入失败：", "user_data_error_registry_write"),
        (
            "源目录在切换期间发生变化，源目录已保留；恢复原注册表值失败：",
            "user_data_error_source_changed_registry_restore",
        ),
        ("注册表更新失败：", "user_data_error_registry_update"),
        (
            "切换后无法再次校验源目录，已恢复原注册表值并保留源目录与副本：",
            "user_data_error_source_recheck_registry_restored",
        ),
        (
            "切换后无法再次校验源目录，源目录与副本均已保留；恢复原注册表失败：",
            "user_data_error_source_recheck_restore",
        ),
        ("打开注册表键失败：", "user_data_error_registry_open"),
        ("读取注册表值失败：", "user_data_error_registry_read_value"),
        ("读取注册表数据失败：", "user_data_error_registry_read_data"),
        (
            "创建或打开注册表键失败：",
            "user_data_error_registry_create",
        ),
        ("写入注册表值失败：", "user_data_error_registry_write"),
        ("恢复注册表键失败：", "user_data_error_registry_restore_key"),
        (
            "恢复注册表值失败：",
            "user_data_error_registry_restore_value",
        ),
        ("注册表文本编码无效：", "user_data_error_registry_text"),
        ("注册表值回读验证失败：", "user_data_error_registry_verify"),
        (
            "复制验证后读取源目录失败，源目录保留：",
            "user_data_error_source_recheck",
        ),
    ] {
        if let Some(detail) = message.strip_prefix(prefix) {
            return crate::language::text(language, key)
                .replace("{detail}", &localized_message(language, detail));
        }
    }
    let (key, detail) = match message {
        "Source folder is absent and the destination already exists." => {
            ("user_data_message_source_absent_target_exists", None)
        }
        "Source folder does not exist." => ("user_data_message_source_absent", None),
        "Source already matches the selected destination." => {
            ("user_data_message_already_target", None)
        }
        "Destination already exists; it must be reviewed before migration." => {
            ("user_data_message_destination_exists", None)
        }
        "Would copy, verify, and register this folder after explicit authorization." => {
            ("user_data_message_would_migrate", None)
        }
        "Existing migrated directory was verified and registered." => {
            ("user_data_message_link_verified", None)
        }
        "Existing destination was registered and verified." => {
            ("user_data_message_destination_registered", None)
        }
        "Copied, SHA-256 verified, registered, and removed the original directory." => {
            ("user_data_message_migration_success", None)
        }
        "Source and destination overlap or source is a protected root; migration is blocked." => {
            ("user_data_message_protected_overlap", None)
        }
        "现有目录链接指向其他位置，已保留原状。" => {
            ("user_data_error_link_points_elsewhere", None)
        }
        "源目录已不存在，未执行迁移。" => {
            ("user_data_error_source_disappeared", None)
        }
        "源目录本身是重解析点，为避免跨目录操作已保留原状。" => {
            ("user_data_error_source_reparse", None)
        }
        "源目录包含重解析点，为避免跨目录复制已保留原状。" => {
            ("user_data_error_tree_reparse", None)
        }
        "无法解析目标目录的父目录。" => ("user_data_error_parent_missing", None),
        "复制后 SHA-256 清单不匹配；源目录保留，迁移已停止。" => {
            ("user_data_error_hash_mismatch", None)
        }
        "复制期间源文件发生变化，停止迁移并保留源目录。" => {
            ("user_data_error_source_changed", None)
        }
        "切换期间源目录发生变化，已恢复原注册表值并保留源目录与已验证副本。" => {
            ("user_data_error_source_changed_restored", None)
        }
        "清单中检测到重解析点。" => ("user_data_error_manifest_reparse", None),
        "读取目标盘可用空间失败。" => ("user_data_error_space_read", None),
        "无法读取 Windows 系统目录。" => ("user_data_error_system_root", None),
        "系统未找到 robocopy.exe。" => ("user_data_error_robocopy_missing", None),
        "用户目录迁移目前仅支持 Windows。" => ("user_data_error_windows_only", None),
        "执行用户目录迁移需要以管理员身份运行。" => {
            ("user_data_error_admin_required", None)
        }
        "无法读取当前用户配置目录。" => ("user_data_error_profile_missing", None),
        "无法解析当前用户名。" => ("user_data_error_username_missing", None),
        "目标必须是已就绪的固定盘符，例如 D:\\。" => {
            ("user_data_error_drive_format", None)
        }
        "目标必须是已就绪的固定盘。" => ("user_data_error_drive_unavailable", None),
        "用户目录迁移目标不能是系统盘。" => ("user_data_error_system_drive", None),
        _ if message.starts_with("Could not inspect directory size: ") => (
            "user_data_error_inspect_size",
            Some(message.trim_start_matches("Could not inspect directory size: ")),
        ),
        _ if message.starts_with("目标目录已存在：") => (
            "user_data_error_destination_exists",
            Some(message.trim_start_matches("目标目录已存在：")),
        ),
        _ if message.starts_with("目标盘空间不足：需要 ") => (
            "user_data_error_space_insufficient",
            Some(message.trim_start_matches("目标盘空间不足：需要 ")),
        ),
        _ if message.starts_with("目标路径组件不是目录：") => (
            "user_data_error_target_component",
            Some(message.trim_start_matches("目标路径组件不是目录：")),
        ),
        _ if message.starts_with("目标路径经过重解析点：") => (
            "user_data_error_target_reparse",
            Some(message.trim_start_matches("目标路径经过重解析点：")),
        ),
        _ if message.starts_with("创建目标目录失败或目标已存在：") => (
            "user_data_error_create_destination",
            Some(message.trim_start_matches("创建目标目录失败或目标已存在：")),
        ),
        _ if message.starts_with("目标已复制并验证，注册表已指向目标，但原目录清理失败：") => {
            (
                "user_data_error_source_cleanup",
                Some(
                    message.trim_start_matches(
                        "目标已复制并验证，注册表已指向目标，但原目录清理失败：",
                    ),
                ),
            )
        }
        _ if message.starts_with("无法解析现有用户目录链接：") => (
            "user_data_error_resolve_existing_link",
            Some(message.trim_start_matches("无法解析现有用户目录链接：")),
        ),
        _ if message.starts_with("无法解析用户目录迁移目标：") => (
            "user_data_error_resolve_target",
            Some(message.trim_start_matches("无法解析用户目录迁移目标：")),
        ),
        _ if message.starts_with("读取目录属性失败：") => (
            "user_data_error_attributes",
            Some(message.trim_start_matches("读取目录属性失败：")),
        ),
        _ if message.starts_with("创建目标父目录失败：") => (
            "user_data_error_create_parent",
            Some(message.trim_start_matches("创建目标父目录失败：")),
        ),
        _ if message.starts_with("创建目标目录失败或目标已存在：") => (
            "user_data_error_create_destination",
            Some(message.trim_start_matches("创建目标目录失败或目标已存在：")),
        ),
        _ if message.starts_with("启动 robocopy 失败：") => (
            "user_data_error_start_copy",
            Some(message.trim_start_matches("启动 robocopy 失败：")),
        ),
        _ if message.starts_with("读取源目录失败：") => (
            "user_data_error_read_source",
            Some(message.trim_start_matches("读取源目录失败：")),
        ),
        _ if message.starts_with("读取源目录项失败：") => (
            "user_data_error_read_source_item",
            Some(message.trim_start_matches("读取源目录项失败：")),
        ),
        _ if message.starts_with("读取源目录项类型失败：") => (
            "user_data_error_source_item_type",
            Some(message.trim_start_matches("读取源目录项类型失败：")),
        ),
        _ if message.starts_with("读取清单目录失败：") => (
            "user_data_error_read_manifest",
            Some(message.trim_start_matches("读取清单目录失败：")),
        ),
        _ if message.starts_with("读取清单目录项失败：") => (
            "user_data_error_read_manifest_item",
            Some(message.trim_start_matches("读取清单目录项失败：")),
        ),
        _ if message.starts_with("读取清单项类型失败：") => (
            "user_data_error_manifest_item_type",
            Some(message.trim_start_matches("读取清单项类型失败：")),
        ),
        _ if message.starts_with("生成相对路径失败：") => (
            "user_data_error_relative_path",
            Some(message.trim_start_matches("生成相对路径失败：")),
        ),
        _ if message.starts_with("读取文件大小失败：") => (
            "user_data_error_file_size",
            Some(message.trim_start_matches("读取文件大小失败：")),
        ),
        _ => return message.to_owned(),
    };
    let template = crate::language::text(language, key);
    match detail {
        Some(detail) => template.replace("{detail}", &localized_message(language, detail)),
        None => template.to_owned(),
    }
}
