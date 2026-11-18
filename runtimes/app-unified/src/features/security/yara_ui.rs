use crate::{loading, material_card, UnifiedApp};
use app_core::yara_maintenance::{YaraMaintenanceResult, YaraMaintenanceStatus};
use app_core::yara_scan::{YaraScanRequest, YaraScanResult, YaraScanStatus};
use eframe::egui;
#[cfg(any(windows, unix))]
use std::sync::mpsc;
use std::sync::mpsc::{Receiver, TryRecvError};
#[cfg(any(windows, unix))]
use std::sync::Arc;

pub struct Operations {
    custom_path: String,
    scan_result: Option<YaraScanResult>,
    scan_error: Option<String>,
    pending_scan: Option<Receiver<Result<YaraScanResult, String>>>,
    pending_scan_cancel: Option<Receiver<Result<(), String>>>,
    maintenance_result: Option<YaraMaintenanceResult>,
    maintenance_error: Option<String>,
    maintenance_label: &'static str,
    pending_maintenance: Option<Receiver<Result<YaraMaintenanceResult, String>>>,
    pending_maintenance_cancel: Option<Receiver<Result<(), String>>>,
    #[cfg(windows)]
    scanner: app_integration::WindowsYaraScanner,
    #[cfg(unix)]
    scanner: crate::posix_yara_scanner::PosixYaraScanner,
    #[cfg(any(windows, unix))]
    maintainer: Arc<dyn app_core::yara_maintenance::YaraMaintainer>,
}

impl Default for Operations {
    fn default() -> Self {
        Self {
            custom_path: String::new(),
            scan_result: None,
            scan_error: None,
            pending_scan: None,
            pending_scan_cancel: None,
            maintenance_result: None,
            maintenance_error: None,
            maintenance_label: "YARA-X",
            pending_maintenance: None,
            pending_maintenance_cancel: None,
            #[cfg(windows)]
            scanner: app_integration::WindowsYaraScanner::default(),
            #[cfg(unix)]
            scanner: crate::posix_yara_scanner::PosixYaraScanner::default(),
            #[cfg(windows)]
            maintainer: Arc::new(app_integration::WindowsYaraMaintainer::default()),
            #[cfg(unix)]
            maintainer: Arc::new(crate::posix_yara_scanner::PosixYaraMaintainer::default()),
        }
    }
}

impl Operations {
    pub(super) fn is_running(&self) -> bool {
        self.pending_scan.is_some()
            || self.pending_scan_cancel.is_some()
            || self.pending_maintenance.is_some()
            || self.pending_maintenance_cancel.is_some()
    }

    fn start_scan(&mut self) {
        if self.is_running() {
            return;
        }
        let custom_path = (!self.custom_path.trim().is_empty()).then(|| self.custom_path.clone());
        let request = YaraScanRequest { custom_path };
        #[cfg(any(windows, unix))]
        {
            use app_core::yara_scan::YaraScanner;
            let scanner = self.scanner.clone();
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let result = scanner.scan(&request).map_err(|error| error.to_string());
                let _ = sender.send(result);
            });
            self.pending_scan = Some(receiver);
            self.scan_result = None;
            self.scan_error = None;
        }
        #[cfg(not(any(windows, unix)))]
        {
            let _ = request;
            self.scan_error = Some("YARA-X scanning is available only on Windows.".to_owned());
        }
    }

    fn start_scan_cancel(&mut self) {
        if self.pending_scan.is_none() || self.pending_scan_cancel.is_some() {
            return;
        }
        #[cfg(any(windows, unix))]
        {
            use app_core::yara_scan::YaraScanner;
            let scanner = self.scanner.clone();
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let result = scanner.cancel_scan().map_err(|error| error.to_string());
                let _ = sender.send(result);
            });
            self.pending_scan_cancel = Some(receiver);
        }
    }

    fn start_maintenance(&mut self, update_runtime: bool) {
        if self.is_running() {
            return;
        }
        #[cfg(any(windows, unix))]
        {
            let maintainer = Arc::clone(&self.maintainer);
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let result = if update_runtime {
                    maintainer.update_runtime()
                } else {
                    maintainer.update_rules()
                }
                .map_err(|error| error.to_string());
                let _ = sender.send(result);
            });
            self.pending_maintenance = Some(receiver);
            self.maintenance_result = None;
            self.maintenance_error = None;
            self.maintenance_label = if update_runtime {
                "YARA-X runtime update"
            } else {
                "YARA-X rules update"
            };
        }
        #[cfg(not(any(windows, unix)))]
        {
            let _ = update_runtime;
            self.maintenance_error =
                Some("YARA-X maintenance is unavailable on this platform.".to_owned());
        }
    }

    fn start_maintenance_cancel(&mut self) {
        if self.pending_maintenance.is_none() || self.pending_maintenance_cancel.is_some() {
            return;
        }
        #[cfg(any(windows, unix))]
        {
            let maintainer = Arc::clone(&self.maintainer);
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let result = maintainer
                    .cancel_update()
                    .map_err(|error| error.to_string());
                let _ = sender.send(result);
            });
            self.pending_maintenance_cancel = Some(receiver);
        }
    }
}

