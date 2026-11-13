use app_core::android_device::{AndroidConnectionState, AndroidDeviceInfo};
use app_core::android_diagnostics::{AndroidDeviceCheckSummary, AndroidDeviceLockState};
use app_core::android_status::{
    AndroidStatusBuildMatch, AndroidStatusRecipeImplementation, AndroidStatusRecipeMatch,
};
use app_core::cancellation::CancellationToken;
use app_integration::{
    AndroidAdbCandidate, AndroidAdbProvider, AndroidDeviceSession, AndroidDiagnosticsProvider,
};
use app_material::ThemeMode;
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

enum AndroidDeviceEvent {
    Candidates(Result<Vec<AndroidAdbCandidate>, String>),
    Devices(Result<AndroidDeviceList, String>),
    Status(Result<AndroidDeviceCheckSummary, String>),
}

struct AndroidDeviceList {
    rows: Vec<AndroidDeviceRow>,
    total: usize,
}

struct AndroidDeviceRow {
    serial: Option<String>,
    label: String,
    connection_state: AndroidConnectionState,
}

#[derive(Default)]
pub(super) struct AndroidDevicePanel {
    app_root: PathBuf,
    candidates: Vec<AndroidAdbCandidate>,
    selected_candidate: Option<usize>,
    selected_device: Option<usize>,
    devices: Vec<AndroidDeviceRow>,
    devices_total: usize,
    devices_loaded: bool,
    pending: Option<Receiver<AndroidDeviceEvent>>,
    active_cancellation: Option<CancellationToken>,
    device_check: Option<Result<AndroidDeviceCheckSummary, String>>,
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
            Ok(AndroidDeviceEvent::Candidates(Ok(candidates))) => {
                self.candidates = candidates;
                self.selected_candidate = None;
                self.selected_device = None;
                self.devices.clear();
                self.devices_loaded = false;
                self.device_check = None;
                self.notice = Some(Ok(()));
                self.pending = None;
                self.active_cancellation = None;
                self.busy_message = None;
            }
            Ok(AndroidDeviceEvent::Candidates(Err(error))) => {
                self.candidates.clear();
                self.selected_candidate = None;
                self.clear_device_results();
                self.notice = Some(Err(error));
                self.pending = None;
                self.active_cancellation = None;
                self.busy_message = None;
            }
            Ok(AndroidDeviceEvent::Devices(Ok(devices))) => {
                self.devices = devices.rows;
                self.devices_total = devices.total;
                self.devices_loaded = true;
                self.selected_device = None;
                self.device_check = None;
                self.notice = Some(Ok(()));
                self.pending = None;
                self.active_cancellation = None;
                self.busy_message = None;
            }
            Ok(AndroidDeviceEvent::Devices(Err(error))) => {
                self.devices.clear();
                self.devices_loaded = false;
                self.selected_device = None;
                self.device_check = None;
                self.notice = Some(Err(error));
                self.pending = None;
                self.active_cancellation = None;
                self.busy_message = None;
            }
            Ok(AndroidDeviceEvent::Status(Ok(summary))) => {
                self.device_check = Some(Ok(summary));
                self.pending = None;
                self.active_cancellation = None;
                self.busy_message = None;
            }
            Ok(AndroidDeviceEvent::Status(Err(error))) => {
                self.device_check = Some(Err(error));
                self.pending = None;
                self.active_cancellation = None;
                self.busy_message = None;
            }
            Err(TryRecvError::Disconnected) => {
                self.notice = Some(Err("Android 后台任务已意外结束，请重试。".to_owned()));
                self.pending = None;
                self.active_cancellation = None;
                self.busy_message = None;
            }
            Err(TryRecvError::Empty) => {
                context.request_repaint_after(std::time::Duration::from_millis(100))
            }
        }
    }

    pub(super) fn clear_if_inactive(&mut self) {
        if let Some(cancellation) = self.active_cancellation.take() {
            cancellation.cancel();
        }
        self.pending = None;
        self.candidates.clear();
        self.selected_candidate = None;
        self.notice = None;
        self.busy_message = None;
        self.clear_device_results();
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
        ui.label(
            "只读取 ADB 候选、连接列表和你明确选择的设备状态。本页不会自动选中设备或更改手机设置。",
        );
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

            let can_check_device = self.pending.is_none()
                && self
                    .selected_device
                    .and_then(|index| self.devices.get(index))
                    .is_some_and(|device| device.serial.is_some());
            if ui
                .add_enabled(can_check_device, egui::Button::new("检查所选设备状态"))
                .clicked()
            {
                self.start_device_check();
            }

            if let Some(cancellation) = &self.active_cancellation {
                if ui.button("取消当前任务").clicked() {
                    cancellation.cancel();
                }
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
        let mut adb_candidate_changed = false;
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
                        adb_candidate_changed |= ui
                            .add_enabled_ui(candidate.usable && self.pending.is_none(), |ui| {
                                ui.radio_value(&mut self.selected_candidate, Some(index), label)
                            })
                            .inner
                            .changed();
                    }
                });
            ui.small("候选路径和 ADB 诊断详情不会显示或写入历史记录。请选择一个可用 ADB，再手动读取设备列表。");
        }
        if adb_candidate_changed {
            self.clear_device_results();
        }

        let mut device_selection_changed = false;
        if let Some(result) = &self.notice {
            match result {
                Ok(()) if self.devices_loaded && !self.devices.is_empty() => {
                    ui.add_space(12.0);
                    ui.strong(format!("设备列表（共 {} 台）", self.devices_total));
                    for (index, device) in self.devices.iter().enumerate() {
                        let label = format!(
                            "{}. {} · {}",
                            index + 1,
                            device.label,
                            device.connection_state.label()
                        );
                        ui.horizontal(|ui| {
                            if device.serial.is_some() {
                                device_selection_changed |= ui
                                    .add_enabled_ui(self.pending.is_none(), |ui| {
                                        ui.radio_value(
                                            &mut self.selected_device,
                                            Some(index),
                                            label,
                                        )
                                    })
                                    .inner
                                    .changed();
                            } else {
                                ui.label(label);
                            }
                        });
                    }
                    ui.small(
                        "设备序列号不显示、不写日志或持久化。最多显示前 256 台；只有已授权设备可供手动选择。",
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
        if device_selection_changed {
            self.device_check = None;
        }

        if let Some(result) = &self.device_check {
            ui.add_space(12.0);
            ui.separator();
            ui.strong("设备状态摘要");
            match result {
                Ok(summary) => render_device_check(ui, summary),
                Err(error) => {
                    ui.colored_label(app_material::error(), error);
                }
            }
        }
    }

    fn start_candidate_scan(&mut self) {
        if self.pending.is_some() {
            return;
        }
        let app_root = self.app_root.clone();
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = AndroidAdbProvider::new(app_root, None)
                .resolve_candidates_with_cancellation(&worker_cancellation)
                .map_err(|_| "ADB 候选扫描已取消或中断。".to_owned());
            let _ = sender.send(AndroidDeviceEvent::Candidates(result));
        });
        self.pending = Some(receiver);
        self.active_cancellation = Some(cancellation);
        self.notice = None;
        self.devices.clear();
        self.selected_device = None;
        self.devices_loaded = false;
        self.device_check = None;
        self.busy_message = Some("正在检查 ADB 候选…");
    }

    fn clear_device_results(&mut self) {
        self.notice = None;
        self.devices.clear();
        self.devices_total = 0;
        self.devices_loaded = false;
        self.selected_device = None;
        self.device_check = None;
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
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let provider = AndroidAdbProvider::new(app_root, None);
            let result = provider
                .list_devices_with_path(&candidate.path, &worker_cancellation)
                .map(|devices| {
                    let total = devices.len();
                    let rows = devices
                        .into_iter()
                        .take(256)
                        .map(|device: AndroidDeviceInfo| {
                            let label = device.redacted_label().chars().take(96).collect();
                            let serial = (device.connection_state
                                == AndroidConnectionState::Device)
                                .then_some(device.serial);
                            AndroidDeviceRow {
                                serial,
                                label,
                                connection_state: device.connection_state,
                            }
                        })
                        .collect();
                    AndroidDeviceList { rows, total }
                })
                .map_err(|_| "ADB 读取设备列表失败，请检查 ADB 服务与设备连接状态。".to_owned());
            let _ = sender.send(AndroidDeviceEvent::Devices(result));
        });
        self.pending = Some(receiver);
        self.active_cancellation = Some(cancellation);
        self.notice = None;
        self.devices.clear();
        self.selected_device = None;
        self.devices_loaded = false;
        self.device_check = None;
        self.busy_message = Some("正在读取设备列表…");
    }

    fn start_device_check(&mut self) {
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
        let Some(serial) = self
            .selected_device
            .and_then(|index| self.devices.get(index))
            .and_then(|device| device.serial.clone())
        else {
            return;
        };
        let app_root = self.app_root.clone();
        let cancellation = CancellationToken::default();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let adb = AndroidAdbProvider::new_with_explicit_path(app_root, candidate.path);
            let result = adb
                .list_devices(&worker_cancellation)
                .and_then(|devices| {
                    let device = devices
                        .into_iter()
                        .find(|device| {
                            device.serial == serial
                                && device.connection_state == AndroidConnectionState::Device
                        })
                        .ok_or_else(|| {
                            app_core::error::AppError::new(
                                "所选设备已断开或未授权；请重新读取设备列表。",
                            )
                        })?;
                    let session =
                        AndroidDeviceSession::new(adb, serial, worker_cancellation.clone())?;
                    AndroidDiagnosticsProvider.check(&session, &device, &worker_cancellation)
                })
                .map_err(|_| "读取 Android 状态失败，请检查设备连接后重试。".to_owned());
            let _ = sender.send(AndroidDeviceEvent::Status(result));
        });
        self.pending = Some(receiver);
        self.active_cancellation = Some(cancellation);
        self.device_check = None;
        self.busy_message = Some("正在读取所选设备状态…");
    }
}

