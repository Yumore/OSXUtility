use crate::activity_task_handle::ActivityTaskHandle;
#[cfg(windows)]
use crate::language;
use crate::language::Language;
use crate::{loading, material_card, UnifiedApp};
#[cfg(windows)]
use app_core::rootkit_detect::run_rootkit_detection;
use app_core::rootkit_detect::{RootkitDetectionResult, RootkitStatus};
#[cfg(windows)]
use app_core::status::OperationStatus;
use eframe::egui;
#[cfg(windows)]
use std::sync::mpsc;
use std::sync::mpsc::{Receiver, TryRecvError};

pub struct Operations {
    result: Option<RootkitDetectionResult>,
    error: Option<String>,
    pending_scan: Option<Receiver<Result<RootkitDetectionResult, String>>>,
    #[cfg(windows)]
    provider: app_platform_windows::WindowsRootkitAudit,
}

impl Default for Operations {
    fn default() -> Self {
        Self {
            result: None,
            error: None,
            pending_scan: None,
            #[cfg(windows)]
            provider: app_platform_windows::WindowsRootkitAudit,
        }
    }
}

impl Operations {
    pub(super) fn is_running(&self) -> bool {
        self.pending_scan.is_some()
    }

    fn start(&mut self, _activity_tasks: &ActivityTaskHandle, _language_id: Language) {
        if self.is_running() {
            return;
        }
        #[cfg(windows)]
        {
            let provider = self.provider;
            let mut activity = _activity_tasks.begin(
                language::text(_language_id, "activity_task_rootkit_audit"),
                language::text(_language_id, "nav_security"),
            );
            activity.progress(
                language::text(_language_id, "activity_task_rootkit_audit_stage"),
                None,
                None,
                language::text(_language_id, "activity_task_rootkit_audit_running"),
            );
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let result = run_rootkit_detection(&provider);
                let status = match result.status {
                    RootkitStatus::Success => OperationStatus::Success,
                    RootkitStatus::Partial => OperationStatus::Partial,
                    RootkitStatus::Failure => OperationStatus::Failure,
                };
                let summary = language::text(_language_id, "activity_task_rootkit_audit_result")
                    .replace(
                        "{status}",
                        rootkit_status_label(result.status, _language_id),
                    )
                    .replace("{checks}", &result.checks.len().to_string())
                    .replace("{findings}", &result.total_findings.to_string());
                activity.finish(status, summary);
                let _ = sender.send(Ok(result));
            });
            self.result = None;
            self.error = None;
            self.pending_scan = Some(receiver);
        }
        #[cfg(not(windows))]
        {
            self.error = Some("The Windows rootkit audit is available only on Windows.".to_owned());
        }
    }
}

pub(super) fn show(app: &mut UnifiedApp, ui: &mut egui::Ui) {
    let language = app.preferences.language;
    let text = |key| crate::language::text(language, key);
    let can_start = !app.security_operation_running();
    let operations = &mut app.rootkit_operations;
    ui.heading(text("rootkit_title"));
    ui.label(text("rootkit_description"));
    ui.small(text("rootkit_runtime_note"));
    material_card(ui, app.theme, |ui| {
        if ui
            .add_enabled(
                can_start && !operations.is_running(),
                egui::Button::new(text("rootkit_start")),
            )
            .clicked()
        {
            operations.start(&app.activity_task_handle, language);
        }
        if operations.is_running() {
            loading(ui, text("rootkit_loading"));
        }
        if let Some(error) = &operations.error {
            ui.colored_label(
                app_material::error(),
                localize_fixed_message(error, language),
            );
        }
        if let Some(result) = &operations.result {
            let color = match result.status {
                RootkitStatus::Success => app_material::success(),
                RootkitStatus::Partial => app_material::warning(),
                RootkitStatus::Failure => app_material::error(),
            };
            ui.colored_label(color, localize_result_message(&result.message, language));
            ui.small(
                text("rootkit_result_summary")
                    .replace("{status}", rootkit_status_label(result.status, language))
                    .replace("{checks}", &result.checks.len().to_string())
                    .replace("{findings}", &result.total_findings.to_string()),
            );
            let mut remaining = 500usize;
            for check in &result.checks {
                let shown = check.findings.len().min(remaining);
                remaining = remaining.saturating_sub(shown);
                ui.collapsing(
                    text("rootkit_check_summary")
                        .replace("{check}", &rootkit_check_label(&check.check, language))
                        .replace("{scanned}", &check.scanned_count.to_string())
                        .replace("{findings}", &check.findings.len().to_string()),
                    |ui| {
                        if let Some(error) = &check.error {
                            ui.colored_label(
                                app_material::warning(),
                                localize_fixed_message(error, language),
                            );
                        }
                        if check.findings.is_empty() {
                            ui.label(if check.available {
                                text("rootkit_no_findings")
                            } else {
                                text("rootkit_check_unavailable")
                            });
                        }
                        for finding in check.findings.iter().take(shown) {
                            let color = if finding.risk_level >= 3 {
                                app_material::error()
                            } else {
                                app_material::warning()
                            };
                            ui.colored_label(
                                color,
                                text("rootkit_finding_summary")
                                    .replace("{risk}", &finding.risk_level.to_string())
                                    .replace(
                                        "{kind}",
                                        &rootkit_finding_kind_label(&finding.kind, language),
                                    )
                                    .replace("{name}", &finding.name),
                            );
                            ui.small(localize_finding_description(&finding.description, language));
                        }
                        if shown < check.findings.len() {
                            ui.small(
                                text("rootkit_check_findings_limited")
                                    .replace("{shown}", &shown.to_string())
                                    .replace("{total}", &check.findings.len().to_string()),
                            );
                        }
                    },
                );
            }
            if result.total_findings > 500 {
                ui.colored_label(
                    app_material::warning(),
                    text("rootkit_total_findings_limited")
                        .replace("{total}", &result.total_findings.to_string()),
                );
            }
        }
    });
}