pub(super) fn show(app: &mut UnifiedApp, ui: &mut egui::Ui) {
    let language = app.preferences.language;
    let text = |key| crate::language::text(language, key);
    let can_start = !app.security_operation_running();
    let operations = &mut app.yara_operations;
    ui.heading(text("yara_scan_title"));
    ui.label(text("yara_scan_description"));
    material_card(ui, app.theme, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(text("yara_custom_path"));
            ui.add(egui::TextEdit::singleline(&mut operations.custom_path).desired_width(320.0));
            if ui.button(text("yara_choose_folder")).clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title(text("yara_choose_folder_title"))
                    .pick_folder()
                {
                    operations.custom_path = path.display().to_string();
                }
            }
        });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    can_start && !operations.is_running(),
                    egui::Button::new(text("yara_start_scan")),
                )
                .clicked()
            {
                operations.start_scan();
            }
            if ui
                .add_enabled(
                    operations.pending_scan.is_some() && operations.pending_scan_cancel.is_none(),
                    egui::Button::new(text("yara_cancel_scan")),
                )
                .clicked()
            {
                operations.start_scan_cancel();
            }
        });
        if operations.pending_scan.is_some() {
            loading(ui, text("yara_scanning"));
        }
        if operations.pending_scan_cancel.is_some() {
            loading(ui, text("yara_cancelling_scan"));
        }
        if let Some(error) = &operations.scan_error {
            ui.colored_label(app_material::error(), localize_fixed_error(error, language));
        }
        if let Some(result) = &operations.scan_result {
            let color = match result.status {
                YaraScanStatus::Success => app_material::success(),
                YaraScanStatus::Partial => app_material::warning(),
                YaraScanStatus::Failure | YaraScanStatus::Cancelled => app_material::error(),
            };
            ui.colored_label(color, localize_yara_message(&result.message, language));
            ui.small(
                text("yara_scan_summary")
                    .replace("{status}", yara_scan_status_label(result.status, language))
                    .replace("{engine}", &result.engine_version)
                    .replace("{rules}", &result.rule_commit)
                    .replace("{matches}", &result.match_count.to_string())
                    .replace("{elapsed}", &result.elapsed_milliseconds.to_string())
                    .replace("{exit}", &format!("{:?}", result.exit_code)),
            );
            ui.small(text("yara_target_summary").replace("{path}", &result.target_path));
            if !result.findings.is_empty() {
                egui::ScrollArea::vertical()
                    .max_height(260.0)
                    .show(ui, |ui| {
                        for finding in result.findings.iter().take(300) {
                            ui.colored_label(
                                app_material::warning(),
                                text("yara_finding_summary")
                                    .replace("{rule}", &finding.rule)
                                    .replace("{path}", &finding.path),
                            );
                            if let Some(description) = &finding.description {
                                ui.small(description);
                            }
                        }
                    });
                if result.findings.len() > 300 {
                    ui.small(
                        text("yara_matches_limited")
                            .replace("{total}", &result.findings.len().to_string()),
                    );
                }
            }
            if result.match_count > result.findings.len() {
                ui.small(
                    text("yara_provider_match_count")
                        .replace("{shown}", &result.findings.len().to_string())
                        .replace("{total}", &result.match_count.to_string()),
                );
            }
            if !result.output.trim().is_empty() {
                let output = bounded_output(&result.output, 12_000, language);
                ui.collapsing(text("yara_scan_output"), |ui| ui.monospace(output));
            }
        }
    });

    ui.add_space(12.0);
    material_card(ui, app.theme, |ui| {
        ui.heading(text("yara_maintenance_title"));
        ui.label(text("yara_maintenance_description"));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    cfg!(any(windows, unix)) && can_start && !operations.is_running(),
                    egui::Button::new(text("yara_check_runtime")),
                )
                .clicked()
            {
                operations.start_maintenance(true);
            }
            if ui
                .add_enabled(
                    cfg!(any(windows, unix)) && can_start && !operations.is_running(),
                    egui::Button::new(text("yara_update_rules")),
                )
                .clicked()
            {
                operations.start_maintenance(false);
            }
            if ui
                .add_enabled(
                    cfg!(any(windows, unix))
                        && operations.pending_maintenance.is_some()
                        && operations.pending_maintenance_cancel.is_none(),
                    egui::Button::new(text("yara_cancel_update")),
                )
                .clicked()
            {
                operations.start_maintenance_cancel();
            }
        });
        if operations.pending_maintenance.is_some() {
            loading(
                ui,
                maintenance_loading_label(operations.maintenance_label, language),
            );
        }
        if operations.pending_maintenance_cancel.is_some() {
            loading(ui, text("yara_cancelling_update"));
        }
        if let Some(error) = &operations.maintenance_error {
            ui.colored_label(
                app_material::error(),
                localize_maintenance_error(error, language),
            );
        }
        if let Some(result) = &operations.maintenance_result {
            let color = match result.status {
                YaraMaintenanceStatus::Success => app_material::success(),
                YaraMaintenanceStatus::Partial => app_material::warning(),
                YaraMaintenanceStatus::Failure | YaraMaintenanceStatus::Cancelled => {
                    app_material::error()
                }
            };
            ui.colored_label(color, localize_yara_message(&result.message, language));
            ui.small(
                text("yara_maintenance_summary")
                    .replace(
                        "{status}",
                        yara_maintenance_status_label(result.status, language),
                    )
                    .replace(
                        "{component}",
                        &maintenance_component_label(&result.component, language),
                    )
                    .replace(
                        "{current}",
                        result
                            .current_version
                            .as_deref()
                            .unwrap_or(text("yara_unknown")),
                    )
                    .replace(
                        "{latest}",
                        result
                            .latest_version
                            .as_deref()
                            .unwrap_or(text("yara_unknown")),
                    )
                    .replace("{elapsed}", &result.elapsed_milliseconds.to_string()),
            );
            if let Some(detail) = &result.detail {
                ui.small(detail);
            }
            if !result.output.trim().is_empty() {
                let output = bounded_output(&result.output, 12_000, language);
                ui.collapsing(text("yara_update_output"), |ui| ui.monospace(output));
            }
        }
    });
}