fn render_device_check(ui: &mut egui::Ui, summary: &AndroidDeviceCheckSummary) {
    ui.label(format!(
        "设备：{} {}",
        summary.brand.as_deref().unwrap_or("未知品牌"),
        summary.model.as_deref().unwrap_or("未知型号")
    ));
    ui.label(format!(
        "Android：{} · Build：{} · 厂商系统：{}",
        summary.android_release.as_deref().unwrap_or("未知"),
        summary.build.as_deref().unwrap_or("未知"),
        summary.vendor_os_version.as_deref().unwrap_or("未知")
    ));
    ui.label(format!(
        "锁屏状态：{}",
        lock_state_label(summary.lock_state)
    ));
    ui.label(format!(
        "开发者选项：{} · 插电常亮值：{}",
        summary
            .developer_options_enabled
            .map_or("未知", |enabled| if enabled {
                "已开启"
            } else {
                "未开启"
            }),
        summary
            .stay_on_while_plugged_in
            .map_or_else(|| "未知".to_owned(), |value| value.to_string())
    ));
    ui.label(format!(
        "本地配方匹配：{} · Build 匹配：{} · 实现状态：{}",
        recipe_match_label(summary.recipe_match),
        build_match_label(summary.build_match),
        summary
            .implementation
            .map_or("无匹配配方", recipe_implementation_label)
    ));
    ui.label(format!(
        "来源步骤：{} · 已映射动作：{} · 安全模式：{}",
        summary.source_step_count,
        summary.mapped_action_count,
        if summary.safe_mode {
            "开启"
        } else {
            "关闭"
        }
    ));
    ui.small("只读状态检查不执行配方或清理。输入拦截状态尚未核实；配方映射数量仅表示静态覆盖，不代表可安全执行。");
}

