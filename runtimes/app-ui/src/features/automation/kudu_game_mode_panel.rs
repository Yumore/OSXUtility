use app_core::kudu_config::KuduSettingsProvider;
use app_core::kudu_game_mode::{
    KuduGameModeActivationResult, KuduGameModeConfig, KuduGameModeOptimization,
    KuduGameModeProvider, KuduGameModeRestoreResult, KuduGameModeStatus,
};
use eframe::egui::{self, Color32, RichText, TextEdit};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

const OPTIONS: &[(KuduGameModeOptimization, &str, &str)] = &[
    (KuduGameModeOptimization::ServiceWsearch, "禁用 Windows Search", "停止并暂时禁用 Windows 搜索索引服务。"),
    (KuduGameModeOptimization::ServiceSysmain, "禁用 SysMain", "停止并暂时禁用 SysMain 服务。"),
    (KuduGameModeOptimization::ServiceWuauserv, "禁用 Windows Update", "停止并暂时禁用 Windows Update 服务。"),
    (KuduGameModeOptimization::ServiceSpooler, "禁用打印后台处理", "停止并暂时禁用打印服务。"),
    (KuduGameModeOptimization::ServiceDiagtrack, "禁用诊断跟踪", "停止并暂时禁用 Connected User Experiences 服务。"),
    (KuduGameModeOptimization::ProcessKillBrowsers, "结束浏览器", "结束 Chrome、Firefox、Edge、Opera、Brave 和 Vivaldi。"),
    (KuduGameModeOptimization::ProcessKillChat, "结束聊天应用", "结束 Discord、Slack、Teams、Telegram、WhatsApp 等进程。"),
    (KuduGameModeOptimization::ProcessKillUpdaters, "结束更新程序", "结束常见软件更新进程。"),
    (KuduGameModeOptimization::ProcessKillCustom, "结束自定义进程", "结束下方自定义进程名匹配的程序。"),
    (KuduGameModeOptimization::MemoryClearStandby, "内存优化兼容项", "旧版仅对临时 PowerShell 进程执行 .NET GC，不能清理系统待机内存；Rust 版保留为无操作兼容项。"),
    (KuduGameModeOptimization::SystemFocusAssist, "关闭通知", "暂时关闭 Windows 横幅通知，并记录原值。"),
    (KuduGameModeOptimization::SystemPowerPlan, "高性能电源计划", "切换为高性能计划，并记录原有计划。"),
    (KuduGameModeOptimization::SystemPreventSleep, "阻止休眠和显示器关闭", "游戏模式期间保持系统与显示器唤醒。"),
    (KuduGameModeOptimization::SystemDisableGameBar, "关闭游戏录制", "暂时关闭 Game DVR 捕获设置。"),
    (KuduGameModeOptimization::SystemDisableFseOpt, "关闭全屏优化", "暂时调整 Windows 全屏游戏优化设置。"),
    (KuduGameModeOptimization::SystemDisableTransparency, "关闭透明效果", "暂时关闭 Windows 界面透明效果。"),
    (KuduGameModeOptimization::NetworkFlushDns, "刷新 DNS 缓存", "运行 ipconfig /flushdns；此操作不可撤销。"),
    (KuduGameModeOptimization::NetworkDisableNagle, "关闭 Nagle 算法", "暂时调整网络接口 TCP 设置；需要管理员权限并记录原值。"),
];

type ConfigLoadReceiver = mpsc::Receiver<Result<(KuduGameModeConfig, KuduGameModeStatus), String>>;
type SaveReceiver = mpsc::Receiver<Result<(), String>>;
type ActivateReceiver = mpsc::Receiver<Result<KuduGameModeActivationResult, String>>;
type DeactivateReceiver = mpsc::Receiver<Result<KuduGameModeRestoreResult, String>>;
type DetectReceiver = mpsc::Receiver<Result<Option<String>, String>>;
type StatusReceiver = mpsc::Receiver<Result<KuduGameModeStatus, String>>;

pub struct KuduGameModePanel {
    provider: Arc<dyn KuduGameModeProvider>,
    settings_provider: Arc<dyn KuduSettingsProvider>,
    config: KuduGameModeConfig,
    process_kill_input: String,
    game_process_input: String,
    config_loaded: bool,
    config_load_started: bool,
    config_load_receiver: Option<ConfigLoadReceiver>,
    save_receiver: Option<SaveReceiver>,
    activate_receiver: Option<ActivateReceiver>,
    deactivate_receiver: Option<DeactivateReceiver>,
    detect_receiver: Option<DetectReceiver>,
    status_receiver: Option<StatusReceiver>,
    status: Option<KuduGameModeStatus>,
    loading: bool,
    saving: bool,
    activating: bool,
    deactivating: bool,
    confirm_activation: bool,
    detected_game: Option<String>,
    pending_auto_game: Option<String>,
    suppressed_game: Option<String>,
    next_detection: Instant,
    next_status_refresh: Instant,
    error: Option<String>,
    message: Option<String>,
    result_summary: Option<String>,
}

