use crate::background_task_center::BackgroundTaskHandle;
use app_core::background_task::TaskOrigin;
use app_core::cancellation::CancellationToken;
use app_core::status::OperationStatus;
use app_core::windows_activation::{WindowsActivationConfirmation, WindowsActivationStatus};
use app_integration::{ProcessResult, WindowsActivationService};
use eframe::egui;
use std::sync::mpsc;

#[derive(Clone, Debug)]
struct ActivationAttemptSummary {
    succeeded: bool,
    cancelled: bool,
    timed_out: bool,
    exit_code: Option<i32>,
    elapsed_milliseconds: u128,
    output: String,
}

pub struct WindowsActivationPanel {
    service: WindowsActivationService,
    task_handle: BackgroundTaskHandle,
    status: Option<WindowsActivationStatus>,
    status_error: Option<String>,
    status_receiver: Option<mpsc::Receiver<Result<WindowsActivationStatus, String>>>,
    status_loaded: bool,
    status_loading: bool,
    attempt_receiver: Option<mpsc::Receiver<Result<ProcessResult, String>>>,
    attempt_running: bool,
    attempt_cancellation: CancellationToken,
    attempt_summary: Option<ActivationAttemptSummary>,
    attempt_error: Option<String>,
    confirmation_open: bool,
    organization_managed_confirmed: bool,
}

impl WindowsActivationPanel {
    pub fn new(service: WindowsActivationService, task_handle: BackgroundTaskHandle) -> Self {
        Self {
            service,
            task_handle,
            status: None,
            status_error: None,
            status_receiver: None,
            status_loaded: false,
            status_loading: false,
            attempt_receiver: None,
            attempt_running: false,
            attempt_cancellation: CancellationToken::default(),
            attempt_summary: None,
            attempt_error: None,
            confirmation_open: false,
            organization_managed_confirmed: false,
        }
    }

