use app_core::kudu_config::{
    resolve_settings_for_locale, validate_kudu_backup_path, validate_kudu_exclusion,
    KuduSettingsProvider,
};
use crate::responsive_layout;
use eframe::egui::{self, ComboBox, RichText, TextEdit};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{mpsc, Arc};
use std::thread;

type SettingsLoad = Result<Value, String>;
type SettingsSave = Result<Value, String>;

pub struct KuduSettingsPanel {
    provider: Arc<dyn KuduSettingsProvider>,
    settings: Option<Value>,
    loading: bool,
    saving: bool,
    load_receiver: Option<mpsc::Receiver<SettingsLoad>>,
    save_receiver: Option<mpsc::Receiver<SettingsSave>>,
    exclusion_input: String,
    error: Option<String>,
    message: Option<String>,
}

impl KuduSettingsPanel {
    pub fn new(provider: Arc<dyn KuduSettingsProvider>) -> Self {
        Self {
            provider,
            settings: None,
            loading: false,
            saving: false,
            load_receiver: None,
            save_receiver: None,
            exclusion_input: String::new(),
            error: None,
            message: None,
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        self.poll_background(ui.ctx());
        if self.settings.is_none() && !self.loading && !self.saving && self.error.is_none() {
            self.start_load();
        }

        ui.heading("Kudu 设置");
        ui.label("近期文件阈值、浏览器关闭、排除项和删除明细用于 Rust 文件清理与历史；回收站保护用于计划清理；备份目录用于注册表、上下文菜单备份和驱动回滚，备份模式用于注册表清理。云端凭据不会在此页面显示或修改。");
        ui.horizontal(|ui| {
            ui.label("本地配置");
            if ui
                .add_enabled(!self.loading && !self.saving, egui::Button::new("重新读取"))
                .clicked()
            {
                self.start_load();
            }
        });
        if let Some(error) = &self.error {
            ui.colored_label(crate::material::error(), error);
        }
        if let Some(message) = &self.message {
            ui.colored_label(crate::material::success(), message);
        }

        let Some(preferences) = self.settings.as_ref().and_then(parse_kudu_preferences) else {
            if self.settings.is_some() && self.error.is_none() {
                ui.colored_label(
                    crate::material::error(),
                    "Kudu 设置格式无效；为避免覆盖配置，已停用本面板写入。",
                );
            }
            return;
        };

        let mut pending_update = None;
        ui.add_enabled_ui(!self.loading && !self.saving, |ui| {
            ui.group(|ui| {
                ui.label(RichText::new("备份目录与注册表备份模式").strong());
                ui.horizontal_wrapped(|ui| {
                    ui.label("备份目录：");
                    if preferences.backup_path.is_empty() {
                        ui.monospace("默认（Documents/Kudu Backups）");
                    } else {
                        ui.monospace(shorten_backup_path(&preferences.backup_path, 72))
                            .on_hover_text(&preferences.backup_path);
                    }
                    if ui.button("选择目录…").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .set_title("选择 Kudu 备份目录")
                            .pick_folder()
                        {
                            match validate_selected_backup_directory(&path) {
                                Ok(path) => {
                                    pending_update = Some(("backupPath".to_owned(), json!(path)));
                                    self.error = None;
                                }
                                Err(error) => self.error = Some(error),
                            }
                        }
                    }
                    if !preferences.backup_path.is_empty()
                        && ui.small_button("恢复默认目录").clicked()
                    {
                        pending_update = Some(("backupPath".to_owned(), json!("")));
                    }
                });
                ui.small("注册表清理和上下文菜单备份立即使用此目录；驱动管理器在启动时读取，新目录需重启主程序后生效。已有备份不会移动。");

                let mut backup_mode = preferences.backup_mode;
                responsive_layout::field_row(ui, |ui| {
                    responsive_layout::field_group(ui, "注册表备份方式", 130.0, |ui, width| {
                        ComboBox::from_id_source("kudu_settings_registry_backup_mode")
                            .width(width.min(220.0))
                            .selected_text(backup_mode.label())
                            .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut backup_mode,
                                RegistryBackupMode::Targeted,
                                RegistryBackupMode::Targeted.label(),
                            );
                            ui.selectable_value(
                                &mut backup_mode,
                                RegistryBackupMode::Full,
                                RegistryBackupMode::Full.label(),
                            );
                            });
                    });
                });
                if backup_mode != preferences.backup_mode {
                    pending_update = Some(("backupMode".to_owned(), json!(backup_mode.value())));
                }
                ui.small("此模式只影响注册表清理：定向备份较小；完整备份会保存整个相关注册表分支，可能占用数百 MB。");
            });

