use app_core::kudu_cloud::{validate_cloud_api_key, KuduCloudConnectionState};
use app_platform_windows::WindowsKuduCloudAgent;
use crate::responsive_layout;
use eframe::egui::{self, Color32, RichText, TextEdit};
use std::sync::{mpsc, Arc};
use std::thread;

enum CloudAction {
    Link(String),
    Reconnect,
    Unlink,
}

pub struct KuduCloudPanel {
    agent: Arc<WindowsKuduCloudAgent>,
    api_key: String,
    busy: bool,
    operation_receiver: Option<mpsc::Receiver<Result<(), String>>>,
    message: Option<(bool, String)>,
    confirm_unlink: bool,
}

impl KuduCloudPanel {
    pub fn new(agent: Arc<WindowsKuduCloudAgent>) -> Self {
        let _ = agent.start_if_linked();
        Self {
            agent,
            api_key: String::new(),
            busy: false,
            operation_receiver: None,
            message: None,
            confirm_unlink: false,
        }
    }

    pub fn status(&self) -> app_core::kudu_cloud::KuduCloudStatus {
        self.agent.status()
    }

    pub fn is_busy(&self) -> bool {
        self.busy
    }

    pub fn poll_background(&mut self, context: &egui::Context) {
        self.poll_operation();
        if self.busy {
            context.request_repaint_after(std::time::Duration::from_millis(120));
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, context: &egui::Context) {
        self.poll_background(context);
        let status = self.agent.status();
        ui.label("关联此设备并查看私有频道连接状态。");
        ui.add_space(12.0);
        egui::Frame::group(ui.style())
            .fill(crate::material::surface())
            .stroke(egui::Stroke::new(1.0_f32, crate::material::outline_variant()))
            .rounding(egui::Rounding::same(10.0))
            .inner_margin(egui::Margin::same(16.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.strong("设备连接");
                    ui.label(
                        RichText::new(status.state.label())
                            .strong()
                            .color(connection_color(status.state)),
                    );
                });
                ui.add_space(8.0);
                if let Some(device_id) = status.device_id.as_deref() {
                    ui.horizontal(|ui| {
                        ui.label("设备 ID");
                        ui.monospace(device_id);
                    });
                }
                if let Some(linked_at) = status.linked_at.as_deref() {
                    ui.label(format!("本次连接时间：{linked_at}"));
                }
                if let Some(error) = status.error.as_deref() {
                    ui.colored_label(Color32::from_rgb(183, 48, 52), error);
                }

                if status.has_saved_key {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(!self.busy, egui::Button::new("重新连接"))
                            .clicked()
                        {
                            self.launch(CloudAction::Reconnect);
                        }
                        if ui
                            .add_enabled(!self.busy, egui::Button::new("解除关联"))
                            .clicked()
                        {
                            self.confirm_unlink = true;
                        }
                    });
                } else {
                    ui.add_space(10.0);
                    ui.label(
                        "输入 Kudu Cloud API 密钥后，此设备会先完成云端注册，再连接私有频道。",
                    );
                    ui.add_space(4.0);
                    responsive_layout::field_row(ui, |ui| {
                        responsive_layout::field_group(ui, "API 密钥", 220.0, |ui, width| {
                            ui.add(
                                TextEdit::singleline(&mut self.api_key)
                                    .password(true)
                                    .hint_text("输入 API 密钥")
                                    .desired_width(width.min(380.0)),
                            );
                        });
                    });
                    let key_valid = validate_cloud_api_key(self.api_key.trim()).is_ok();
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(!self.busy && key_valid, egui::Button::new("关联设备"))
                            .clicked()
                        {
                            self.launch(CloudAction::Link(self.api_key.trim().to_owned()));
                            self.api_key.clear();
                        }
                        if ui.link("打开 Kudu Cloud").clicked() {
                            let _ = webbrowser::open("https://cloud.usekudu.com");
                        }
                    });
                }
                if self.busy {
                    context.request_repaint_after(std::time::Duration::from_millis(250));
                }
                if let Some((success, message)) = &self.message {
                    ui.add_space(6.0);
                    ui.colored_label(
                        if *success {
                            Color32::from_rgb(37, 119, 79)
                        } else {
                            Color32::from_rgb(183, 48, 52)
                        },
                        message,
                    );
                }
            });

        // The cloud worker owns connection state on another thread. Keep the visible state in
        // sync after link/reconnect without requiring another user input event.
        if status.has_saved_key {
            context.request_repaint_after(std::time::Duration::from_secs(5));
        }

        ui.add_space(10.0);
        ui.label(
            RichText::new(
                "Kudu Cloud 应用事件不会执行本机命令。威胁监控数据是否采集与上传由设置中的 shareThreatMonitor 控制；开启后仅在 Cloud 连接期间上传威胁命中字段。泄露监控会在设备已关联且云连接就绪时读取现有监控数据；添加、移除邮箱和确认事件由用户操作触发。",
            )
            .small()
            .color(crate::material::text_secondary()),
        );

        if self.confirm_unlink {
            egui::Window::new("解除 Kudu Cloud 关联")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(context, |ui| {
                    ui.label("这会断开本机连接并清除本地保存的 API 密钥，不会在云端注销设备。");
                    ui.horizontal(|ui| {
                        if ui.button("返回").clicked() {
                            self.confirm_unlink = false;
                        }
                        if ui
                            .add_enabled(!self.busy, egui::Button::new("确认解除关联"))
                            .clicked()
                        {
                            self.confirm_unlink = false;
                            self.launch(CloudAction::Unlink);
                        }
                    });
                });
        }
    }

    fn launch(&mut self, action: CloudAction) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.message = None;
        let agent = Arc::clone(&self.agent);
        let (sender, receiver) = mpsc::channel();
        self.operation_receiver = Some(receiver);
        thread::spawn(move || {
            let result = match action {
                CloudAction::Link(api_key) => agent.link(&api_key),
                CloudAction::Reconnect => agent.reconnect(),
                CloudAction::Unlink => agent.unlink(),
            };
            let _ = sender.send(result);
        });
    }

    fn poll_operation(&mut self) {
        let Some(receiver) = self.operation_receiver.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(())) => {
                self.busy = false;
                self.message = Some((
                    true,
                    "操作已提交；状态会在私有频道订阅成功后更新。".to_owned(),
                ));
                self.operation_receiver = None;
            }
            Ok(Err(error)) => {
                self.busy = false;
                self.message = Some((false, error));
                self.operation_receiver = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.busy = false;
                self.message = Some((false, "Kudu Cloud 操作线程意外结束。".to_owned()));
                self.operation_receiver = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
}

impl Drop for KuduCloudPanel {
    fn drop(&mut self) {
        self.agent.shutdown();
    }
}

fn connection_color(state: KuduCloudConnectionState) -> Color32 {
    match state {
        KuduCloudConnectionState::Connected => Color32::from_rgb(36, 130, 80),
        KuduCloudConnectionState::Connecting => Color32::from_rgb(174, 115, 22),
        KuduCloudConnectionState::Disconnected => Color32::from_rgb(174, 115, 22),
        KuduCloudConnectionState::Error => Color32::from_rgb(183, 48, 52),
        KuduCloudConnectionState::Dormant => crate::material::text_secondary(),
    }
}