    pub fn poll(&mut self, context: &egui::Context) {
        if let Some(receiver) = &self.status_receiver {
            match receiver.try_recv() {
                Ok(result) => {
                    self.status_loading = false;
                    self.status_loaded = true;
                    match result {
                        Ok(status) => {
                            self.status = Some(status);
                            self.status_error = None;
                        }
                        Err(error) => {
                            self.status = None;
                            self.status_error = Some(error);
                        }
                    }
                    self.status_receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.status_loading = false;
                    self.status_loaded = true;
                    self.status_error =
                        Some("读取 Windows 授权状态的后台任务意外结束。".to_owned());
                    self.status_receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.attempt_receiver {
            match receiver.try_recv() {
                Ok(result) => {
                    self.attempt_running = false;
                    match result {
                        Ok(result) => {
                            self.attempt_error = None;
                            self.attempt_summary = Some(summarize_attempt(result));
                            self.status_loaded = false;
                        }
                        Err(error) => self.attempt_error = Some(error),
                    }
                    self.attempt_receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.attempt_running = false;
                    self.attempt_error = Some("激活尝试的后台任务意外结束。".to_owned());
                    self.attempt_receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.status_loading || self.attempt_running {
            context.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    pub fn is_busy(&self) -> bool {
        self.status_loading || self.attempt_running
    }

    pub fn show(&mut self, ui: &mut egui::Ui, context: &egui::Context) {
        if !self.status_loaded && !self.status_loading && !self.attempt_running {
            self.start_status_read(context);
        }

        ui.horizontal(|ui| {
            ui.heading("Windows 授权状态");
            if ui
                .add_enabled(
                    !self.status_loading && !self.attempt_running,
                    egui::Button::new("重新读取"),
                )
                .clicked()
            {
                self.status_loaded = false;
                self.start_status_read(context);
            }
        });
        ui.label("仅读取 Windows Software Licensing 状态，不读取产品密钥，也不会自动尝试激活。");

        if self.status_loading {
            ui.label("正在读取授权状态…");
        } else if let Some(status) = &self.status {
            egui::Grid::new("windows_activation_status_grid")
                .num_columns(2)
                .spacing([18.0, 10.0])
                .show(ui, |ui| {
                    ui.label("Windows 版本");
                    ui.label(&status.edition);
                    ui.end_row();
                    ui.label("许可通道");
                    ui.label(status.channel.label());
                    ui.end_row();
                    ui.label("授权状态");
                    ui.label(status.license_state.label());
                    ui.end_row();
                    if let Some(reason) = status.license_status_reason_hex() {
                        ui.label("状态原因码");
                        ui.monospace(reason);
                        ui.end_row();
                    }
                    if let Some(detail) = status.channel.detail() {
                        ui.label("通道信息");
                        ui.label(detail);
                        ui.end_row();
                    }
                    if let Some(minutes) =
                        status.grace_period_minutes.filter(|minutes| *minutes > 0)
                    {
                        ui.label("宽限时间");
                        ui.label(format_grace_period(minutes));
                        ui.end_row();
                    }
                });
            if let Some(message) = &status.diagnostic_message {
                ui.label(message);
            }
            if status.organization_managed_hint {
                ui.colored_label(
                    crate::material::warning(),
                    "检测到组织管理型通道提示；这不能证明设备归属。尝试前还需确认组织合法管理。",
                );
            }
        } else if let Some(error) = &self.status_error {
            ui.colored_label(crate::material::error(), error);
        }

        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("打开 Windows 激活设置").clicked() {
                if let Err(error) = self.service.open_activation_settings() {
                    self.attempt_error = Some(error);
                }
            }
            let can_attempt = self.status.as_ref().is_some_and(can_attempt_activation);
            if ui
                .add_enabled(
                    can_attempt && !self.attempt_running,
                    egui::Button::new("尝试激活已安装许可"),
                )
                .clicked()
            {
                self.organization_managed_confirmed = false;
                self.confirmation_open = true;
            }
            if self.attempt_running && ui.button("取消尝试").clicked() {
                self.attempt_cancellation.cancel();
            }
        });

        if self.attempt_running {
            ui.label("激活尝试正在后台运行；可切换页面，任务状态会保留在任务中心。");
        }
        if let Some(error) = &self.attempt_error {
            ui.colored_label(crate::material::error(), error);
        }
        if let Some(summary) = &self.attempt_summary {
            let (color, label) = if summary.cancelled {
                (crate::material::warning(), "激活尝试已取消")
            } else if summary.succeeded {
                (crate::material::success(), "系统报告激活命令已完成")
            } else if summary.timed_out {
                (crate::material::error(), "激活尝试超时")
            } else {
                (crate::material::error(), "激活命令未成功")
            };
            ui.colored_label(color, label);
            ui.label(format!(
                "退出码：{}；耗时：{} ms",
                summary
                    .exit_code
                    .map_or_else(|| "无".to_owned(), |value| value.to_string()),
                summary.elapsed_milliseconds
            ));
            if !summary.output.trim().is_empty() {
                egui::CollapsingHeader::new("系统返回信息")
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.label(&summary.output);
                    });
            }
        }

        self.show_confirmation(ui, context);
    }

    fn start_status_read(&mut self, context: &egui::Context) {
        if self.status_loading || self.attempt_running {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let service = self.service.clone();
        let repaint = context.clone();
        let mut task =
            self.task_handle
                .begin("读取 Windows 激活状态", "系统维护", TaskOrigin::User, false);
        task.progress(
            "读取授权信息",
            None,
            None,
            "通过 Windows Software Licensing WMI 查询",
        );
        std::thread::spawn(move || {
            let result = service.read_status();
            let status = if result.is_ok() {
                OperationStatus::Success
            } else {
                OperationStatus::Failure
            };
            task.finish(
                status,
                if result.is_ok() {
                    "授权状态读取完成"
                } else {
                    "授权状态读取失败"
                },
            );
            let _ = sender.send(result);
            repaint.request_repaint();
        });
        self.status_loading = true;
        self.status_receiver = Some(receiver);
    }

    fn start_activation(&mut self, context: &egui::Context) {
        let (sender, receiver) = mpsc::channel();
        let service = self.service.clone();
        let cancellation = CancellationToken::default();
        self.attempt_cancellation = cancellation.clone();
        let repaint = context.clone();
        let mut task = self.task_handle.begin(
            "尝试激活已安装的 Windows 许可",
            "系统维护",
            TaskOrigin::User,
            true,
        );
        let confirmation = WindowsActivationConfirmation {
            confirmed: true,
            organization_managed_confirmed: self.organization_managed_confirmed,
        };
        task.progress("准备激活尝试", None, None, "仅使用当前已安装的许可");
        std::thread::spawn(move || {
            let result = service.attempt_installed_license_activation(confirmation, &cancellation);
            let (status, summary) = match &result {
                Ok(result) if result.cancelled => {
                    (OperationStatus::Cancelled, "用户取消了激活尝试".to_owned())
                }
                Ok(result) if result.succeeded() => {
                    (OperationStatus::Success, "系统激活命令执行完成".to_owned())
                }
                Ok(result) if result.timed_out => {
                    (OperationStatus::Failure, "系统激活命令超时".to_owned())
                }
                Ok(result) => (
                    OperationStatus::Failure,
                    format!("系统激活命令未成功，退出码 {:?}", result.exit_code),
                ),
                Err(_) => (OperationStatus::Failure, "激活请求未执行".to_owned()),
            };
            task.finish(status, summary);
            let _ = sender.send(result);
            repaint.request_repaint();
        });
        self.attempt_error = None;
        self.attempt_summary = None;
        self.attempt_running = true;
        self.attempt_receiver = Some(receiver);
    }

    fn show_confirmation(&mut self, ui: &mut egui::Ui, context: &egui::Context) {
        if !self.confirmation_open {
            return;
        }
        let Some(status) = self.status.as_ref() else {
            self.confirmation_open = false;
            return;
        };
        let organization_managed = status.channel.requires_organization_confirmation();
        let mut open = self.confirmation_open;
        let mut confirmed = false;
        let mut close_requested = false;
        egui::Window::new("确认 Windows 激活尝试")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                ui.label(format!(
                    "许可通道：{}；当前状态：{}。",
                    status.channel.label(),
                    status.license_state.label()
                ));
                ui.label("将运行 Windows 自带 slmgr.vbs /ato，尝试激活当前已安装许可。此操作可能联系 Microsoft 或已配置的组织激活服务；失败时不会安装或更改产品密钥。可随时取消正在运行的命令。");
                if organization_managed {
                    ui.checkbox(
                        &mut self.organization_managed_confirmed,
                        "我确认此设备由组织合法管理，并授权使用已配置的组织激活服务。",
                    );
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !organization_managed || self.organization_managed_confirmed,
                            egui::Button::new("确认并尝试激活"),
                        )
                        .clicked()
                    {
                        confirmed = true;
                    }
                    if ui.button("返回").clicked() {
                        close_requested = true;
                    }
                });
            });
        if close_requested {
            open = false;
        }
        self.confirmation_open = open && !confirmed;
        if confirmed {
            self.start_activation(context);
        }
    }
}

impl Drop for WindowsActivationPanel {
    fn drop(&mut self) {
        self.attempt_cancellation.cancel();
    }
}

fn can_attempt_activation(status: &WindowsActivationStatus) -> bool {
    status.has_installed_license && status.license_state.is_known() && status.channel.is_known()
}

fn format_grace_period(minutes: u32) -> String {
    if minutes >= 24 * 60 {
        format!("约 {} 天", minutes / (24 * 60))
    } else if minutes >= 60 {
        format!("约 {} 小时", minutes / 60)
    } else {
        format!("约 {minutes} 分钟")
    }
}

fn summarize_attempt(result: ProcessResult) -> ActivationAttemptSummary {
    let output = [result.stdout.trim(), result.stderr.trim()]
        .into_iter()
        .filter(|output| !output.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    ActivationAttemptSummary {
        succeeded: result.succeeded(),
        cancelled: result.cancelled,
        timed_out: result.timed_out,
        exit_code: result.exit_code,
        elapsed_milliseconds: result.elapsed.as_millis(),
        output,
    }
}
