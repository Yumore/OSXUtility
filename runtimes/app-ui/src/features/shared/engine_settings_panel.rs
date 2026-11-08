use crate::engine_preferences::{EnginePreferences, ScanEngine};
use app_core::kudu_config::KuduSettingsProvider;
use app_core::kudu_software_updater::{SoftwarePackageManager, WINDOWS_SOFTWARE_MANAGERS};
use std::sync::{mpsc, Arc};

struct EngineReadinessSnapshot {
    scan: Vec<(ScanEngine, Result<app_core::combined_scan::CombinedScanReadiness, String>)>,
    software: Option<Result<Vec<app_core::kudu_software_updater::SoftwarePackageManagerStatus>, String>>,
}

pub struct EngineSettingsPanel {
    provider: Arc<dyn KuduSettingsProvider>,
    preferences: EnginePreferences,
    previous_preferences: Option<EnginePreferences>,
    save_receiver: Option<mpsc::Receiver<Result<(), String>>>,
    readiness_receiver: Option<mpsc::Receiver<Result<EngineReadinessSnapshot, String>>>,
    readiness: Option<EngineReadinessSnapshot>,
    readiness_error: Option<String>,
    combined_scanner: Arc<dyn app_core::combined_scan::CombinedScanner>,
    software_updater: Arc<dyn app_core::kudu_software_updater::KuduSoftwareUpdaterProvider>,
    font_settings_panel: crate::font_settings_panel::FontSettingsPanel,
    task_handle: crate::background_task_center::BackgroundTaskHandle,
    error: Option<String>,
}

impl EngineSettingsPanel {
    pub fn new(
        provider: Arc<dyn KuduSettingsProvider>,
        combined_scanner: Arc<dyn app_core::combined_scan::CombinedScanner>,
        software_updater: Arc<dyn app_core::kudu_software_updater::KuduSoftwareUpdaterProvider>,
        task_handle: crate::background_task_center::BackgroundTaskHandle,
    ) -> Self {
        let (preferences, error) = match EnginePreferences::load(provider.as_ref()) {
            Ok(preferences) => (preferences, None),
            Err(error) => (EnginePreferences::default(), Some(error)),
        };
        Self {
            provider,
            preferences,
            previous_preferences: None,
            save_receiver: None,
            readiness_receiver: None,
            readiness: None,
            readiness_error: None,
            combined_scanner,
            software_updater,
            font_settings_panel: crate::font_settings_panel::FontSettingsPanel::default(),
            task_handle,
            error,
        }
    }

    pub fn preferences(&self) -> EnginePreferences {
        self.preferences
    }

    pub fn scan_readiness_summary(&self) -> Option<(String, bool)> {
        if let Some(error) = &self.readiness_error {
            return Some((format!("扫描引擎状态读取失败：{error}"), true));
        }
        let readiness = self.readiness.as_ref()?;
        let mut ready = Vec::new();
        let mut skipped = Vec::new();
        for (engine, result) in &readiness.scan {
            if self
                .preferences
                .scan_default
                .is_some_and(|selected| selected != *engine)
            {
                continue;
            }
            match result {
                Ok(state) if state.ready => ready.push(engine.label()),
                Ok(state) => skipped.push(format!(
                    "{} 未就绪：{}",
                    engine.label(),
                    state.details.join("、")
                )),
                Err(error) => skipped.push(format!("{} 检查失败：{error}", engine.label())),
            }
        }
        let default = self
            .preferences
            .scan_default
            .map_or("自动（依次运行已就绪引擎）", ScanEngine::label);
        let summary = format!(
            "默认：{default} · 就绪：{} · 跳过：{}",
            if ready.is_empty() {
                "无".to_owned()
            } else {
                ready.join("、")
            },
            if skipped.is_empty() {
                "无".to_owned()
            } else {
                skipped.join("；")
            }
        );
        Some((summary, ready.is_empty()))
    }

    pub fn is_busy(&self) -> bool {
        self.save_receiver.is_some() || self.readiness_receiver.is_some()
    }

    pub fn poll_background(&mut self, context: &eframe::egui::Context) {
        self.poll_save(context);
        self.poll_readiness(context);
    }