            ui.add_space(8.0);
            ui.group(|ui| {
                ui.label(RichText::new("计划清理回收站保护").strong());
                let mut protect_recycle_bin = preferences.protect_recycle_bin;
                if ui
                    .checkbox(&mut protect_recycle_bin, "计划清理时跳过回收站")
                    .changed()
                {
                    pending_update = Some((
                        "cleaner.protectRecycleBin".to_owned(),
                        json!(protect_recycle_bin),
                    ));
                }
                ui.small("默认开启。此开关仅影响计划任务；关闭后，任务会扫描回收站，只有启用自动应用并通过执行前授权检查时才会清空。");
            });

            ui.add_space(8.0);
            ui.group(|ui| {
                ui.label(RichText::new("近期文件保护").strong());
                let mut recent_minutes = preferences.skip_recent_minutes;
                responsive_layout::field_row(ui, |ui| {
                    responsive_layout::field_group(ui, "跳过近期文件", 130.0, |ui, width| {
                        ComboBox::from_id_source("kudu_settings_skip_recent")
                            .width(width.min(220.0))
                            .selected_text(format_recent_minutes(recent_minutes))
                            .show_ui(ui, |ui| {
                        for minutes in [30_u64, 60, 120, 1_440] {
                            ui.selectable_value(
                                &mut recent_minutes,
                                minutes,
                                format_recent_minutes(minutes),
                            );
                        }
                            });
                    });
                });
                ui.small("Kudu 系统与下载扫描会跳过最近修改的文件。");
                if recent_minutes != preferences.skip_recent_minutes {
                    pending_update = Some((
                        "cleaner.skipRecentMinutes".to_owned(),
                        json!(recent_minutes),
                    ));
                }
            });

            ui.add_space(8.0);
            ui.group(|ui| {
                ui.label(RichText::new("清理前关闭浏览器").strong());
                let mut close_browsers = preferences.close_browsers_before_clean;
                if ui
                    .checkbox(&mut close_browsers, "清理前关闭正在运行的浏览器")
                    .changed()
                {
                    pending_update = Some((
                        "cleaner.closeBrowsersBeforeClean".to_owned(),
                        json!(close_browsers),
                    ));
                }
                ui.small("启用后，Kudu 文件清理会先尝试结束识别到的浏览器进程，并显示失败结果。");
            });

            ui.add_space(8.0);
            ui.group(|ui| {
                ui.label(RichText::new("逐文件删除明细").strong());
                let mut keep_deletion_log = preferences.keep_deletion_log;
                if ui
                    .checkbox(&mut keep_deletion_log, "保留清理操作的逐文件删除明细")
                    .changed()
                {
                    pending_update = Some((
                        "cleaner.keepDeletionLog".to_owned(),
                        json!(keep_deletion_log),
                    ));
                }
                ui.small("关闭后，新清理记录仍保留汇总，但不再追加逐文件路径明细。");
            });