pub(super) fn poll(app: &mut UnifiedApp, context: &egui::Context) {
    let scan_completion = poll_receiver(&app.yara_operations.pending_scan, context);
    if let Some(result) = scan_completion {
        let detail = {
            let operations = &mut app.yara_operations;
            operations.pending_scan = None;
            match result {
                Ok(result) => {
                    let detail = format!(
                        "{} · {} match(es) · {}",
                        result.status.as_str(),
                        result.match_count,
                        result.message
                    );
                    operations.scan_result = Some(result);
                    detail
                }
                Err(error) => {
                    operations.scan_error = Some(error.clone());
                    error
                }
            }
        };
        app.record_automation_action(
            "YARA-X Scan",
            if cfg!(windows) {
                "Windows"
            } else if cfg!(target_os = "macos") {
                "macOS"
            } else {
                "Linux"
            },
            &detail,
        );
    }
    if let Some(result) = poll_receiver(&app.yara_operations.pending_scan_cancel, context) {
        let operations = &mut app.yara_operations;
        operations.pending_scan_cancel = None;
        if let Err(error) = result {
            operations.scan_error = Some(error);
        }
    }
    let maintenance_completion = poll_receiver(&app.yara_operations.pending_maintenance, context);
    if let Some(result) = maintenance_completion {
        let (action, detail) = {
            let operations = &mut app.yara_operations;
            let label = operations.maintenance_label;
            operations.pending_maintenance = None;
            match result {
                Ok(result) => {
                    let detail = format!(
                        "{} · {} · {}",
                        result.status.as_str(),
                        result.component,
                        result.message
                    );
                    operations.maintenance_result = Some(result);
                    (label, detail)
                }
                Err(error) => {
                    operations.maintenance_error = Some(error.clone());
                    (label, error)
                }
            }
        };
        app.record_automation_action(
            action,
            if cfg!(windows) {
                "Windows"
            } else if cfg!(target_os = "macos") {
                "macOS"
            } else {
                "Linux"
            },
            &detail,
        );
    }
    if let Some(result) = poll_receiver(&app.yara_operations.pending_maintenance_cancel, context) {
        let operations = &mut app.yara_operations;
        operations.pending_maintenance_cancel = None;
        if let Err(error) = result {
            operations.maintenance_error = Some(error);
        }
    }
}