impl KuduGameModePanel {
    pub fn new(
        provider: Arc<dyn KuduGameModeProvider>,
        settings_provider: Arc<dyn KuduSettingsProvider>,
    ) -> Self {
        Self {
            provider,
            settings_provider,
            config: KuduGameModeConfig::default(),
            process_kill_input: String::new(),
            game_process_input: String::new(),
            config_loaded: false,
            config_load_started: false,
            config_load_receiver: None,
            save_receiver: None,
            activate_receiver: None,
            deactivate_receiver: None,
            detect_receiver: None,
            status_receiver: None,
            status: None,
            loading: false,
            saving: false,
            activating: false,
            deactivating: false,
            confirm_activation: false,
            detected_game: None,
            pending_auto_game: None,
            suppressed_game: None,
            next_detection: Instant::now(),
            next_status_refresh: Instant::now() + Duration::from_secs(10),
            error: None,
            message: None,
            result_summary: None,
        }
    }

    pub fn poll(&mut self, context: &egui::Context) {
        if !self.config_load_started {
            self.start_load();
        }
        if let Some(receiver) = &self.config_load_receiver {
            match receiver.try_recv() {
                Ok(Ok((config, status))) => {
                    self.process_kill_input = config.custom_process_kill_list.join("\n");
                    self.game_process_input = config.custom_game_processes.join("\n");
                    self.config = config;
                    self.status = Some(status);
                    self.config_loaded = true;
                    self.loading = false;
                    self.error = None;
                    self.config_load_receiver = None;
                }
                Ok(Err(error)) => {
                    self.error = Some(error);
                    self.loading = false;
                    self.config_load_receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("读取游戏模式配置的线程意外结束。".to_owned());
                    self.loading = false;
                    self.config_load_receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.save_receiver {
            match receiver.try_recv() {
                Ok(Ok(())) => {
                    self.message = Some("游戏模式配置已保存到 Kudu 用户配置。".to_owned());
                    self.error = None;
                    self.saving = false;
                    self.save_receiver = None;
                }
                Ok(Err(error)) => {
                    self.error = Some(error);
                    self.saving = false;
                    self.save_receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("保存游戏模式配置的线程意外结束。".to_owned());
                    self.saving = false;
                    self.save_receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.activate_receiver {
            match receiver.try_recv() {
                Ok(Ok(result)) => {
                    self.result_summary = Some(format!(
                        "启用完成：成功 {} 项，失败 {} 项。{}",
                        result.succeeded,
                        result.failed,
                        result.errors.first().map_or(String::new(), |error| {
                            format!(" 首个错误：{}", error.reason)
                        })
                    ));
                    self.error = (result.succeeded == 0 && result.failed > 0).then(|| {
                        result
                            .errors
                            .first()
                            .map(|error| error.reason.clone())
                            .unwrap_or_default()
                    });
                    self.message = None;
                    self.status = result.snapshot.as_ref().map(|snapshot| snapshot.status());
                    if result.succeeded > 0 {
                        self.detected_game = self.pending_auto_game.take();
                    } else {
                        self.pending_auto_game = None;
                        self.detected_game = None;
                    }
                    self.activating = false;
                    self.activate_receiver = None;
                    self.refresh_status();
                }
                Ok(Err(error)) => {
                    self.error = Some(error);
                    self.pending_auto_game = None;
                    self.detected_game = None;
                    self.activating = false;
                    self.activate_receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("启用游戏模式的线程意外结束。".to_owned());
                    self.pending_auto_game = None;
                    self.detected_game = None;
                    self.activating = false;
                    self.activate_receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.deactivate_receiver {
            match receiver.try_recv() {
                Ok(Ok(result)) => {
                    self.result_summary = Some(format!(
                        "恢复完成：成功 {} 项，失败 {} 项。{}",
                        result.restored,
                        result.failed,
                        result.errors.first().map_or(String::new(), |error| {
                            format!(" 首个错误：{}", error.reason)
                        })
                    ));
                    self.error = (result.failed > 0).then(|| {
                        result
                            .errors
                            .first()
                            .map(|error| error.reason.clone())
                            .unwrap_or_default()
                    });
                    self.message = None;
                    self.status = None;
                    self.deactivating = false;
                    self.deactivate_receiver = None;
                    self.refresh_status();
                }
                Ok(Err(error)) => {
                    self.error = Some(error);
                    self.deactivating = false;
                    self.deactivate_receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("恢复游戏模式的线程意外结束。".to_owned());
                    self.deactivating = false;
                    self.deactivate_receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.detect_receiver {
            match receiver.try_recv() {
                Ok(Ok(game)) => {
                    self.handle_detection_result(game);
                    self.detect_receiver = None;
                }
                Ok(Err(error)) => {
                    self.error = Some(error);
                    self.detect_receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("游戏进程检测线程意外结束。".to_owned());
                    self.detect_receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.status_receiver {
            match receiver.try_recv() {
                Ok(Ok(status)) => {
                    self.status = Some(status);
                    self.status_receiver = None;
                }
                Ok(Err(error)) => {
                    self.error = Some(error);
                    self.status_receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("读取游戏模式状态的线程意外结束。".to_owned());
                    self.status_receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        if self.config_loaded
            && self.config.auto_detect
            && self.detect_receiver.is_none()
            && Instant::now() >= self.next_detection
        {
            self.start_detection();
            self.next_detection = Instant::now() + Duration::from_secs(10);
        }
        if self.config_loaded
            && self.status_receiver.is_none()
            && Instant::now() >= self.next_status_refresh
        {
            self.refresh_status();
            self.next_status_refresh = Instant::now() + Duration::from_secs(10);
        }
        if self.is_busy() {
            context.request_repaint_after(Duration::from_millis(200));
        }
    }

    pub fn is_busy(&self) -> bool {
        self.loading || self.saving || self.activating || self.deactivating
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        ui.label("按需应用 Windows 游戏优化；每次可恢复设置都会先记录原始值，恢复未完成时可在恢复中心重试。");
        if self.loading {
            return;
        }
        if let Some(error) = &self.error {
            ui.colored_label(crate::material::error(), error);
        }
        if let Some(message) = &self.message {
            ui.colored_label(crate::material::success(), message);
        }
        if let Some(summary) = &self.result_summary {
            ui.label(RichText::new(summary).strong());
        }
        self.render_status(ui);
        let active = self.status.as_ref().is_some_and(|status| status.active);
        let pending = self
            .status
            .as_ref()
            .is_some_and(|status| status.pending_restore);
        let can_edit = self.config_loaded && !self.is_busy() && !active && !pending;
        let mut changed = false;

        ui.add_enabled_ui(can_edit, |ui| {
            ui.group(|ui| {
                ui.label(RichText::new("服务").strong());
                for (optimization, label, description) in OPTIONS.iter().take(5) {
                    changed |=
                        render_option(ui, &mut self.config, *optimization, label, description);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.group(|ui| {
                    ui.set_min_width(300.0);
                    ui.label(RichText::new("进程").strong());
                    for (optimization, label, description) in &OPTIONS[5..9] {
                        changed |=
                            render_option(ui, &mut self.config, *optimization, label, description);
                    }
                    ui.label("自定义进程名（每行一个，也可用逗号分隔）");
                    changed |= ui
                        .add(TextEdit::multiline(&mut self.process_kill_input).desired_rows(3))
                        .changed();
                    if changed {
                        self.config.custom_process_kill_list =
                            parse_name_list(&self.process_kill_input);
                    }
                });
                ui.group(|ui| {
                    ui.set_min_width(300.0);
                    ui.label(RichText::new("内存").strong());
                    let (optimization, label, description) = OPTIONS[9];
                    changed |=
                        render_option(ui, &mut self.config, optimization, label, description);
                });
            });
            ui.horizontal_wrapped(|ui| {
                ui.group(|ui| {
                    ui.set_min_width(300.0);
                    ui.label(RichText::new("系统").strong());
                    for (optimization, label, description) in &OPTIONS[10..16] {
                        changed |=
                            render_option(ui, &mut self.config, *optimization, label, description);
                    }
                });
                ui.group(|ui| {
                    ui.set_min_width(300.0);
                    ui.label(RichText::new("网络").strong());
                    for (optimization, label, description) in &OPTIONS[16..18] {
                        changed |=
                            render_option(ui, &mut self.config, *optimization, label, description);
                    }
                });
            });
            ui.separator();
            changed |= ui
                .checkbox(&mut self.config.auto_detect, "检测到游戏进程时自动启用")
                .changed();
            changed |= ui
                .checkbox(&mut self.config.auto_deactivate, "游戏进程退出后自动恢复")
                .changed();
            ui.label("自动检测游戏进程名（每行一个，也可用逗号分隔；留空时仅使用内置列表）");
            changed |= ui
                .add(TextEdit::multiline(&mut self.game_process_input).desired_rows(3))
                .changed();
            if changed {
                self.config.custom_game_processes = parse_name_list(&self.game_process_input);
                self.message = Some("设置有未保存的更改。".to_owned());
            }
        });

        ui.horizontal(|ui| {
            if ui
                .add_enabled(can_edit && !self.saving, egui::Button::new("保存设置"))
                .clicked()
            {
                self.start_save();
            }
            if ui
                .add_enabled(
                    can_edit && !self.activating,
                    egui::Button::new("启用游戏模式"),
                )
                .clicked()
            {
                if let Err(error) = self.config.validate() {
                    self.error = Some(error.to_owned());
                } else if self.config.enabled_optimizations.is_empty() {
                    self.error = Some("至少选择一项优化后才能启用。".to_owned());
                } else {
                    self.confirm_activation = true;
                }
            }
            if ui
                .add_enabled(active && !self.is_busy(), egui::Button::new("恢复设置"))
                .clicked()
            {
                if let Some(game) = self.detected_game.clone() {
                    self.suppressed_game = Some(game);
                }
                self.start_deactivation();
            }
            if ui
                .add_enabled(pending && !self.is_busy(), egui::Button::new("重试恢复"))
                .clicked()
            {
                self.start_deactivation();
            }
            if ui
                .add_enabled(!self.is_busy(), egui::Button::new("重新读取"))
                .clicked()
            {
                self.config_loaded = false;
                self.config_load_started = false;
                self.error = None;
            }
        });

        if self.confirm_activation {
            egui::Window::new("确认启用游戏模式")
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.label("选中的优化可能会结束应用进程、停止 Windows 服务并调整系统设置。可恢复项目会先保存原值；DNS 刷新和已结束的进程无法撤销。");
                    ui.horizontal(|ui| {
                        if ui.button("返回检查").clicked() {
                            self.confirm_activation = false;
                        }
                        if ui.button("确认并启用").clicked() {
                            self.confirm_activation = false;
                            self.start_activation(false);
                        }
                    });
                });
        }
    }

    fn render_status(&self, ui: &mut egui::Ui) {
        let Some(status) = &self.status else {
            ui.label("运行状态尚未读取。");
            return;
        };
        if status.active {
            ui.colored_label(Color32::from_rgb(193, 58, 60), "游戏模式正在运行");
            if let Some(time) = &status.activated_at {
                ui.label(format!("启用时间：{time}"));
            }
            if let Some(game) = &self.detected_game {
                ui.label(format!("检测到游戏进程：{game}"));
            }
        } else if status.pending_restore {
            ui.colored_label(Color32::from_rgb(179, 107, 0), "有设置尚未恢复");
            if let Some(reason) = &status.pending_reason {
                ui.label(format!("待恢复原因：{reason}"));
            }
        } else {
            ui.colored_label(crate::material::success(), "游戏模式就绪");
        }
    }

    fn start_load(&mut self) {
        self.config_load_started = true;
        self.loading = true;
        let settings = Arc::clone(&self.settings_provider);
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.config_load_receiver = Some(receiver);
        thread::spawn(move || {
            let result = (|| {
                let raw = settings.read_config()?;
                let config = raw
                    .as_ref()
                    .and_then(|root| root.get("settings"))
                    .and_then(|value| value.get("gameMode"))
                    .cloned()
                    .map(serde_json::from_value::<KuduGameModeConfig>)
                    .transpose()
                    .map_err(|error| format!("解析游戏模式配置失败：{error}"))?
                    .unwrap_or_default();
                config.validate().map_err(str::to_owned)?;
                let status = provider.status()?;
                Ok((config, status))
            })();
            let _ = sender.send(result);
        });
    }

    fn start_save(&mut self) {
        if let Err(error) = self.config.validate() {
            self.error = Some(error.to_owned());
            return;
        }
        self.saving = true;
        self.message = None;
        self.error = None;
        let settings = Arc::clone(&self.settings_provider);
        let config = self.config.clone();
        let (sender, receiver) = mpsc::channel();
        self.save_receiver = Some(receiver);
        thread::spawn(move || {
            let result = persist_config(settings.as_ref(), &config);
            let _ = sender.send(result);
        });
    }

    fn start_activation(&mut self, automatic: bool) {
        if self.is_busy() || !self.config_loaded {
            return;
        }
        if !automatic {
            self.pending_auto_game = None;
        }
        self.activating = true;
        self.message = None;
        self.error = None;
        self.result_summary = None;
        let settings = Arc::clone(&self.settings_provider);
        let provider = Arc::clone(&self.provider);
        let config = self.config.clone();
        let (sender, receiver) = mpsc::channel();
        self.activate_receiver = Some(receiver);
        thread::spawn(move || {
            let result = persist_config(settings.as_ref(), &config)
                .and_then(|()| provider.activate(&config));
            let _ = sender.send(result);
        });
    }

    fn start_deactivation(&mut self) {
        if self.is_busy() {
            return;
        }
        self.deactivating = true;
        self.message = None;
        self.error = None;
        self.result_summary = None;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.deactivate_receiver = Some(receiver);
        thread::spawn(move || {
            let _ = sender.send(provider.deactivate());
        });
    }

    fn start_detection(&mut self) {
        let provider = Arc::clone(&self.provider);
        let custom_processes = self.config.custom_game_processes.clone();
        let (sender, receiver) = mpsc::channel();
        self.detect_receiver = Some(receiver);
        thread::spawn(move || {
            let _ = sender.send(provider.detect_running_game(&custom_processes));
        });
    }

    fn handle_detection_result(&mut self, game: Option<String>) {
        match game {
            Some(game) => {
                if self.detected_game.is_some() {
                    return;
                }
                if self
                    .suppressed_game
                    .as_deref()
                    .is_some_and(|suppressed| suppressed.eq_ignore_ascii_case(&game))
                {
                    return;
                }
                if self.status.as_ref().is_some_and(|status| status.active) {
                    self.detected_game = Some(game);
                } else if self.config.auto_detect
                    && !self.is_busy()
                    && !self
                        .status
                        .as_ref()
                        .is_some_and(|status| status.pending_restore)
                    && !self.config.enabled_optimizations.is_empty()
                {
                    self.pending_auto_game = Some(game);
                    self.start_activation(true);
                }
            }
            None => {
                self.suppressed_game = None;
                if self.detected_game.take().is_some()
                    && self.config.auto_deactivate
                    && self.status.as_ref().is_some_and(|status| status.active)
                    && !self.is_busy()
                {
                    self.start_deactivation();
                }
            }
        }
    }

    fn refresh_status(&mut self) {
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.status_receiver = Some(receiver);
        thread::spawn(move || {
            let _ = sender.send(provider.status());
        });
    }
}

fn render_option(
    ui: &mut egui::Ui,
    config: &mut KuduGameModeConfig,
    optimization: KuduGameModeOptimization,
    label: &str,
    description: &str,
) -> bool {
    let mut selected = config.enabled_optimizations.contains(&optimization);
    let response = ui.checkbox(&mut selected, label).on_hover_text(description);
    if response.changed() {
        if selected {
            config.enabled_optimizations.push(optimization);
        } else {
            config
                .enabled_optimizations
                .retain(|item| *item != optimization);
        }
        true
    } else {
        false
    }
}

fn parse_name_list(value: &str) -> Vec<String> {
    let mut names = Vec::new();
    for name in value.split(['\n', ',', ';']) {
        let name = name.trim();
        if !name.is_empty()
            && !names
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(name))
        {
            names.push(name.to_owned());
        }
    }
    names
}

fn persist_config(
    provider: &dyn KuduSettingsProvider,
    config: &KuduGameModeConfig,
) -> Result<(), String> {
    config.validate().map_err(str::to_owned)?;
    provider
        .update_setting(
            "gameMode",
            serde_json::to_value(config)
                .map_err(|error| format!("序列化游戏模式配置失败：{error}"))?,
        )
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::{parse_name_list, OPTIONS};
    use app_core::kudu_game_mode::KuduGameModeOptimization;

    #[test]
    fn process_name_lists_accept_lines_and_delimiters_without_duplicates() {
        assert_eq!(
            parse_name_list("game.exe, helper\nGAME.EXE; worker"),
            vec!["game.exe", "helper", "worker"]
        );
    }

    #[test]
    fn every_legacy_optimization_has_a_single_ui_entry() {
        assert_eq!(OPTIONS.len(), 18);
        assert_eq!(
            OPTIONS
                .iter()
                .filter(|entry| entry.0 == KuduGameModeOptimization::NetworkFlushDns)
                .count(),
            1
        );
    }
}