            ui.add_space(8.0);
            ui.group(|ui| {
                ui.label(RichText::new("全局排除项").strong());
                if preferences.exclusions.is_empty() {
                    ui.label("尚未配置排除项。");
                }
                let mut remove_index = None;
                for (index, exclusion) in preferences.exclusions.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.monospace(exclusion);
                        if ui.small_button("移除").clicked() {
                            remove_index = Some(index);
                        }
                    });
                }
                if let Some(index) = remove_index {
                    let mut exclusions = preferences.exclusions.clone();
                    exclusions.remove(index);
                    pending_update = Some(("exclusions".to_owned(), json!(exclusions)));
                }
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        TextEdit::singleline(&mut self.exclusion_input)
                            .desired_width(360.0)
                            .hint_text(r"绝对路径或 *.ext，例如 C:\Data\Keep"),
                    );
                    if ui.button("添加排除项").clicked() {
                        match validate_kudu_exclusion(&self.exclusion_input) {
                            Ok(exclusion) if preferences.exclusions.contains(&exclusion) => {
                                self.error = Some("该排除项已存在。".to_owned());
                            }
                            Ok(exclusion) => {
                                let mut exclusions = preferences.exclusions.clone();
                                exclusions.push(exclusion);
                                pending_update = Some(("exclusions".to_owned(), json!(exclusions)));
                                self.exclusion_input.clear();
                                self.error = None;
                            }
                            Err(error) => self.error = Some(error),
                        }
                    }
                });
                ui.small("绝对路径及扩展名规则会应用于支持全局排除的 Kudu 扫描器。");
            });

            ui.add_space(8.0);
            ui.group(|ui| {
                ui.label(RichText::new("Cloud 威胁监控与通知").strong());
                let mut share_threat_monitor = preferences.share_threat_monitor;
                if ui
                    .checkbox(&mut share_threat_monitor, "启用威胁监控并向 Kudu Cloud 共享告警")
                    .changed()
                {
                    pending_update = Some((
                        "cloud.shareThreatMonitor".to_owned(),
                        json!(share_threat_monitor),
                    ));
                }
                ui.small("兼容上游默认值：开启。开启时，连接 Kudu Cloud 后每 30 秒扫描 TCP、每 60 秒扫描 DNS，并向云端发送命中项的远端地址、端口、PID、DNS 名称/解析地址、匹配规则和发现时间；关闭时不采集或共享威胁数据。");

                let mut show_threat_notifications = preferences.show_threat_notifications;
                if ui
                    .checkbox(&mut show_threat_notifications, "显示本机 ThreatMonitor 应用内提示")
                    .changed()
                {
                    pending_update = Some((
                        "showThreatNotifications".to_owned(),
                        json!(show_threat_notifications),
                    ));
                }
                ui.small("仅控制本机非模态应用内提示，不改变 Cloud 共享设置。关闭共享会停止扫描并清除待发送告警。");
            });
        });
        if let Some((path, value)) = pending_update {
            self.start_save(&path, value);
        }
    }

    pub fn is_busy(&self) -> bool {
        self.loading || self.saving
    }

    pub fn poll_background(&mut self, context: &egui::Context) {
        self.poll();
        if self.is_busy() {
            context.request_repaint_after(std::time::Duration::from_millis(120));
        }
    }

    fn poll(&mut self) {
        if let Some(receiver) = &self.load_receiver {
            match receiver.try_recv() {
                Ok(Ok(settings)) => {
                    self.settings = Some(settings);
                    self.loading = false;
                    self.error = None;
                    self.message = None;
                    self.load_receiver = None;
                }
                Ok(Err(error)) => {
                    self.loading = false;
                    self.error = Some(error);
                    self.load_receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.loading = false;
                    self.error = Some("读取 Kudu 设置的后台任务意外退出。".to_owned());
                    self.load_receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(receiver) = &self.save_receiver {
            match receiver.try_recv() {
                Ok(Ok(settings)) => {
                    self.settings = Some(settings);
                    self.saving = false;
                    self.error = None;
                    self.message = Some("Kudu 设置已保存。".to_owned());
                    self.save_receiver = None;
                }
                Ok(Err(error)) => {
                    self.saving = false;
                    self.error = Some(error);
                    self.save_receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.saving = false;
                    self.error = Some("保存 Kudu 设置的后台任务意外退出。".to_owned());
                    self.save_receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
    }

    fn start_load(&mut self) {
        if self.loading || self.saving {
            return;
        }
        self.loading = true;
        self.error = None;
        self.message = None;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = load_settings(provider.as_ref());
            let _ = sender.send(result);
        });
        self.load_receiver = Some(receiver);
    }

    fn start_save(&mut self, dotted_path: &str, value: Value) {
        if self.loading || self.saving {
            return;
        }
        self.saving = true;
        self.error = None;
        self.message = None;
        let provider = Arc::clone(&self.provider);
        let dotted_path = dotted_path.to_owned();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = save_setting(provider.as_ref(), &dotted_path, value);
            let _ = sender.send(result);
        });
        self.save_receiver = Some(receiver);
    }
}

fn load_settings(provider: &dyn KuduSettingsProvider) -> Result<Value, String> {
    let locale = provider.system_locale();
    let config = provider.read_config()?;
    let settings = resolve_settings_for_locale(config.clone(), locale.as_deref())?;
    parse_kudu_preferences(&settings)
        .ok_or_else(|| "Kudu 清理偏好字段格式无效，拒绝显示默认值代替现状。".to_owned())?;
    Ok(settings)
}

fn save_setting(
    provider: &dyn KuduSettingsProvider,
    dotted_path: &str,
    value: Value,
) -> Result<Value, String> {
    let locale = provider.system_locale();
    let updated = provider.update_setting(dotted_path, value)?;
    let settings = resolve_settings_for_locale(Some(updated.clone()), locale.as_deref())?;
    parse_kudu_preferences(&settings)
        .ok_or_else(|| "写入后的 Kudu 清理偏好格式无效。".to_owned())?;
    Ok(settings)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RegistryBackupMode {
    Targeted,
    Full,
}

impl RegistryBackupMode {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "targeted" => Some(Self::Targeted),
            "full" => Some(Self::Full),
            _ => None,
        }
    }

    fn value(self) -> &'static str {
        match self {
            Self::Targeted => "targeted",
            Self::Full => "full",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Targeted => "定向备份（推荐）",
            Self::Full => "完整注册表分支",
        }
    }
}

