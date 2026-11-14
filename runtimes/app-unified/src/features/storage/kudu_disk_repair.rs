use app_core::kudu_disk_repair::{
    DiskRepairProgress, DiskRepairResult, DiskRepairTool, KuduDiskRepairProvider,
};
use app_material::ThemeMode;
use eframe::egui;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default)]
struct Preflight {
    dism_available: bool,
    sfc_available: bool,
    chkdsk_available: bool,
    elevated: bool,
    system_root_available: bool,
}

pub(super) struct KuduDiskRepairPanel {
    provider: Arc<dyn KuduDiskRepairProvider>,
    preflight: Option<Preflight>,
    preflight_started: bool,
    selected_tool: Option<DiskRepairTool>,
    confirmed: bool,
    running: bool,
    progress: Option<DiskRepairProgress>,
    results: BTreeMap<DiskRepairTool, DiskRepairResult>,
    result_receiver: Option<Receiver<Result<DiskRepairResult, String>>>,
    progress_receiver: Option<Receiver<DiskRepairProgress>>,
    show_log: BTreeSet<DiskRepairTool>,
}

impl KuduDiskRepairPanel {
    pub(super) fn new(provider: Arc<dyn KuduDiskRepairProvider>) -> Self {
        Self {
            provider,
            preflight: None,
            preflight_started: false,
            selected_tool: None,
            confirmed: false,
            running: false,
            progress: None,
            results: BTreeMap::new(),
            result_receiver: None,
            progress_receiver: None,
            show_log: BTreeSet::new(),
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.running
    }

    pub(super) fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
        if let Some(receiver) = &self.progress_receiver {
            while let Ok(progress) = receiver.try_recv() {
                self.progress = Some(progress);
            }
        }

        let received = self.result_receiver.as_ref().map(Receiver::try_recv);
        match received {
            Some(Ok(Ok(result))) => {
                self.result_receiver = None;
                self.progress_receiver = None;
                self.running = false;
                self.selected_tool = None;
                self.confirmed = false;
                self.progress = None;
                self.results.insert(result.tool, result);
            }
            Some(Ok(Err(error))) => {
                let tool = self.selected_tool.unwrap_or(DiskRepairTool::Sfc);
                self.finish_with_error(tool, localized_provider_error(language, &error));
            }
            Some(Err(TryRecvError::Disconnected)) => {
                let tool = self.selected_tool.unwrap_or(DiskRepairTool::Sfc);
                self.finish_with_error(
                    tool,
                    crate::language::text(language, "disk_repair_error_worker").to_owned(),
                );
            }
            Some(Err(TryRecvError::Empty)) | None => {}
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
        if !self.preflight_started && !host_busy {
            self.refresh_preflight();
            self.preflight_started = true;
        }

        crate::material_card(ui, theme, |ui| {
            ui.label(crate::language::text(language, "disk_repair_description"));
        });

        let mut refresh_preflight = false;
        crate::material_card(ui, theme, |ui| {
            ui.horizontal(|ui| {
                ui.strong(crate::language::text(
                    language,
                    "disk_repair_preflight_title",
                ));
                if ui
                    .add_enabled(
                        !host_busy && !self.running,
                        egui::Button::new(crate::language::text(
                            language,
                            "disk_repair_refresh_preflight",
                        )),
                    )
                    .clicked()
                {
                    refresh_preflight = true;
                }
            });
            if let Some(preflight) = self.preflight {
                ui.horizontal_wrapped(|ui| {
                    for (tool, available) in [
                        (DiskRepairTool::Dism, preflight.dism_available),
                        (DiskRepairTool::Sfc, preflight.sfc_available),
                        (DiskRepairTool::Chkdsk, preflight.chkdsk_available),
                    ] {
                        ui.label(format!(
                            "{} · {}",
                            tool.label(),
                            crate::language::text(
                                language,
                                if available {
                                    "disk_repair_available"
                                } else {
                                    "disk_repair_not_found"
                                },
                            )
                        ));
                    }
                    ui.label(crate::language::text(
                        language,
                        if preflight.elevated {
                            "disk_repair_admin_enabled"
                        } else {
                            "disk_repair_admin_disabled"
                        },
                    ));
                    if !preflight.system_root_available {
                        ui.colored_label(
                            app_material::warning(),
                            crate::language::text(language, "disk_repair_system_root_missing"),
                        );
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::language::text(
                        language,
                        "disk_repair_preflight_waiting",
                    ));
                });
            }
        });
        if refresh_preflight {
            self.refresh_preflight();
            self.preflight_started = true;
        }

        for tool in [
            DiskRepairTool::Dism,
            DiskRepairTool::Sfc,
            DiskRepairTool::Chkdsk,
        ] {
            self.render_tool(ui, theme, language, tool, host_busy);
        }
    }

    fn render_tool(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        tool: DiskRepairTool,
        host_busy: bool,
    ) {
        let result = self.results.get(&tool).cloned();
        let progress = self
            .progress
            .as_ref()
            .filter(|progress| progress.tool == tool)
            .cloned();
        let expanded = self.show_log.contains(&tool);
        let selected = self.selected_tool == Some(tool);
        let mut start_clicked = false;
        let mut confirm_value = self.confirmed;
        let mut confirm_clicked = false;
        let mut cancel_clicked = false;
        let mut toggle_log = false;

        crate::material_card(ui, theme, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading(tool.label());
                if ui
                    .add_enabled(
                        !host_busy && !self.running && self.selected_tool.is_none(),
                        egui::Button::new(
                            crate::language::text(language, "disk_repair_run_tool")
                                .replace("{tool}", tool.label()),
                        ),
                    )
                    .clicked()
                {
                    start_clicked = true;
                }
                if let Some(result) = &result {
                    let color = if result.success {
                        app_material::success()
                    } else if result.needs_admin {
                        app_material::warning()
                    } else {
                        app_material::error()
                    };
                    ui.colored_label(color, localized_result_summary(language, &result.summary));
                    if result.requires_reboot {
                        ui.colored_label(
                            app_material::warning(),
                            crate::language::text(language, "disk_repair_reboot_recommended"),
                        );
                    }
                }
            });

            if let Some(progress) = &progress {
                if progress.percent < 0 {
                    ui.colored_label(
                        app_material::error(),
                        localized_progress_message(language, &progress.message),
                    );
                } else {
                    ui.label(localized_progress_message(language, &progress.message));
                    ui.add(
                        egui::ProgressBar::new((progress.percent as f32 / 100.0).clamp(0.0, 1.0))
                            .text(format!("{}%", progress.percent)),
                    );
                }
            }

            if let Some(result) = &result {
                if !result.log.is_empty() {
                    if ui
                        .small_button(crate::language::text(
                            language,
                            if expanded {
                                "disk_repair_hide_log"
                            } else {
                                "disk_repair_view_log"
                            },
                        ))
                        .clicked()
                    {
                        toggle_log = true;
                    }
                    if expanded {
                        egui::ScrollArea::vertical()
                            .max_height(160.0)
                            .show(ui, |ui| ui.monospace(&result.log));
                    }
                }
            }

            if selected && !self.running {
                ui.separator();
                ui.colored_label(
                    app_material::warning(),
                    crate::language::text(language, tool_confirmation_key(tool)),
                );
                ui.checkbox(
                    &mut confirm_value,
                    crate::language::text(language, "disk_repair_confirm_checkbox"),
                );
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            confirm_value && !host_busy,
                            egui::Button::new(crate::language::text(
                                language,
                                "disk_repair_confirm_run",
                            )),
                        )
                        .clicked()
                    {
                        confirm_clicked = true;
                    }
                    if ui
                        .button(crate::language::text(language, "disk_repair_cancel"))
                        .clicked()
                    {
                        cancel_clicked = true;
                    }
                });
            }
        });

        self.confirmed = confirm_value;
        if start_clicked {
            self.selected_tool = Some(tool);
            self.confirmed = false;
        }
        if toggle_log {
            if expanded {
                self.show_log.remove(&tool);
            } else {
                self.show_log.insert(tool);
            }
        }
        if cancel_clicked {
            self.selected_tool = None;
            self.confirmed = false;
        } else if confirm_clicked {
            self.start(tool);
        }
    }

    fn refresh_preflight(&mut self) {
        let root = std::env::var_os("SystemRoot").map(std::path::PathBuf::from);
        let available = |name: &str| {
            root.as_ref()
                .is_some_and(|root| root.join("System32").join(name).is_file())
        };
        let elevated = unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() };
        self.preflight = Some(Preflight {
            dism_available: available("DISM.exe"),
            sfc_available: available("sfc.exe"),
            chkdsk_available: available("chkdsk.exe"),
            elevated,
            system_root_available: root.is_some(),
        });
    }

    fn start(&mut self, tool: DiskRepairTool) {
        if self.running || !self.confirmed || self.selected_tool != Some(tool) {
            return;
        }
        let provider = Arc::clone(&self.provider);
        let (result_sender, result_receiver) = mpsc::channel();
        let (progress_sender, progress_receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = provider.run(tool, &|item| {
                let _ = progress_sender.send(item);
            });
            let _ = result_sender.send(result);
        });
        self.results.remove(&tool);
        self.progress = Some(DiskRepairProgress {
            tool,
            percent: 0,
            message: format!("Starting {}…", tool.label()),
        });
        self.result_receiver = Some(result_receiver);
        self.progress_receiver = Some(progress_receiver);
        self.running = true;
        self.confirmed = false;
    }

    fn finish_with_error(&mut self, tool: DiskRepairTool, message: String) {
        self.result_receiver = None;
        self.progress_receiver = None;
        self.running = false;
        self.selected_tool = None;
        self.confirmed = false;
        self.progress = Some(DiskRepairProgress {
            tool,
            percent: -1,
            message,
        });
    }
}