fn poll_receiver<T>(
    receiver: &Option<Receiver<Result<T, String>>>,
    context: &egui::Context,
) -> Option<Result<T, String>> {
    match receiver.as_ref().map(Receiver::try_recv) {
        Some(Ok(result)) => Some(result),
        Some(Err(TryRecvError::Disconnected)) => Some(Err(
            "YARA-X background task stopped unexpectedly.".to_owned(),
        )),
        Some(Err(TryRecvError::Empty)) => {
            context.request_repaint_after(std::time::Duration::from_millis(100));
            None
        }
        None => None,
    }
}

fn bounded_output(value: &str, limit: usize, language: crate::language::Language) -> String {
    let mut output = value.chars().take(limit).collect::<String>();
    if value.chars().count() > limit {
        output.push('\n');
        output.push_str(crate::language::text(language, "yara_output_truncated"));
    }
    output
}

fn yara_scan_status_label(
    status: YaraScanStatus,
    language: crate::language::Language,
) -> &'static str {
    let key = match status {
        YaraScanStatus::Success => "yara_status_success",
        YaraScanStatus::Partial => "yara_status_partial",
        YaraScanStatus::Failure => "yara_status_failure",
        YaraScanStatus::Cancelled => "yara_status_cancelled",
    };
    crate::language::text(language, key)
}

fn yara_maintenance_status_label(
    status: YaraMaintenanceStatus,
    language: crate::language::Language,
) -> &'static str {
    let key = match status {
        YaraMaintenanceStatus::Success => "yara_status_success",
        YaraMaintenanceStatus::Partial => "yara_status_partial",
        YaraMaintenanceStatus::Failure => "yara_status_failure",
        YaraMaintenanceStatus::Cancelled => "yara_status_cancelled",
    };
    crate::language::text(language, key)
}

fn maintenance_component_label(component: &str, language: crate::language::Language) -> String {
    let key = match component {
        "YaraXRuntimeUpdate" => Some("yara_component_runtime"),
        "YaraXRulesUpdate" => Some("yara_component_rules"),
        _ => None,
    };
    key.map(|key| crate::language::text(language, key).to_owned())
        .unwrap_or_else(|| component.to_owned())
}

fn maintenance_loading_label(label: &str, language: crate::language::Language) -> &'static str {
    let key = match label {
        "YARA-X runtime update" => "yara_updating_runtime",
        "YARA-X rules update" => "yara_updating_rules",
        _ => "yara_updating_rules",
    };
    crate::language::text(language, key)
}