pub(super) fn poll(app: &mut UnifiedApp, context: &egui::Context) {
    let received = app
        .rootkit_operations
        .pending_scan
        .as_ref()
        .map(Receiver::try_recv);
    match received {
        Some(Ok(result)) => {
            let detail = match result {
                Ok(result) => {
                    let detail = format!("{} · {}", result.status.as_str(), result.message);
                    app.rootkit_operations.result = Some(result);
                    detail
                }
                Err(error) => {
                    app.rootkit_operations.error = Some(error.clone());
                    error
                }
            };
            app.rootkit_operations.pending_scan = None;
            app.record_automation_action("Windows Rootkit Heuristic Audit", "Windows", &detail);
        }
        Some(Err(TryRecvError::Disconnected)) => {
            app.rootkit_operations.pending_scan = None;
            app.rootkit_operations.error =
                Some("Windows rootkit audit task stopped unexpectedly.".to_owned());
            app.record_automation_action(
                "Windows Rootkit Heuristic Audit",
                "Windows",
                "Audit task stopped unexpectedly.",
            );
        }
        Some(Err(TryRecvError::Empty)) => {
            context.request_repaint_after(std::time::Duration::from_millis(100));
        }
        None => {}
    }
}

fn rootkit_status_label(
    status: RootkitStatus,
    language: crate::language::Language,
) -> &'static str {
    let key = match status {
        RootkitStatus::Success => "rootkit_status_success",
        RootkitStatus::Partial => "rootkit_status_partial",
        RootkitStatus::Failure => "rootkit_status_failure",
    };
    crate::language::text(language, key)
}

fn rootkit_check_label(check: &str, language: crate::language::Language) -> String {
    let key = match check {
        "隐藏进程检测" => Some("rootkit_check_hidden_processes"),
        "可疑服务检测" => Some("rootkit_check_services"),
        "启动项检测" => Some("rootkit_check_startup"),
        "Hosts 文件检测" => Some("rootkit_check_hosts"),
        "可疑驱动检测" => Some("rootkit_check_drivers"),
        _ => None,
    };
    key.map(|key| crate::language::text(language, key).to_owned())
        .unwrap_or_else(|| check.to_owned())
}

fn rootkit_finding_kind_label(kind: &str, language: crate::language::Language) -> String {
    let key = match kind {
        "隐藏进程" => Some("rootkit_kind_hidden_process"),
        "可疑服务" => Some("rootkit_kind_suspicious_service"),
        "可疑启动项" => Some("rootkit_kind_suspicious_startup"),
        "Hosts 劫持" => Some("rootkit_kind_hosts_hijack"),
        "可疑驱动" => Some("rootkit_kind_suspicious_driver"),
        _ => None,
    };
    key.map(|key| crate::language::text(language, key).to_owned())
        .unwrap_or_else(|| kind.to_owned())
}

fn localize_result_message(message: &str, language: crate::language::Language) -> &str {
    let key = match message {
        "Rootkit 检查完成，未发现可疑项。" => "rootkit_message_success",
        "Rootkit 检查发现可疑项或部分检查不可用，请逐项核验。" => {
            "rootkit_message_findings"
        }
        "Rootkit 检查部分完成，部分检查不可用。" => "rootkit_message_partial",
        "Rootkit 检查未能完成；所有检查均不可用。" => "rootkit_message_failure",
        _ => return message,
    };
    crate::language::text(language, key)
}

fn localize_fixed_message(message: &str, language: crate::language::Language) -> &str {
    let key = match message {
        "The Windows rootkit audit is available only on Windows." => "rootkit_error_windows_only",
        "Windows rootkit audit task stopped unexpectedly." => "rootkit_error_stopped",
        "Windows Hosts 文件不可用。" => "rootkit_error_hosts_unavailable",
        _ => return message,
    };
    crate::language::text(language, key)
}

fn localize_finding_description(description: &str, language: crate::language::Language) -> String {
    if description == "该进程出现在 WMI 枚举中，但未出现在两次 Toolhelp32 枚举中。"
    {
        return crate::language::text(language, "rootkit_description_hidden_process").to_owned();
    }
    for (prefix, key, placeholder) in [
        (
            "服务路径位于可疑位置：",
            "rootkit_description_suspicious_service",
            "{path}",
        ),
        (
            "Hosts 文件中的可疑条目：",
            "rootkit_description_suspicious_hosts",
            "{path}",
        ),
        (
            "驱动名称包含可疑关键词：",
            "rootkit_description_suspicious_driver",
            "{name}",
        ),
    ] {
        if let Some(value) = description.strip_prefix(prefix) {
            return crate::language::text(language, key).replace(placeholder, value);
        }
    }
    description.to_owned()
}
