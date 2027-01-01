use crate::gui_e2e::{Control, Target};
use crate::{hosts, loading, material_card, platform, UnifiedApp};
use eframe::egui;

impl UnifiedApp {
    pub(super) fn show_hosts(&mut self, ui: &mut egui::Ui) {
        let language = self.preferences.language;
        ui.heading(crate::language::text(language, "hosts_title"));
        ui.label(crate::language::text(language, "hosts_description"));
        let fixture = crate::gui_e2e::sandbox::root();
        let restoring = fixture.is_some_and(|root| root.join("isolated/original.bak").is_file());
        if fixture.is_some() {
            ui.label("Isolated Hosts fixture");
        } else {
            ui.hyperlink(hosts::SOURCE_URL);
        }
        ui.add_space(10.0);
        if fixture.is_none() && !cfg!(windows) && platform::curl_executable().is_none() {
            ui.colored_label(
                app_material::warning(),
                crate::language::text(language, "hosts_install_curl"),
            );
        }
        if ui
            .add_enabled(
                self.pending_hosts_preview.is_none()
                    && self.pending_hosts_apply.is_none()
                    && (fixture.is_some()
                        || cfg!(windows)
                        || platform::curl_executable().is_some()),
                egui::Button::new(if restoring {
                    "Restore isolated backup"
                } else {
                    crate::language::text(language, "hosts_download_preview")
                }),
            )
            .e2e(if restoring {
                Control::PreviewRestore
            } else {
                Control::PreviewHosts
            })
            .clicked()
        {
            self.fetch_hosts_preview();
        }
        if self.pending_hosts_preview.is_some() {
            loading(
                ui,
                crate::language::text(language, "hosts_downloading_preview"),
            );
        }
        if self.pending_hosts_apply.is_some() {
            loading(ui, crate::language::text(language, "hosts_updating"));
        }
        if let Some(result) = &self.hosts_notice {
            match result {
                Ok(message) => {
                    ui.colored_label(
                        app_material::success(),
                        localized_hosts_message(language, message),
                    );
                }
                Err(message) => {
                    ui.colored_label(
                        app_material::error(),
                        localized_hosts_message(language, message),
                    );
                }
            }
        }
        material_card(ui, self.theme, |ui| {
            ui.strong(crate::language::text(language, "hosts_integrity_heading"));
            ui.label(crate::language::text(
                language,
                "hosts_integrity_description",
            ));
            if ui
                .add_enabled(
                    self.pending_hosts_integrity.is_none()
                        && self.pending_hosts_apply.is_none()
                        && self.pending_hosts_preview.is_none()
                        && !self.confirm_hosts_apply,
                    egui::Button::new(crate::language::text(language, "hosts_check_integrity")),
                )
                .e2e(Control::InspectHosts)
                .clicked()
            {
                self.start_hosts_integrity_check();
            }
            if self.pending_hosts_integrity.is_some() {
                loading(
                    ui,
                    crate::language::text(language, "hosts_checking_integrity"),
                );
            }
            if let Some(error) = &self.hosts_integrity_error {
                ui.colored_label(
                    app_material::error(),
                    localized_hosts_message(language, error),
                );
            }
            if let Some(report) = &self.hosts_integrity_report {
                let color = match report.status {
                    hosts::IntegrityStatus::Intact => app_material::success(),
                    hosts::IntegrityStatus::NotManaged => app_material::primary(),
                    hosts::IntegrityStatus::Changed
                    | hosts::IntegrityStatus::InvalidMarkers
                    | hosts::IntegrityStatus::MissingFingerprint => app_material::warning(),
                };
                ui.colored_label(
                    color,
                    localized_hosts_integrity_status(language, report.status),
                );
                ui.small(format!(
                    "{}{}",
                    crate::language::text(language, "hosts_file_prefix"),
                    report.hosts_path
                ));
            }
        });
        ui.add_space(8.0);
        let Some(preview) = &self.hosts_preview else {
            return;
        };
        let applied = preview.applied.len();
        let conflicts = preview.conflicts.len();
        let replaced = preview.replaced.len();
        ui.add_space(12.0);
        material_card(ui, self.theme, |ui| {
            ui.strong(crate::language::text(language, "hosts_proposed_change"));
            ui.label(
                crate::language::text(language, "hosts_preview_summary")
                    .replace("{applied}", &applied.to_string())
                    .replace("{conflicts}", &conflicts.to_string())
                    .replace("{replaced}", &replaced.to_string()),
            );
            ui.small(format!(
                "{}{}",
                crate::language::text(language, "hosts_target_prefix"),
                preview.hosts_path
            ));
            ui.small(format!(
                "{}{}",
                crate::language::text(language, "hosts_source_hash_prefix"),
                preview.source_hash
            ));
            if !preview.conflicts.is_empty() {
                ui.colored_label(
                    app_material::warning(),
                    crate::language::text(language, "hosts_conflicts_warning"),
                );
                for conflict in preview.conflicts.iter().take(10) {
                    ui.small(
                        crate::language::text(language, "hosts_conflict_row")
                            .replace("{hostname}", &conflict.hostname)
                            .replace("{existing}", &conflict.existing_address)
                            .replace("{proposed}", &conflict.proposed_address),
                    );
                }
            }
        });
        ui.add_space(8.0);
        if fixture.is_none() && cfg!(target_os = "linux") && platform::pkexec_executable().is_none()
        {
            ui.label(crate::language::text(language, "hosts_install_pkexec"));
        } else if ui
            .add_enabled(
                (applied > 0 || replaced > 0)
                    && self.pending_hosts_apply.is_none()
                    && self.pending_hosts_integrity.is_none()
                    && self.pending_hosts_preview.is_none(),
                egui::Button::new(crate::language::text(language, "hosts_apply_mappings")),
            )
            .e2e(if restoring {
                Control::ReviewRestore
            } else {
                Control::ReviewHosts
            })
            .clicked()
        {
            self.confirm_hosts_apply = true;
        }
        ui.add_space(8.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            for entry in preview.applied.iter().take(500) {
                ui.monospace(format!("{} {}", entry.address, entry.hostname));
            }
            if applied > 500 {
                ui.label(
                    crate::language::text(language, "hosts_showing_first_mappings")
                        .replace("{count}", &applied.to_string()),
                );
            }
        });
    }

    pub(super) fn show_hosts_confirmation(&mut self, context: &egui::Context) {
        if !self.confirm_hosts_apply {
            return;
        }
        let language = self.preferences.language;
        let restoring = crate::gui_e2e::sandbox::root().is_some()
            && self
                .hosts_preview
                .as_ref()
                .is_some_and(|p| p.source_entries.is_empty());
        let mut open = true;
        egui::Window::new(crate::language::text(language, "hosts_confirm_title"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(context, |ui| {
                if let Some(preview) = &self.hosts_preview {
                    ui.label(
                        crate::language::text(language, "hosts_confirm_question")
                            .replace("{count}", &preview.applied.len().to_string())
                            .replace("{path}", &preview.hosts_path),
                    );
                }
                ui.label(crate::language::text(language, "hosts_confirm_note"));
                ui.horizontal(|ui| {
                    if ui
                        .button(crate::language::text(language, "cancel"))
                        .e2e(Control::CancelHosts)
                        .clicked()
                    {
                        self.confirm_hosts_apply = false;
                    }
                    if ui
                        .add_enabled(
                            self.pending_hosts_integrity.is_none(),
                            egui::Button::new(crate::language::text(language, "hosts_apply")),
                        )
                        .e2e(if restoring {
                            Control::ConfirmRestore
                        } else {
                            Control::ConfirmHosts
                        })
                        .clicked()
                    {
                        self.apply_hosts_preview();
                        self.confirm_hosts_apply = false;
                    }
                });
            });
        if !open {
            self.confirm_hosts_apply = false;
        }
    }
}

fn localized_hosts_integrity_status(
    language: crate::language::Language,
    status: hosts::IntegrityStatus,
) -> &'static str {
    let key = match status {
        hosts::IntegrityStatus::NotManaged => "hosts_integrity_not_managed",
        hosts::IntegrityStatus::InvalidMarkers => "hosts_integrity_invalid_markers",
        hosts::IntegrityStatus::MissingFingerprint => "hosts_integrity_missing_fingerprint",
        hosts::IntegrityStatus::Intact => "hosts_integrity_intact",
        hosts::IntegrityStatus::Changed => "hosts_integrity_changed",
    };
    crate::language::text(language, key)
}