fn tool_confirmation_key(tool: DiskRepairTool) -> &'static str {
    match tool {
        DiskRepairTool::Dism => "disk_repair_confirm_dism_detail",
        DiskRepairTool::Sfc => "disk_repair_confirm_sfc_detail",
        DiskRepairTool::Chkdsk => "disk_repair_confirm_chkdsk_detail",
    }
}

fn localized_progress_message(language: crate::language::Language, message: &str) -> String {
    if message.starts_with("Starting ") {
        crate::language::text(language, "disk_repair_progress_start").replace(
            "{tool}",
            message
                .trim_start_matches("Starting ")
                .trim_end_matches('…'),
        )
    } else if let Some((tool, percent)) = message.split_once(": ") {
        if let Some(percent) = percent.strip_suffix("% complete") {
            return crate::language::text(language, "disk_repair_progress_percent")
                .replace("{tool}", tool)
                .replace("{percent}", percent);
        }
        message.to_owned()
    } else {
        message.to_owned()
    }
}

fn localized_result_summary(language: crate::language::Language, summary: &str) -> String {
    let key = match summary {
        "No integrity violations found — your system files are healthy." => {
            "disk_repair_result_sfc_healthy"
        }
        "Windows found and repaired corrupted system files." => "disk_repair_result_sfc_fixed",
        "Corrupted files were found but could not be repaired. Try running DISM first, then SFC again." => "disk_repair_result_sfc_failed",
        "DISM successfully repaired the Windows component store." => "disk_repair_result_dism_fixed",
        "No component store corruption detected — image is healthy." => "disk_repair_result_dism_healthy",
        "No file system errors found — disk is healthy." => "disk_repair_result_chkdsk_healthy",
        "File system errors were found and repaired." => "disk_repair_result_chkdsk_fixed",
        "CHKDSK completed — no further action required." => "disk_repair_result_chkdsk_complete",
        "Errors were found and fixed successfully." => "disk_repair_result_chkdsk_fixed",
        "CHKDSK completed disk cleanup." => "disk_repair_result_chkdsk_cleanup",
        _ => {
            if let Some(tool) = summary.strip_suffix(" completed successfully.") {
                return crate::language::text(language, "disk_repair_result_success")
                    .replace("{tool}", tool);
            }
            if let Some(message) = summary.strip_prefix("Administrator privileges required to run ") {
                return crate::language::text(language, "disk_repair_result_needs_admin")
                    .replace("{tool}", message);
            }
            if let Some((tool, code)) = summary.split_once(" exited with code ") {
                let code = code.strip_suffix(". Check the log for details.").unwrap_or(code);
                return crate::language::text(language, "disk_repair_result_exit_code")
                    .replace("{tool}", tool)
                    .replace("{code}", code);
            }
            return summary.to_owned();
        }
    };
    crate::language::text(language, key).to_owned()
}