fn localize_fixed_error(error: &str, language: crate::language::Language) -> &str {
    let key = match error {
        "YARA-X scanning is available only on Windows." => "yara_error_scan_windows_only",
        "YARA-X maintenance is available only on Windows." => "yara_error_maintenance_windows_only",
        "YARA-X background task stopped unexpectedly." => "yara_error_task_stopped",
        "未找到 YARA-X 活动规则库；请提供有效的 databases/yaraX 资源。"
        | "YARA-X 规则目录不可用。"
        | "YARA-X 规则资源不可用。" => "yara_error_rules_unavailable",
        "YARA-X 活动规则库版本格式无效。"
        | "YARA-X 活动规则库清单无效或与当前引擎不匹配。"
        | "YARA-X 编译规则库无法由当前引擎载入。"
        | "YARA-X 编译规则库不包含任何规则。"
        | "YARA-X 编译规则数与活动清单不匹配。" => "yara_error_rules_invalid",
        "YARA-X 规则许可证校验失败。" => "yara_error_rules_license",
        "YARA-X 编译规则库 SHA-256 校验失败。" => "yara_error_rules_integrity",
        _ => return error,
    };
    crate::language::text(language, key)
}

fn localize_maintenance_error(error: &str, language: crate::language::Language) -> String {
    let localized = localize_fixed_error(error, language);
    if localized != error {
        return localized.to_owned();
    }
    if error.contains("YARA-X") || error.contains("ReversingLabs") {
        return crate::language::text(language, "yara_error_maintenance_failed").to_owned();
    }
    error.to_owned()
}

fn localize_yara_message(message: &str, language: crate::language::Language) -> String {
    let key = match message {
        "YARA-X 扫描完成，未发现规则匹配。" => Some("yara_message_scan_success"),
        "YARA-X 扫描未能覆盖全部目标文件或达到安全上限，结果可能不完整。" => {
            Some("yara_message_scan_partial_coverage")
        }
        "YARA-X 扫描超时，结果可能不完整。" => Some("yara_message_scan_timeout"),
        "YARA-X 扫描已取消。" => Some("yara_message_scan_cancelled"),
        "YARA-X Rust 引擎检查已取消。" => Some("yara_message_runtime_cancelled"),
        "YARA-X Rust 引擎已就绪，无需下载或安装独立扫描器。" => {
            Some("yara_message_runtime_ready")
        }
        "YARA-X 规则更新已取消；现有规则库保持不变。" => {
            Some("yara_message_rules_cancelled")
        }
        "YARA-X 规则库已是最新提交。" => Some("yara_message_rules_current"),
        _ => None,
    };
    if let Some(key) = key {
        return crate::language::text(language, key).to_owned();
    }
    if let Some(count) = message
        .strip_prefix("YARA-X 规则匹配 ")
        .and_then(|message| {
            message.strip_suffix(" 个文件/规则组合；仅报告结果，不自动隔离或删除。")
        })
    {
        return crate::language::text(language, "yara_message_scan_matches")
            .replace("{count}", count);
    }
    if let Some(count) = message
        .strip_prefix("YARA-X 规则匹配 ")
        .and_then(|message| {
            message.strip_suffix(" 个文件/规则组合；结果可能不完整，未自动隔离或删除。")
        })
    {
        return crate::language::text(language, "yara_message_scan_partial_matches")
            .replace("{count}", count);
    }
    if let Some(code) = message
        .strip_prefix("YARA-X 扫描失败，退出代码 ")
        .and_then(|message| message.strip_suffix("。"))
    {
        return crate::language::text(language, "yara_message_scan_failure")
            .replace("{code}", code);
    }
    if message.starts_with("YARA-X 规则更新失败，继续使用现有规则库：") {
        return crate::language::text(language, "yara_message_rules_partial_summary").to_owned();
    }
    if let Some(count) = message
        .strip_prefix("ReversingLabs YARA 规则库已校验并更新，共 ")
        .and_then(|message| message.strip_suffix(" 个规则文件。"))
    {
        return crate::language::text(language, "yara_message_rules_updated")
            .replace("{count}", count);
    }
    message.to_owned()
}