struct KuduPreferences {
    backup_path: String,
    backup_mode: RegistryBackupMode,
    protect_recycle_bin: bool,
    skip_recent_minutes: u64,
    close_browsers_before_clean: bool,
    keep_deletion_log: bool,
    exclusions: Vec<String>,
    share_threat_monitor: bool,
    show_threat_notifications: bool,
}

fn parse_kudu_preferences(settings: &Value) -> Option<KuduPreferences> {
    let cleaner = settings.get("cleaner")?;
    let backup_path = settings.get("backupPath")?.as_str()?.to_owned();
    validate_kudu_backup_path(&backup_path).ok()?;
    let backup_mode = RegistryBackupMode::parse(settings.get("backupMode")?.as_str()?)?;
    let protect_recycle_bin = cleaner.get("protectRecycleBin")?.as_bool()?;
    let skip_recent_minutes = cleaner.get("skipRecentMinutes")?.as_u64()?;
    let close_browsers_before_clean = cleaner.get("closeBrowsersBeforeClean")?.as_bool()?;
    let keep_deletion_log = cleaner.get("keepDeletionLog")?.as_bool()?;
    let share_threat_monitor = settings
        .get("cloud")?
        .get("shareThreatMonitor")?
        .as_bool()?;
    let show_threat_notifications = settings.get("showThreatNotifications")?.as_bool()?;
    let exclusions = settings
        .get("exclusions")?
        .as_array()?
        .iter()
        .map(|value| value.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()?;
    Some(KuduPreferences {
        backup_path,
        backup_mode,
        protect_recycle_bin,
        skip_recent_minutes,
        close_browsers_before_clean,
        keep_deletion_log,
        exclusions,
        share_threat_monitor,
        show_threat_notifications,
    })
}

fn validate_selected_backup_directory(path: &Path) -> Result<String, String> {
    if !path.is_dir() {
        return Err("所选备份路径不是当前存在的目录。".to_owned());
    }
    let path = path
        .to_str()
        .ok_or_else(|| "所选备份目录路径无法表示为有效文本。".to_owned())?;
    validate_kudu_backup_path(path)
}

fn shorten_backup_path(path: &str, max_chars: usize) -> String {
    let characters = path.chars().collect::<Vec<_>>();
    if characters.len() <= max_chars || max_chars < 2 {
        return path.to_owned();
    }
    let prefix_len = max_chars / 2;
    let suffix_len = max_chars - prefix_len - 1;
    let prefix = characters[..prefix_len].iter().collect::<String>();
    let suffix = characters[characters.len() - suffix_len..]
        .iter()
        .collect::<String>();
    format!("{prefix}…{suffix}")
}

fn format_recent_minutes(minutes: u64) -> String {
    match minutes {
        30 => "30 分钟".to_owned(),
        60 => "1 小时".to_owned(),
        120 => "2 小时".to_owned(),
        1_440 => "24 小时".to_owned(),
        _ => format!("{minutes} 分钟（旧值）"),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        load_settings, parse_kudu_preferences, save_setting, validate_selected_backup_directory,
        RegistryBackupMode,
    };
    use app_core::kudu_config::KuduSettingsProvider;
    use serde_json::{json, Value};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    static NEXT_TEMP_DIR: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let suffix = NEXT_TEMP_DIR.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "antidefender-kudu-settings-{}-{suffix}",
                std::process::id()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[derive(Default)]
    struct MemorySettingsStore {
        config: Mutex<Option<Value>>,
    }

    impl KuduSettingsProvider for MemorySettingsStore {
        fn system_locale(&self) -> Option<String> {
            Some("zh-CN".to_owned())
        }

        fn read_config(&self) -> Result<Option<Value>, String> {
            Ok(self.config.lock().unwrap().clone())
        }

        fn write_config(&self, config: &Value) -> Result<(), String> {
            *self.config.lock().unwrap() = Some(config.clone());
            Ok(())
        }
    }

    #[test]
    fn loads_real_rust_settings_without_exposing_secret_values() {
        let provider = MemorySettingsStore {
            config: Mutex::new(Some(json!({
                "settings": {
                    "cloud": { "apiKey": "v1:enc:opaque-ciphertext" },
                    "backupPath": r"D:\Kudu Backups",
                    "backupMode": "full",
                    "cleaner": { "skipRecentMinutes": 120, "closeBrowsersBeforeClean": true, "protectRecycleBin": false, "keepDeletionLog": true },
                    "exclusions": ["*.tmp"]
                }
            }))),
        };
        let settings = load_settings(&provider).unwrap();
        assert_eq!(settings["cloud"]["apiKey"], "****");
        let preferences = parse_kudu_preferences(&settings).unwrap();
        assert_eq!(preferences.backup_path, r"D:\Kudu Backups");
        assert_eq!(preferences.backup_mode, RegistryBackupMode::Full);
        assert!(!preferences.protect_recycle_bin);
        assert_eq!(preferences.skip_recent_minutes, 120);
        assert!(preferences.close_browsers_before_clean);
        assert!(preferences.keep_deletion_log);
        assert_eq!(preferences.exclusions, ["*.tmp"]);
    }

    #[test]
    fn saving_a_preference_preserves_unrelated_and_encrypted_config() {
        let provider = Arc::new(MemorySettingsStore {
            config: Mutex::new(Some(json!({
                "machineId": "stable-machine-id",
                "settings": {
                    "cloud": { "apiKey": "v1:enc:opaque-ciphertext" },
                    "cleaner": { "skipRecentMinutes": 60, "closeBrowsersBeforeClean": false, "keepDeletionLog": false },
                    "exclusions": ["*.tmp"],
                    "unknownSetting": { "preserve": true }
                }
            }))),
        });
        let settings =
            save_setting(provider.as_ref(), "cleaner.keepDeletionLog", json!(true)).unwrap();
        let saved = provider.read_config().unwrap().unwrap();
        assert_eq!(saved["machineId"], "stable-machine-id");
        assert_eq!(
            saved["settings"]["cloud"]["apiKey"],
            "v1:enc:opaque-ciphertext"
        );
        assert_eq!(saved["settings"]["unknownSetting"]["preserve"], true);
        assert_eq!(settings["cleaner"]["keepDeletionLog"], true);
        assert_eq!(
            saved["settings"]["cleaner"]["closeBrowsersBeforeClean"],
            false
        );
        save_setting(
            provider.as_ref(),
            "cleaner.closeBrowsersBeforeClean",
            json!(true),
        )
        .unwrap();
        assert_eq!(
            provider.read_config().unwrap().unwrap()["settings"]["cleaner"]
                ["closeBrowsersBeforeClean"],
            true
        );
    }

    #[test]
    fn saving_backup_preferences_keeps_unknown_settings_and_encrypted_api_key() {
        let provider = MemorySettingsStore {
            config: Mutex::new(Some(json!({
                "machineId": "stable-machine-id",
                "settings": {
                    "backupPath": "",
                    "backupMode": "targeted",
                    "cloud": { "apiKey": "v1:enc:must-remain-opaque" },
                    "futureSetting": { "preserve": 7 },
                    "cleaner": { "skipRecentMinutes": 60, "closeBrowsersBeforeClean": false, "protectRecycleBin": true, "keepDeletionLog": false }
                }
            }))),
        };

        let configured_path = r"D:\Kudu Backup Store";
        let displayed = save_setting(&provider, "backupPath", json!(configured_path)).unwrap();
        assert_eq!(displayed["backupPath"], configured_path);
        save_setting(&provider, "backupMode", json!("full")).unwrap();
        save_setting(&provider, "cleaner.protectRecycleBin", json!(false)).unwrap();

        let saved = provider.read_config().unwrap().unwrap();
        assert_eq!(saved["machineId"], "stable-machine-id");
        assert_eq!(saved["settings"]["backupPath"], configured_path);
        assert_eq!(saved["settings"]["backupMode"], "full");
        assert_eq!(saved["settings"]["cleaner"]["protectRecycleBin"], false);
        assert_eq!(
            saved["settings"]["cloud"]["apiKey"],
            "v1:enc:must-remain-opaque"
        );
        assert_eq!(saved["settings"]["futureSetting"]["preserve"], 7);
    }

    #[test]
    fn saving_threat_preferences_preserves_other_cloud_settings_and_encrypted_key() {
        let provider = MemorySettingsStore {
            config: Mutex::new(Some(json!({
                "machineId": "stable-machine-id",
                "settings": {
                    "cloud": {
                        "apiKey": "v1:enc:must-remain-opaque",
                        "shareThreatMonitor": true,
                        "telemetryIntervalSec": 120
                    },
                    "showThreatNotifications": true,
                    "futureSetting": { "preserve": "yes" }
                }
            }))),
        };

        let settings = save_setting(&provider, "cloud.shareThreatMonitor", json!(false)).unwrap();
        assert!(!settings["cloud"]["shareThreatMonitor"].as_bool().unwrap());
        assert!(settings["showThreatNotifications"].as_bool().unwrap());

        save_setting(&provider, "showThreatNotifications", json!(false)).unwrap();
        let saved = provider.read_config().unwrap().unwrap();
        assert_eq!(saved["machineId"], "stable-machine-id");
        assert_eq!(
            saved["settings"]["cloud"]["apiKey"],
            "v1:enc:must-remain-opaque"
        );
        assert_eq!(saved["settings"]["cloud"]["shareThreatMonitor"], false);
        assert_eq!(saved["settings"]["cloud"]["telemetryIntervalSec"], 120);
        assert_eq!(saved["settings"]["showThreatNotifications"], false);
        assert_eq!(saved["settings"]["futureSetting"]["preserve"], "yes");
    }

    #[test]
    fn clearing_backup_directory_restores_the_default_without_touching_other_settings() {
        let provider = MemorySettingsStore {
            config: Mutex::new(Some(json!({
                "settings": {
                    "backupPath": r"D:\Custom Backups",
                    "backupMode": "targeted",
                    "cloud": { "apiKey": "v1:enc:must-remain-opaque" },
                    "cleaner": { "skipRecentMinutes": 60, "closeBrowsersBeforeClean": false, "keepDeletionLog": false }
                }
            }))),
        };

        let settings = save_setting(&provider, "backupPath", json!("")).unwrap();
        assert_eq!(settings["backupPath"], "");
        let saved = provider.read_config().unwrap().unwrap();
        assert_eq!(saved["settings"]["backupPath"], "");
        assert_eq!(saved["settings"]["backupMode"], "targeted");
        assert_eq!(
            saved["settings"]["cloud"]["apiKey"],
            "v1:enc:must-remain-opaque"
        );
    }

    #[test]
    fn rejects_invalid_backup_mode_or_recycle_bin_type_before_any_settings_write() {
        let initial = json!({
            "settings": {
                "backupPath": "",
                "backupMode": "targeted",
                "cleaner": { "skipRecentMinutes": 60, "closeBrowsersBeforeClean": false, "keepDeletionLog": false }
            }
        });
        let provider = MemorySettingsStore {
            config: Mutex::new(Some(initial.clone())),
        };

        assert!(save_setting(&provider, "backupMode", json!("invalid")).is_err());
        assert!(save_setting(&provider, "cleaner.protectRecycleBin", json!("yes")).is_err());
        assert_eq!(provider.read_config().unwrap().unwrap(), initial);
    }

    #[test]
    fn selected_backup_directory_must_be_an_existing_absolute_directory() {
        let temp = TempDir::new();
        let selected = validate_selected_backup_directory(&temp.0).unwrap();
        assert!(std::path::Path::new(&selected).is_absolute());

        let missing = temp.0.join("missing");
        assert!(validate_selected_backup_directory(&missing).is_err());
        assert!(validate_selected_backup_directory(std::path::Path::new("relative")).is_err());
    }

    #[test]
    fn long_backup_paths_are_shortened_without_losing_the_visible_ends() {
        let path = format!(r"C:\{}\Recovery", "folder".repeat(20));
        let shortened = super::shorten_backup_path(&path, 20);
        assert_eq!(shortened.chars().count(), 20);
        assert!(shortened.starts_with(r"C:\"));
        assert!(shortened.ends_with(r"\Recovery"));
        assert!(shortened.contains('…'));
    }

    #[test]
    fn refuses_to_display_malformed_settings_without_writing_defaults() {
        assert!(parse_kudu_preferences(&json!({"cleaner": [], "exclusions": []})).is_none());
        assert!(parse_kudu_preferences(&json!({
            "cleaner": {
                "skipRecentMinutes": 60,
                "closeBrowsersBeforeClean": "true",
                "keepDeletionLog": false
            },
            "exclusions": []
        }))
        .is_none());
        assert!(parse_kudu_preferences(&json!({
            "backupPath": "relative",
            "backupMode": "targeted",
            "cleaner": {
                "skipRecentMinutes": 60,
                "closeBrowsersBeforeClean": false,
                "keepDeletionLog": false
            },
            "exclusions": []
        }))
        .is_none());
        assert!(parse_kudu_preferences(&json!({
            "backupPath": "",
            "backupMode": "whole-disk",
            "cleaner": {
                "skipRecentMinutes": 60,
                "closeBrowsersBeforeClean": false,
                "keepDeletionLog": false
            },
            "exclusions": []
        }))
        .is_none());
    }

    #[test]
    fn recycle_bin_protection_defaults_to_upstream_true_and_rejects_malformed_values() {
        let defaults =
            app_core::kudu_config::resolve_settings(Some(json!({"settings": {}}))).unwrap();
        let preferences = parse_kudu_preferences(&defaults).unwrap();
        assert!(preferences.protect_recycle_bin);
        assert!(preferences.share_threat_monitor);
        assert!(preferences.show_threat_notifications);

        let malformed = app_core::kudu_config::resolve_settings(Some(json!({
            "settings": { "cleaner": { "protectRecycleBin": "true" } }
        })))
        .unwrap();
        assert!(parse_kudu_preferences(&malformed).is_none());

        let malformed_share = app_core::kudu_config::resolve_settings(Some(json!({
            "settings": { "cloud": { "shareThreatMonitor": "true" } }
        })))
        .unwrap();
        assert!(parse_kudu_preferences(&malformed_share).is_none());

        let malformed_notifications = app_core::kudu_config::resolve_settings(Some(json!({
            "settings": { "showThreatNotifications": 1 }
        })))
        .unwrap();
        assert!(parse_kudu_preferences(&malformed_notifications).is_none());
    }
}