fn localized_hosts_message(language: crate::language::Language, message: &str) -> String {
    let exact_messages = [
        (
            "Hosts preview stopped unexpectedly.",
            "hosts_error_preview_stopped",
        ),
        (
            "Hosts integrity check stopped unexpectedly.",
            "hosts_error_integrity_stopped",
        ),
        (
            "Hosts update stopped unexpectedly.",
            "hosts_error_update_stopped",
        ),
        (
            "curl is required to download Hosts mappings.",
            "hosts_error_curl_required",
        ),
        (
            "Hosts writes are unavailable on this platform.",
            "hosts_error_write_unavailable",
        ),
        (
            "Hosts source exceeds 1 MiB.",
            "hosts_error_source_too_large",
        ),
        (
            "Hosts source is not valid UTF-8.",
            "hosts_error_source_encoding",
        ),
        (
            "Current Hosts file is not valid UTF-8.",
            "hosts_error_file_encoding",
        ),
        (
            "Updated Hosts file would exceed 1 MiB.",
            "hosts_error_result_too_large",
        ),
        (
            "Hosts source has missing or duplicate managed block markers.",
            "hosts_error_source_markers",
        ),
        (
            "Hosts source contains mappings outside the managed block.",
            "hosts_error_source_outside_block",
        ),
        (
            "Hosts path is not a regular file of at most 1 MiB.",
            "hosts_error_path_invalid",
        ),
        ("Hosts file exceeds 1 MiB.", "hosts_error_file_too_large"),
        (
            "Saved Hosts integrity fingerprint is invalid.",
            "hosts_error_fingerprint_invalid",
        ),
        (
            "Hosts integrity state is not a small regular file.",
            "hosts_error_integrity_state_invalid",
        ),
        (
            "Updated Hosts file has invalid managed block markers.",
            "hosts_error_result_markers",
        ),
        (
            "Home directory unavailable.",
            "hosts_error_home_unavailable",
        ),
        (
            "User config directory unavailable.",
            "hosts_error_config_unavailable",
        ),
        (
            "Hosts integrity state is unavailable on this platform.",
            "hosts_error_integrity_unavailable",
        ),
        (
            "pkexec is required for Linux Hosts writes.",
            "hosts_error_pkexec_required",
        ),
        (
            "Hosts path changed; generate a new preview.",
            "hosts_error_path_changed",
        ),
        (
            "Hosts content changed since preview; generate a new preview.",
            "hosts_error_content_changed",
        ),
        (
            "Hosts preview no longer matches its source mappings.",
            "hosts_error_preview_stale",
        ),
        (
            "预览中的系统 Hosts 路径已失效，请重新生成预览。",
            "hosts_error_system_path_stale",
        ),
        (
            "Hosts 文件在预览后发生变化，请重新生成预览。",
            "hosts_error_file_changed",
        ),
        (
            "Hosts 文件在写入前发生变化，请重新生成预览。",
            "hosts_error_file_changed_before_write",
        ),
        (
            "预览数据校验失败，已停止写入。",
            "hosts_error_preview_data_invalid",
        ),
        (
            "预览内容与当前 Hosts 文件或来源映射不一致，请重新生成预览。",
            "hosts_error_preview_mismatch",
        ),
        (
            "Hosts 备份校验失败，已停止写入并保留备份文件。",
            "hosts_error_backup_verify",
        ),
        (
            "Hosts 已更新，DNS 缓存已刷新。",
            "hosts_notice_dns_refreshed",
        ),
        ("Hosts 更新已取消。", "hosts_error_update_cancelled"),
        (
            "写入系统 Hosts 需要管理员权限，请以管理员身份重新运行主程序。",
            "hosts_error_admin_required",
        ),
        ("Hosts 来源超过 1 MiB。", "hosts_error_source_too_large"),
        ("Hosts 来源包含控制字符。", "hosts_error_control_characters"),
        (
            "Hosts 来源中没有有效映射。",
            "hosts_error_no_valid_mappings",
        ),
        ("Hosts 更新条目数量无效。", "hosts_error_entry_count"),
        (
            "Hosts 来源超过 5000 个域名条目。",
            "hosts_error_entry_limit",
        ),
        (
            "Hosts 管理标记存在嵌套，已停止更新。",
            "hosts_error_nested_markers",
        ),
        (
            "Hosts 管理标记起止不配对，已停止更新。",
            "hosts_error_unpaired_markers",
        ),
        (
            "Hosts 管理标记缺少结束行，已停止更新。",
            "hosts_error_missing_end_marker",
        ),
        (
            "Hosts 来源必须是有效 UTF-8 文本。",
            "hosts_error_source_encoding",
        ),
        ("Hosts 更新请求条目数量无效。", "hosts_error_entry_count"),
        ("Hosts 更新请求超过 1 MiB。", "hosts_error_source_too_large"),
        (
            "Hosts 更新请求包含重复映射。",
            "hosts_error_duplicate_mappings",
        ),
        (
            "本机 Hosts 文件超过 1 MiB，已停止读取。",
            "hosts_error_file_too_large",
        ),
        (
            "写入后校验失败：原始 Hosts 内容已恢复。",
            "hosts_error_write_restored",
        ),
    ];
    if let Some((_, key)) = exact_messages
        .iter()
        .find(|(candidate, _)| *candidate == message)
    {
        return crate::language::text(language, key).to_owned();
    }

    if let Some((detail, backup)) = message.rsplit_once(" Backup: ") {
        return format!(
            "{} {}{}",
            localized_hosts_message(language, detail),
            crate::language::text(language, "hosts_notice_backup_prefix"),
            backup
        );
    }
    if let Some((detail, backup)) = message.rsplit_once(" 原始备份：") {
        return format!(
            "{} {}{}",
            localized_hosts_message(language, detail),
            crate::language::text(language, "hosts_notice_backup_prefix"),
            backup.trim_end_matches('.')
        );
    }
    if let Some((detail, error)) = message.split_once(" 操作已完成，但日志报告写入失败：")
    {
        return format!(
            "{}{}{}",
            localized_hosts_message(language, detail),
            crate::language::text(language, "hosts_notice_report_failed_prefix"),
            error
        );
    }
    if let Some(detail) = message.strip_prefix("Hosts 来源中域名 ") {
        if let Some((hostname, ip)) = detail.split_once(" 对应多个 IP。") {
            return crate::language::text(language, "hosts_error_conflicting_domain")
                .replace("{hostname}", hostname)
                .replace("{ip}", ip);
        }
    }

    let prefixes = [
        (
            "Could not download Hosts source: ",
            "hosts_error_download_prefix",
        ),
        (
            "Hosts download failed: ",
            "hosts_error_download_status_prefix",
        ),
        (
            "Could not read Hosts integrity state: ",
            "hosts_error_read_integrity_prefix",
        ),
        (
            "Could not inspect Hosts integrity state: ",
            "hosts_error_inspect_integrity_prefix",
        ),
        (
            "Could not create Hosts integrity state directory: ",
            "hosts_error_create_integrity_directory_prefix",
        ),
        (
            "Could not create Hosts integrity state: ",
            "hosts_error_create_integrity_prefix",
        ),
        (
            "Could not write Hosts integrity state: ",
            "hosts_error_write_integrity_prefix",
        ),
        (
            "Could not activate Hosts integrity state: ",
            "hosts_error_activate_integrity_prefix",
        ),
        (
            "Could not clear Hosts integrity state: ",
            "hosts_error_clear_integrity_prefix",
        ),
        (
            "Could not create Hosts backup directory: ",
            "hosts_error_backup_directory_prefix",
        ),
        (
            "Could not request administrator access: ",
            "hosts_error_admin_access_prefix",
        ),
        (
            "Could not save the managed block fingerprint: ",
            "hosts_error_save_fingerprint_prefix",
        ),
        ("规范化项目目录失败：", "hosts_error_normalize_root_prefix"),
        (
            "读取 downloads 目录失败：",
            "hosts_error_read_downloads_prefix",
        ),
        (
            "读取当前目录失败：",
            "hosts_error_read_current_directory_prefix",
        ),
        (
            "读取系统 Hosts 文件属性失败：",
            "hosts_error_read_file_metadata_prefix",
        ),
        (
            "读取系统 Hosts 文件失败：",
            "hosts_error_read_system_hosts_prefix",
        ),
        (
            "Hosts 来源包含无效条目：",
            "hosts_error_invalid_mapping_prefix",
        ),
        ("Hosts 来源包含无效 IP：", "hosts_error_invalid_ip_prefix"),
        (
            "Hosts 映射 IP 无效：",
            "hosts_error_mapping_invalid_ip_prefix",
        ),
        ("写入后校验失败：", "hosts_error_verify_write_prefix"),
        (
            "创建 Hosts 备份目录失败：",
            "hosts_error_backup_directory_prefix",
        ),
        ("创建 Hosts 备份失败：", "hosts_error_create_backup_prefix"),
        (
            "Hosts 更新已取消，尚未写入系统文件。",
            "hosts_error_update_cancelled",
        ),
        ("原始备份：", "hosts_notice_backup_prefix"),
        ("Backup: ", "hosts_notice_backup_prefix"),
    ];
    for (prefix, key) in prefixes {
        if let Some(detail) = message.strip_prefix(prefix) {
            return format!(
                "{}{}",
                crate::language::text(language, key),
                localized_hosts_message(language, detail)
            );
        }
    }
    for (prefix, key) in [
        ("Could not inspect ", "hosts_error_inspect_prefix"),
        ("Could not read ", "hosts_error_read_prefix"),
        ("Could not create ", "hosts_error_create_path_prefix"),
        ("Could not write ", "hosts_error_write_path_prefix"),
    ] {
        if let Some(detail) = message.strip_prefix(prefix) {
            let (path, error) = detail.split_once(": ").unwrap_or((detail, ""));
            return format!(
                "{}{}",
                crate::language::text(language, key).replace("{path}", path),
                error
            );
        }
    }
    if let Some(detail) = message.strip_prefix("Hosts 已更新，但 DNS 缓存刷新失败（退出码 ")
    {
        if let Some((status, trailing)) = detail.split_once("）。") {
            return crate::language::text(language, "hosts_notice_dns_refresh_exit")
                .replace("{status}", status)
                + trailing;
        }
    }
    if let Some(detail) = message.strip_prefix("Hosts 已更新，但无法启动 DNS 缓存刷新命令：")
    {
        return format!(
            "{}{}",
            crate::language::text(language, "hosts_notice_dns_refresh_command"),
            detail
        );
    }
    if message == "Hosts updated and DNS refreshed. "
        || message.starts_with("Hosts updated and DNS refreshed.")
    {
        let detail = message
            .strip_prefix("Hosts updated and DNS refreshed.")
            .unwrap_or("");
        return format!(
            "{}{}",
            crate::language::text(language, "hosts_notice_dns_refreshed"),
            localized_hosts_message(language, detail.trim_start())
        );
    }
    if message.starts_with("Hosts updated, but DNS refresh may have failed.") {
        let detail = message
            .strip_prefix("Hosts updated, but DNS refresh may have failed.")
            .unwrap_or("");
        return format!(
            "{}{}",
            crate::language::text(language, "hosts_notice_dns_refresh_failed"),
            localized_hosts_message(language, detail.trim_start())
        );
    }
    if message.starts_with("Hosts write did not complete.") {
        let detail = message
            .strip_prefix("Hosts write did not complete.")
            .unwrap_or("");
        return format!(
            "{}{}",
            crate::language::text(language, "hosts_error_write_incomplete"),
            localized_hosts_message(language, detail.trim_start())
        );
    }
    message.to_owned()
}
