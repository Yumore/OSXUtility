use app_core::android_device::{AndroidConnectionState, AndroidDeviceInfo};
use app_core::cancellation::CancellationToken;
use app_integration::{AndroidAdbCandidate, AndroidAdbProvider};
use app_material::ThemeMode;
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

enum AndroidDeviceEvent {
    Candidates(Vec<AndroidAdbCandidate>),
    Devices(Result<AndroidDeviceList, String>),
}

struct AndroidDeviceList {
    rows: Vec<AndroidDeviceRow>,
    total: usize,
}

struct AndroidDeviceRow {
    label: String,
    connection_state: AndroidConnectionState,
}

#[derive(Default)]
pub(super) struct AndroidDevicePanel {
    app_root: PathBuf,
    candidates: Vec<AndroidAdbCandidate>,
    selected_candidate: Option<usize>,
    devices: Vec<AndroidDeviceRow>,
    devices_total: usize,
    devices_loaded: bool,
    pending: Option<Receiver<AndroidDeviceEvent>>,
    notice: Option<Result<(), String>>,
    busy_message: Option<&'static str>,
}

impl AndroidDevicePanel {
    pub(super) fn new() -> Self {
        let app_root = std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));
        Self {
            app_root,
            ..Self::default()
        }
    }

    pub(super) fn poll(&mut self, context: &egui::Context) {
        let Some(receiver) = &self.pending else {
            return;
        };
        match receiver.try_recv() {
            Ok(AndroidDeviceEvent::Candidates(candidates)) => {
                self.candidates = candidates;
                self.selected_candidate = None;
                self.devices.clear();
                self.devices_loaded = false;
                self.notice = Some(Ok(()));
                self.pending = None;
                self.busy_message = None;
            }
            Ok(AndroidDeviceEvent::Devices(Ok(devices))) => {
                self.devices = devices.rows;
                self.devices_total = devices.total;
                self.devices_loaded = true;
                self.notice = Some(Ok(()));
                self.pending = None;
                self.busy_message = None;
            }
            Ok(AndroidDeviceEvent::Devices(Err(error))) => {
                self.devices.clear();
                self.devices_loaded = false;
                self.notice = Some(Err(error));
                self.pending = None;
                self.busy_message = None;
            }
            Err(TryRecvError::Disconnected) => {
                self.notice = Some(Err("Android 后台任务已意外结束，请重试。".to_owned()));
                self.pending = None;
                self.busy_message = None;
            }
            Err(TryRecvError::Empty) => {
                context.request_repaint_after(std::time::Duration::from_millis(100))
            }
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, theme: ThemeMode) {
        egui::ScrollArea::vertical()
            .id_salt("android_devices_page")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                crate::material_card(ui, theme, |ui| self.show_content(ui));
            });
    }

    fn show_content(&mut self, ui: &mut egui::Ui) {
        ui.heading("Android 设备");
        ui.label("只读取本机 ADB 候选和 adb devices -l 列表。本页不会自动选中设备、读取设备详情或更改手机设置。");
        ui.add_space(12.0);

        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.pending.is_none(), egui::Button::new("扫描 ADB"))
                .clicked()
            {
                self.start_candidate_scan();
            }

            let selected_candidate = self
                .selected_candidate
                .and_then(|index| self.candidates.get(index));
            let can_list_devices = self.pending.is_none()
                && selected_candidate.is_some_and(|candidate| candidate.usable);
            if ui
                .add_enabled(can_list_devices, egui::Button::new("读取设备列表"))
                .clicked()
            {
                self.start_device_scan();
            }
        });

        if let Some(message) = self.busy_message {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(message);
            });
        }

        ui.add_space(12.0);
        ui.strong("ADB 候选");
        if self.candidates.is_empty() {
            ui.label("尚未扫描。扫描结果只在当前页面内存中保留，不记录可执行文件路径。");
        } else {
            egui::ScrollArea::vertical()
                .id_salt("android_adb_candidates")
                .max_height(190.0)
                .show(ui, |ui| {
                    for (index, candidate) in self.candidates.iter().enumerate() {
                        let label = candidate.version.as_deref().map_or_else(
                            || format!("{} · 不可用", candidate.source.label()),
                            |version| {
                                let status = if candidate.usable {
                                    "可用"
                                } else {
                                    "不可用"
                                };
                                format!("{} · {version} · {status}", candidate.source.label())
                            },
                        );
                        ui.add_enabled_ui(candidate.usable, |ui| {
                            ui.radio_value(&mut self.selected_candidate, Some(index), label);
                        });
                    }
                });
            ui.small("候选路径和 ADB 诊断详情不会显示或写入历史记录。请选择一个可用 ADB，再手动读取设备列表。");
        }

        if let Some(result) = &self.notice {
            match result {
                Ok(()) if self.devices_loaded && !self.devices.is_empty() => {
                    ui.add_space(12.0);
                    ui.strong(format!("设备列表（共 {} 台）", self.devices_total));
                    for (index, device) in self.devices.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(format!("{}.", index + 1));
                            ui.label(&device.label);
                            ui.label(device.connection_state.label());
                        });
                    }
                    ui.small(
                        "设备序列号未显示或持久化。最多显示前 256 台；多台设备时本页仅列出状态，不会替你选择目标。",
                    );
                }
                Ok(()) if self.devices_loaded => {
                    ui.add_space(12.0);
                    ui.label("当前没有连接到 ADB 的 Android 设备。");
                }
                Ok(()) if self.candidates.is_empty() && self.pending.is_none() => {
                    ui.add_space(8.0);
                    ui.label("未找到可用的 ADB。请安装 Android Platform-Tools 后重新扫描。");
                }
                Err(error) => {
                    ui.add_space(8.0);
                    ui.colored_label(app_material::error(), error);
                }
                _ => {}
            }
        }
    }

    fn start_candidate_scan(&mut self) {
        if self.pending.is_some() {
            return;
        }
        let app_root = self.app_root.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let candidates = AndroidAdbProvider::new(app_root, None).resolve_candidates();
            let _ = sender.send(AndroidDeviceEvent::Candidates(candidates));
        });
        self.pending = Some(receiver);
        self.notice = None;
        self.devices.clear();
        self.devices_loaded = false;
        self.busy_message = Some("正在检查 ADB 候选…");
    }

    fn start_device_scan(&mut self) {
        if self.pending.is_some() {
            return;
        }
        let Some(candidate) = self
            .selected_candidate
            .and_then(|index| self.candidates.get(index))
            .filter(|candidate| candidate.usable)
            .cloned()
        else {
            return;
        };
        let app_root = self.app_root.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let provider = AndroidAdbProvider::new(app_root, None);
            let result = provider
                .list_devices_with_path(&candidate.path, &CancellationToken::default())
                .map(|devices| {
                    let total = devices.len();
                    let rows = devices
                        .into_iter()
                        .take(256)
                        .map(|device: AndroidDeviceInfo| AndroidDeviceRow {
                            label: device.redacted_label().chars().take(96).collect(),
                            connection_state: device.connection_state,
                        })
                        .collect();
                    AndroidDeviceList { rows, total }
                })
                .map_err(|_| "ADB 读取设备列表失败，请检查 ADB 服务与设备连接状态。".to_owned());
            let _ = sender.send(AndroidDeviceEvent::Devices(result));
        });
        self.pending = Some(receiver);
        self.notice = None;
        self.devices.clear();
        self.devices_loaded = false;
        self.busy_message = Some("正在读取设备列表…");
    }
}