fn lock_state_label(state: AndroidDeviceLockState) -> &'static str {
    match state {
        AndroidDeviceLockState::Locked => "已锁定",
        AndroidDeviceLockState::Unlocked => "已解锁",
        AndroidDeviceLockState::Unknown => "未知",
    }
}

fn recipe_match_label(value: AndroidStatusRecipeMatch) -> &'static str {
    match value {
        AndroidStatusRecipeMatch::ExactModel => "型号匹配",
        AndroidStatusRecipeMatch::SameBrandFallback => "同品牌参考",
        AndroidStatusRecipeMatch::Unsupported => "不支持",
    }
}

fn build_match_label(value: AndroidStatusBuildMatch) -> &'static str {
    match value {
        AndroidStatusBuildMatch::Unspecified => "未指定",
        AndroidStatusBuildMatch::Matched => "匹配",
        AndroidStatusBuildMatch::Mismatch => "不匹配",
        AndroidStatusBuildMatch::DeviceVersionUnavailable => "设备版本未知",
    }
}

fn recipe_implementation_label(value: AndroidStatusRecipeImplementation) -> &'static str {
    match value {
        AndroidStatusRecipeImplementation::DiagnosticOnly => "仅诊断",
        AndroidStatusRecipeImplementation::PartiallyMigrated => "部分迁移",
        AndroidStatusRecipeImplementation::Executable => "可执行",
    }
}