fn localized_provider_error(language: crate::language::Language, error: &str) -> String {
    match error {
        "磁盘修复状态锁已损坏。" => {
            crate::language::text(language, "disk_repair_error_state_lock").to_owned()
        }
        "另一项磁盘修复任务正在运行。" => {
            crate::language::text(language, "disk_repair_error_already_running").to_owned()
        }
        "无法读取 Windows SystemRoot。" => {
            crate::language::text(language, "disk_repair_error_system_root").to_owned()
        }
        "无法读取系统修复工具标准输出。" => {
            crate::language::text(language, "disk_repair_error_read_stdout").to_owned()
        }
        "无法读取系统修复工具错误输出。" => {
            crate::language::text(language, "disk_repair_error_read_stderr").to_owned()
        }
        _ if error.starts_with("找不到系统工具：") => format!(
            "{}{}",
            crate::language::text(language, "disk_repair_error_tool_missing"),
            error.trim_start_matches("找不到系统工具：")
        ),
        _ if error.starts_with("无法启动 ") => {
            let (tool, detail) = error
                .trim_start_matches("无法启动 ")
                .split_once("：")
                .unwrap_or(("", error));
            crate::language::text(language, "disk_repair_error_start")
                .replace("{tool}", tool)
                .replace("{detail}", detail)
        }
        _ if error.starts_with("读取 ") && error.contains(" 进程状态失败：") => {
            let Some((tool, detail)) = error
                .trim_start_matches("读取 ")
                .split_once(" 进程状态失败：")
            else {
                return error.to_owned();
            };
            crate::language::text(language, "disk_repair_error_process_status")
                .replace("{tool}", tool)
                .replace("{detail}", detail)
        }
        _ if error.ends_with(" 执行超过 2 小时，已终止。") => {
            let tool = error.trim_end_matches(" 执行超过 2 小时，已终止。");
            crate::language::text(language, "disk_repair_error_timeout").replace("{tool}", tool)
        }
        _ => error.to_owned(),
    }
}
