use app_core::cancellation::CancellationToken;
use app_core::compute_sharing::{
    ComputeNodeRole, ComputeSharingOutcome, ComputeSharingPreflight, ComputeSharingProvider,
    ComputeSharingRequest,
};
use app_material::ThemeMode;
use eframe::egui;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::Duration;

const INSTALL_CONFIRMATION: &str = "INSTALL-HTCONDOR";

pub(super) struct ComputeSharingPanel {
    provider: Arc<dyn ComputeSharingProvider>,
    role: ComputeNodeRole,
    central_manager: String,
    confirmed: bool,
    confirmation: String,
    preflight: Option<ComputeSharingPreflight>,
    preflight_requested: bool,
    preflight_receiver: Option<Receiver<Result<ComputeSharingPreflight, String>>>,
    install_receiver: Option<Receiver<Result<ComputeSharingOutcome, String>>>,
    install_running: bool,
    outcome: Option<ComputeSharingOutcome>,
    error: Option<String>,
}

impl ComputeSharingPanel {
    pub(super) fn new(provider: Arc<dyn ComputeSharingProvider>) -> Self {
        Self {
            provider,
            role: ComputeNodeRole::CentralManager,
            central_manager: String::new(),
            confirmed: false,
            confirmation: String::new(),
            preflight: None,
            preflight_requested: false,
            preflight_receiver: None,
            install_receiver: None,
            install_running: false,
            outcome: None,
            error: None,
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.install_running
    }

    pub(super) fn on_entry(&mut self) {
        if !self.install_running {
            self.start_preflight();
        }
    }

    pub(super) fn poll(&mut self, context: &egui::Context, language: crate::language::Language) {
        if let Some(receiver) = &self.preflight_receiver {
            match receiver.try_recv() {
                Ok(Ok(preflight)) => {
                    self.preflight = Some(preflight);
                    self.preflight_receiver = None;
                }
                Ok(Err(error)) => {
                    self.error = Some(localized_error(language, &error));
                    self.preflight_receiver = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.error = Some(
                        crate::language::text(language, "compute_sharing_preflight_worker")
                            .to_owned(),
                    );
                    self.preflight_receiver = None;
                }
                Err(TryRecvError::Empty) => {
                    context.request_repaint_after(Duration::from_millis(120));
                }
            }
        }

        if let Some(receiver) = &self.install_receiver {
            match receiver.try_recv() {
                Ok(Ok(outcome)) => {
                    self.outcome = Some(outcome);
                    self.install_receiver = None;
                    self.install_running = false;
                }
                Ok(Err(error)) => {
                    self.error = Some(localized_error(language, &error));
                    self.install_receiver = None;
                    self.install_running = false;
                }
                Err(TryRecvError::Disconnected) => {
                    self.error = Some(
                        crate::language::text(language, "compute_sharing_install_worker")
                            .to_owned(),
                    );
                    self.install_receiver = None;
                    self.install_running = false;
                }
                Err(TryRecvError::Empty) => {
                    context.request_repaint_after(Duration::from_millis(200));
                }
            }
        }
    }

    pub(super) fn render(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        host_busy: bool,
    ) {
        if !self.preflight_requested && !host_busy {
            self.start_preflight();
        }

        crate::material_card(ui, theme, |ui| {
            ui.label(crate::language::text(
                language,
                "compute_sharing_description",
            ));
            ui.colored_label(
                app_material::warning(),
                crate::language::text(language, "compute_sharing_warning"),
            );
        });

        let mut refresh_preflight = false;
        crate::material_card(ui, theme, |ui| {
            ui.horizontal(|ui| {
                ui.strong(crate::language::text(
                    language,
                    "compute_sharing_preflight_title",
                ));
                if ui
                    .add_enabled(
                        !host_busy && !self.install_running && self.preflight_receiver.is_none(),
                        egui::Button::new(crate::language::text(
                            language,
                            "compute_sharing_refresh_preflight",
                        )),
                    )
                    .clicked()
                {
                    refresh_preflight = true;
                }
            });
            if self.preflight_receiver.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::language::text(
                        language,
                        "compute_sharing_preflight_loading",
                    ));
                });
            } else if let Some(preflight) = &self.preflight {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!(
                        "{} · {}",
                        crate::language::text(language, "compute_sharing_platform"),
                        crate::language::text(
                            language,
                            if preflight.is_windows {
                                "compute_sharing_windows"
                            } else {
                                "compute_sharing_unsupported"
                            },
                        )
                    ));
                    ui.label(format!(
                        "{} · {}",
                        crate::language::text(language, "compute_sharing_architecture"),
                        preflight.architecture
                    ));
                    ui.label(format!(
                        "{} · {}",
                        crate::language::text(language, "compute_sharing_admin"),
                        crate::language::text(
                            language,
                            if preflight.is_administrator {
                                "compute_sharing_yes"
                            } else {
                                "compute_sharing_no"
                            },
                        )
                    ));
                });
                let ready = can_install(preflight);
                ui.colored_label(
                    if ready {
                        app_material::success()
                    } else {
                        app_material::warning()
                    },
                    crate::language::text(
                        language,
                        if ready {
                            "compute_sharing_ready"
                        } else {
                            "compute_sharing_not_ready"
                        },
                    ),
                );
            } else if self.install_running {
                ui.label(crate::language::text(
                    language,
                    "compute_sharing_preflight_during_install",
                ));
            } else if host_busy && !self.preflight_requested {
                ui.label(crate::language::text(
                    language,
                    "compute_sharing_preflight_waiting",
                ));
            } else {
                ui.label(crate::language::text(
                    language,
                    "compute_sharing_preflight_idle",
                ));
            }
        });
        if refresh_preflight {
            self.start_preflight();
        }

        let previous_role = self.role;
        let previous_manager = self.central_manager.clone();
        crate::material_card(ui, theme, |ui| {
            ui.strong(crate::language::text(
                language,
                "compute_sharing_role_title",
            ));
            ui.add_enabled_ui(!host_busy && !self.install_running, |ui| {
                ui.radio_value(
                    &mut self.role,
                    ComputeNodeRole::CentralManager,
                    crate::language::text(language, "compute_sharing_role_central"),
                );
                ui.radio_value(
                    &mut self.role,
                    ComputeNodeRole::Execute,
                    crate::language::text(language, "compute_sharing_role_execute"),
                );
                if self.role == ComputeNodeRole::Execute {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(crate::language::text(
                            language,
                            "compute_sharing_manager_label",
                        ));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.central_manager)
                                .desired_width(300.0)
                                .hint_text(crate::language::text(
                                    language,
                                    "compute_sharing_manager_hint",
                                )),
                        );
                    });
                }
            });
            ui.add_enabled(
                !host_busy && !self.install_running,
                egui::Checkbox::new(
                    &mut self.confirmed,
                    crate::language::text(language, "compute_sharing_confirm_install"),
                ),
            );
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::language::text(
                    language,
                    "compute_sharing_confirmation_label",
                ));
                ui.add_enabled(
                    !host_busy && !self.install_running,
                    egui::TextEdit::singleline(&mut self.confirmation)
                        .desired_width(230.0)
                        .hint_text(INSTALL_CONFIRMATION),
                );
            });
            let valid_manager = self.role == ComputeNodeRole::CentralManager
                || !self.central_manager.trim().is_empty();
            let ready = self.preflight_receiver.is_none()
                && self.preflight.as_ref().is_some_and(can_install);
            if ui
                .add_enabled(
                    !host_busy
                        && !self.install_running
                        && ready
                        && self.confirmed
                        && self.confirmation == INSTALL_CONFIRMATION
                        && valid_manager,
                    egui::Button::new(crate::language::text(
                        language,
                        "compute_sharing_install_button",
                    )),
                )
                .clicked()
            {
                self.start_install(language);
            }
            if self.install_running {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::language::text(
                        language,
                        "compute_sharing_install_running",
                    ));
                });
            }
            if let Some(error) = &self.error {
                ui.colored_label(app_material::error(), error);
            }
        });
        if self.role != previous_role || self.central_manager != previous_manager {
            self.confirmed = false;
            self.confirmation.clear();
        }

        if let Some(outcome) = &self.outcome {
            self.render_outcome(ui, theme, language, outcome);
        }
    }

    fn render_outcome(
        &self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
        outcome: &ComputeSharingOutcome,
    ) {
        crate::material_card(ui, theme, |ui| {
            ui.colored_label(
                app_material::success(),
                crate::language::text(language, "compute_sharing_install_success")
                    .replace("{role}", role_label(language, outcome.role)),
            );
            if outcome.exit_code == 3010 {
                ui.colored_label(
                    app_material::warning(),
                    crate::language::text(language, "compute_sharing_reboot_required"),
                );
            } else if outcome.exit_code == 1641 {
                ui.colored_label(
                    app_material::warning(),
                    crate::language::text(language, "compute_sharing_reboot_started"),
                );
            }
            if let Some((_, warning)) = outcome.message.split_once("辅助操作提示：") {
                ui.colored_label(
                    app_material::warning(),
                    crate::language::text(language, "compute_sharing_auxiliary_warning")
                        .replace("{detail}", warning.trim_end_matches('。')),
                );
            }
            if let Some((_, warning)) = outcome.message.split_once("操作日志写入失败：") {
                ui.colored_label(
                    app_material::warning(),
                    crate::language::text(language, "compute_sharing_log_write_warning")
                        .replace("{detail}", warning),
                );
            }
            ui.label(crate::language::text(
                language,
                "compute_sharing_result_title",
            ));
            ui.label(format!(
                "{} · {}",
                crate::language::text(language, "compute_sharing_result_role"),
                role_label(language, outcome.role)
            ));
            ui.label(format!(
                "{} · {}",
                crate::language::text(language, "compute_sharing_result_manager"),
                outcome.central_manager
            ));
            ui.label(format!(
                "{} · {}",
                crate::language::text(language, "compute_sharing_result_channel"),
                outcome.installer_version_channel
            ));
            ui.label(format!(
                "{} · {}",
                crate::language::text(language, "compute_sharing_result_sha256"),
                outcome.installer_sha256
            ));
            ui.label(format!(
                "{} · {}",
                crate::language::text(language, "compute_sharing_result_exit_code"),
                outcome.exit_code
            ));
            ui.label(format!(
                "{} · {}",
                crate::language::text(language, "compute_sharing_result_msi_log"),
                outcome.msi_log_path
            ));
            ui.label(format!(
                "{} · {}",
                crate::language::text(language, "compute_sharing_result_log"),
                outcome.log_path
            ));
        });
    }

    fn start_preflight(&mut self) {
        if self.preflight_receiver.is_some() || self.install_running {
            return;
        }
        self.preflight_requested = true;
        self.preflight = None;
        self.error = None;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(provider.preflight().map_err(|error| error.to_string()));
        });
        self.preflight_receiver = Some(receiver);
    }

    fn start_install(&mut self, language: crate::language::Language) {
        if self.install_running || !self.confirmed || self.confirmation != INSTALL_CONFIRMATION {
            return;
        }
        if !self.preflight.as_ref().is_some_and(can_install) {
            self.error =
                Some(crate::language::text(language, "compute_sharing_not_ready").to_owned());
            return;
        }
        let request = ComputeSharingRequest {
            role: self.role,
            central_manager: (self.role == ComputeNodeRole::Execute)
                .then(|| self.central_manager.trim().to_owned()),
        };
        if let Err(error) = request.validate() {
            self.error = Some(localized_error(language, &error.to_string()));
            return;
        }

        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let cancellation = CancellationToken::default();
            let _ = sender.send(
                provider
                    .install(&request, &cancellation)
                    .map_err(|error| error.to_string()),
            );
        });
        self.install_receiver = Some(receiver);
        self.install_running = true;
        self.preflight = None;
        self.outcome = None;
        self.error = None;
        self.confirmed = false;
        self.confirmation.clear();
        self.preflight_requested = true;
    }
}