    pub fn show(&mut self, ui: &mut eframe::egui::Ui) {
        use eframe::egui::{ComboBox, RichText};

        self.poll_background(ui.ctx());
        ui.label("为扫描与软件更新分别指定默认引擎。选择“自动”后，系统按顺序运行当前模式支持且已就绪的引擎；未就绪引擎会跳过并显示原因。");
        ui.add_space(12.0);
        self.font_settings_panel.show(ui);
        ui.add_space(12.0);

        let before = self.preferences;
        let mut changed = false;
        ui.add_enabled_ui(self.save_receiver.is_none(), |ui| {
            ui.group(|ui| {
                ui.label(RichText::new("病毒扫描").strong());
                crate::responsive_layout::field_row(ui, |ui| {
                    crate::responsive_layout::field_group(ui, "默认引擎", 180.0, |ui, width| {
                        ComboBox::from_id_source("default_scan_engine")
                            .width(width.min(300.0))
                            .selected_text(self.preferences.scan_default.map_or("自动（依次运行）", ScanEngine::label))
                            .show_ui(ui, |ui| {
                                changed |= ui.selectable_value(&mut self.preferences.scan_default, None, "自动（依次运行已就绪引擎）").changed();
                                for engine in ScanEngine::ALL {
                                    changed |= ui.selectable_value(&mut self.preferences.scan_default, Some(engine), engine.label()).changed();
                                }
                            });
                    });
                });
            });
            ui.add_space(8.0);
            ui.group(|ui| {
                ui.label(RichText::new("软件更新").strong());
                crate::responsive_layout::field_row(ui, |ui| {
                    crate::responsive_layout::field_group(ui, "默认引擎", 180.0, |ui, width| {
                        ComboBox::from_id_source("default_software_engine")
                            .width(width.min(300.0))
                            .selected_text(self.preferences.software_default.map_or("自动（按模式运行）", SoftwarePackageManager::label))
                            .show_ui(ui, |ui| {
                                changed |= ui.selectable_value(&mut self.preferences.software_default, None, "自动（按模式运行已就绪引擎）").changed();
                                for manager in WINDOWS_SOFTWARE_MANAGERS {
                                    changed |= ui.selectable_value(&mut self.preferences.software_default, Some(manager), manager.label()).changed();
                                }
                            });
                    });
                });
            });
        });

        if changed {
            self.persist_change(before);
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    self.readiness_receiver.is_none(),
                    eframe::egui::Button::new("刷新引擎就绪状态"),
                )
                .clicked()
            {
                self.refresh_readiness();
            }
        });
        self.render_readiness(ui);
        if self.save_receiver.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
        }
        if let Some(error) = &self.error {
            ui.colored_label(crate::material::error(), format!("引擎设置无法读取或保存：{error}"));
        }
        if let Some(error) = &self.readiness_error {
            ui.colored_label(crate::material::error(), format!("引擎就绪状态刷新失败：{error}"));
        }
    }

    fn persist_change(&mut self, previous: EnginePreferences) {
        self.previous_preferences = Some(previous);
        let preferences = self.preferences;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(preferences.save(provider.as_ref()));
        });
        self.save_receiver = Some(receiver);
        self.error = None;
    }

    fn refresh_readiness(&mut self) {
        self.start_readiness_refresh(true);
    }

    pub fn refresh_scan_readiness(&mut self) {
        self.start_readiness_refresh(false);
    }

    fn start_readiness_refresh(&mut self, include_software_managers: bool) {
        if self.readiness_receiver.is_some() || self.save_receiver.is_some() {
            return;
        }
        let scanner = Arc::clone(&self.combined_scanner);
        let software_updater = Arc::clone(&self.software_updater);
        let mut task = self.task_handle.begin(
            if include_software_managers {
                "刷新引擎就绪状态"
            } else {
                "读取本机扫描引擎状态"
            },
            "引擎设置",
            app_core::background_task::TaskOrigin::User,
            false,
        );
        task.progress("扫描引擎检查", None, None, "正在读取本机扫描引擎和规则库状态。");
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let mut task = task;
            let scan = ScanEngine::ALL
                .into_iter()
                .map(|engine| {
                    let core_engine = match engine {
                        ScanEngine::Defender => app_core::combined_scan::ScanEngine::Defender,
                        ScanEngine::ClamAv => app_core::combined_scan::ScanEngine::ClamAv,
                        ScanEngine::YaraX => app_core::combined_scan::ScanEngine::YaraX,
                    };
                    (
                        engine,
                        scanner
                            .engine_readiness(core_engine)
                            .map_err(|error| error.to_string()),
                    )
                })
                .collect::<Vec<_>>();
            let software = if include_software_managers {
                task.progress("软件管理器检查", Some(1), Some(2), "正在检查 WinGet、Chocolatey、Scoop 和 npm。");
                Some(
                    software_updater
                        .check_for_updates(
                            &WINDOWS_SOFTWARE_MANAGERS,
                            &app_core::cancellation::CancellationToken::default(),
                        )
                        .map(|result| result.managers)
                        .map_err(|error| error.to_string()),
                )
            } else {
                None
            };
            let failed = scan.iter().all(|(_, result)| result.is_err())
                && software.as_ref().map_or(true, |result| result.is_err());
            if failed {
                task.finish(
                    app_core::status::OperationStatus::Failure,
                    "引擎状态检查失败。",
                );
            } else {
                task.finish(
                    app_core::status::OperationStatus::Success,
                    "引擎状态检查完成；请查看各引擎就绪状态。",
                );
            }
            let _ = sender.send(Ok(EngineReadinessSnapshot { scan, software }));
        });
        self.readiness_receiver = Some(receiver);
    }

    fn render_readiness(&self, ui: &mut eframe::egui::Ui) {

        let Some(readiness) = &self.readiness else {
            ui.label("就绪状态尚未刷新。页面自动读取本机扫描引擎；软件管理器检查由你手动发起。");
            return;
        };
        ui.add_space(8.0);
        ui.group(|ui| {
            ui.label("扫描引擎");
            for (engine, result) in &readiness.scan {
                match result {
                    Ok(state) if state.ready => {
                        ui.colored_label(crate::material::success(), format!("{}：就绪", engine.label()));
                    }
                    Ok(state) => {
                        ui.colored_label(crate::material::warning(), format!("{}：未就绪；{}", engine.label(), state.details.join("、")));
                    }
                    Err(error) => {
                        ui.colored_label(crate::material::warning(), format!("{}：检查失败；{error}", engine.label()));
                    }
                }
            }
            ui.separator();
            ui.label("软件管理器");
            match &readiness.software {
                None => {
                    ui.small("未自动检查软件管理器；手动刷新会查询包源元数据。" );
                }
                Some(Ok(managers)) => {
                    for manager in managers {
                        let state = if manager.available { "就绪" } else { "未就绪" };
                        let color = if manager.available { crate::material::success() } else { crate::material::warning() };
                        ui.colored_label(color, format!("{}：{state}{}", manager.name.label(), manager.error.as_deref().map(|error| format!("；{error}")).unwrap_or_default()));
                    }
                }
                Some(Err(error)) => {
                    ui.colored_label(crate::material::error(), format!("软件管理器检查失败：{error}"));
                }
            }
        });
    }

    fn poll_readiness(&mut self, context: &eframe::egui::Context) {
        let received = self
            .readiness_receiver
            .as_ref()
            .map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(Ok(readiness))) => {
                self.readiness = Some(readiness);
                self.readiness_error = None;
                self.readiness_receiver = None;
            }
            Some(Ok(Err(error))) => {
                self.readiness_error = Some(error);
                self.readiness_receiver = None;
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.readiness_error = Some("引擎就绪检查任务意外退出。".to_owned());
                self.readiness_receiver = None;
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.readiness_receiver.is_some() {
            context.request_repaint_after(std::time::Duration::from_millis(120));
        }
    }

    fn poll_save(&mut self, context: &eframe::egui::Context) {
        let received = self.save_receiver.as_ref().map(|receiver| receiver.try_recv());
        match received {
            Some(Ok(Ok(()))) => {
                self.save_receiver = None;
                self.previous_preferences = None;
                self.error = None;
            }
            Some(Ok(Err(error))) => {
                self.save_receiver = None;
                if let Some(previous) = self.previous_preferences.take() {
                    self.preferences = previous;
                }
                self.error = Some(error);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.save_receiver = None;
                if let Some(previous) = self.previous_preferences.take() {
                    self.preferences = previous;
                }
                self.error = Some("设置写入任务意外退出。".to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
        if self.save_receiver.is_some() {
            context.request_repaint_after(std::time::Duration::from_millis(120));
        }
    }

    pub fn show_scan_readiness(&self, ui: &mut eframe::egui::Ui) {
        let Some(readiness) = &self.readiness else {
            ui.small("本机扫描引擎状态尚未读取。打开本页或引擎设置可自动检查。");
            return;
        };
        ui.group(|ui| {
            ui.strong("本机扫描引擎状态");
            for (engine, result) in &readiness.scan {
                match result {
                    Ok(state) if state.ready => {
                        ui.colored_label(crate::material::success(), format!("{}：就绪", engine.label()));
                    }
                    Ok(state) => {
                        ui.colored_label(crate::material::warning(), format!("{}：未就绪；{}", engine.label(), state.details.join("、")));
                    }
                    Err(error) => {
                        ui.colored_label(crate::material::warning(), format!("{}：检查失败；{error}", engine.label()));
                    }
                }
            }
        });
    }
}