fn can_install(preflight: &ComputeSharingPreflight) -> bool {
    preflight.is_windows && preflight.is_supported_architecture && preflight.is_administrator
}

fn role_label(language: crate::language::Language, role: ComputeNodeRole) -> &'static str {
    crate::language::text(
        language,
        match role {
            ComputeNodeRole::CentralManager => "compute_sharing_role_central",
            ComputeNodeRole::Execute => "compute_sharing_role_execute",
        },
    )
}

fn localized_error(language: crate::language::Language, error: &str) -> String {
    let (key, detail) = match error {
        "主节点安装不应指定其他主节点地址。" => {
            ("compute_sharing_error_manager_for_central", None)
        }
        "执行节点必须指定主节点主机名或 IP 地址。" => {
            ("compute_sharing_error_manager_required", None)
        }
        "主节点地址为空、过长或包含空白字符。" => {
            ("compute_sharing_error_manager_format", None)
        }
        "主节点地址必须是有效主机名或 IP 地址。" => {
            ("compute_sharing_error_manager_invalid", None)
        }
        "安装 HTCondor 需要管理员权限。" => ("compute_sharing_error_admin", None),
        "无法读取当前设备名，不能配置 HTCondor 主节点。" => {
            ("compute_sharing_error_computer_name", None)
        }
        "当前设备名不符合安全的 HTCondor 主机名格式，未启动 MSI。" => {
            ("compute_sharing_error_invalid_computer_name", None)
        }
        "HTCondor SHA-256 清单不是有效 UTF-8。" => {
            ("compute_sharing_error_checksum_encoding", None)
        }
        "官方 SHA-256 清单中没有匹配的 Windows MSI 条目。" => {
            ("compute_sharing_error_checksum_missing", None)
        }
        "官方 SHA-256 清单中有重复的 Windows MSI 条目。" => {
            ("compute_sharing_error_checksum_duplicate", None)
        }
        "HTCondor 安装包 SHA-256 校验失败。" => {
            ("compute_sharing_error_hash_mismatch", None)
        }
        "HTCondor MSI 安装程序未返回退出码。" => {
            ("compute_sharing_error_exit_code", None)
        }
        "无法读取 ProgramData 路径。" => ("compute_sharing_error_program_data", None),
        "无法读取 SystemRoot 路径。" => ("compute_sharing_error_system_root", None),
        _ if error.starts_with("HTCondor 官方 Windows MSI 仅支持 x64；当前原生架构为 ") => {
            (
                "compute_sharing_error_architecture",
                Some(
                    error
                        .trim_start_matches("HTCondor 官方 Windows MSI 仅支持 x64；当前原生架构为 ")
                        .trim_end_matches('。'),
                ),
            )
        }
        _ if error.starts_with("创建 HTCondor 日志目录失败：") => (
            "compute_sharing_error_log_directory",
            Some(error.trim_start_matches("创建 HTCondor 日志目录失败：")),
        ),
        _ if error.starts_with("创建 HTCondor MSI 临时文件失败：") => (
            "compute_sharing_error_temp_installer",
            Some(error.trim_start_matches("创建 HTCondor MSI 临时文件失败：")),
        ),
        _ if error.starts_with("保存 HTCondor MSI 临时文件失败：") => (
            "compute_sharing_error_save_installer",
            Some(error.trim_start_matches("保存 HTCondor MSI 临时文件失败：")),
        ),
        _ if error.starts_with("锁定 HTCondor MSI 临时文件失败：") => (
            "compute_sharing_error_lock_installer",
            Some(error.trim_start_matches("锁定 HTCondor MSI 临时文件失败：")),
        ),
        _ if error.starts_with("启动 HTCondor MSI 安装程序失败：") => (
            "compute_sharing_error_msi_start",
            Some(error.trim_start_matches("启动 HTCondor MSI 安装程序失败：")),
        ),
        _ if error.starts_with("HTCondor MSI 安装失败，退出代码 ") => {
            let suffix = error.trim_start_matches("HTCondor MSI 安装失败，退出代码 ");
            let (code, path) = suffix.split_once("；详细日志：").unwrap_or((suffix, ""));
            return crate::language::text(language, "compute_sharing_error_msi_failed")
                .replace("{code}", code)
                .replace("{path}", path);
        }
        _ if error.starts_with("创建 HTCondor 临时目录失败：") => (
            "compute_sharing_error_temp_directory",
            Some(error.trim_start_matches("创建 HTCondor 临时目录失败：")),
        ),
        _ => return error.to_owned(),
    };
    let message = crate::language::text(language, key);
    match detail {
        Some(detail) => message.replace("{detail}", detail),
        None => message.to_owned(),
    }
}
