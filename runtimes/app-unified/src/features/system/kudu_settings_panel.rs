use app_core::kudu_config::{
    resolve_settings_for_locale, validate_kudu_backup_path, validate_kudu_exclusion,
    KuduSettingsProvider,
};
use eframe::egui::{self, ComboBox, RichText, TextEdit};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{mpsc, Arc};
use std::thread;

type SettingsResult = Result<Value, String>;

pub struct KuduSettingsPanel {
    provider: Arc<dyn KuduSettingsProvider>,
    settings: Option<Value>,
    loading: bool,
    saving: bool,
    load_receiver: Option<mpsc::Receiver<SettingsResult>>,
    save_receiver: Option<mpsc::Receiver<SettingsResult>>,
    exclusion_input: String,
    error: Option<String>,
    message: Option<String>,
    language: crate::language::Language,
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
            language: crate::language::Language::SimplifiedChinese,
        }
    }

    pub fn refresh_on_entry(&mut self, language: crate::language::Language) {
        self.language = language;
        self.start_load(language);
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        language: crate::language::Language,
        other_operations_busy: bool,
    ) {
        self.language = language;
        self.poll_background(ui.ctx());
        if self.settings.is_none() && !self.loading && !self.saving && self.error.is_none() {
            self.start_load(language);
        }

        ui.heading(crate::language::text(language, "kudu_settings_title"));
        ui.label(crate::language::text(language, "kudu_settings_description"));
        ui.horizontal(|ui| {
            ui.label(crate::language::text(
                language,
                "kudu_settings_local_config",
            ));
            if ui
                .add_enabled(
                    !self.loading && !self.saving,
                    egui::Button::new(crate::language::text(language, "kudu_settings_reload")),
                )
                .clicked()
            {
                self.start_load(language);
            }
            if self.loading || self.saving {
                ui.spinner();
                ui.label(crate::language::text(
                    language,
                    if self.saving {
                        "kudu_settings_saving"
                    } else {
                        "kudu_settings_loading"
                    },
                ));
            }
        });
        if let Some(error) = &self.error {
            ui.colored_label(app_material::error(), error);
        }
        if let Some(message) = &self.message {
            ui.colored_label(app_material::success(), message);
        }
        if other_operations_busy {
            ui.small(crate::language::text(
                language,
                "kudu_settings_operation_lock",
            ));
        }

        let Some(settings) = self.settings.as_ref() else {
            return;
        };
        let Some(preferences) = parse_kudu_preferences(settings) else {
            ui.colored_label(
                app_material::error(),
                crate::language::text(language, "kudu_settings_invalid_readonly"),
            );
            return;
        };

        let mut pending_update = None;
        ui.add_enabled_ui(
            !self.loading && !self.saving && !other_operations_busy,
            |ui| {
                ui.group(|ui| {
                    ui.label(
                        RichText::new(crate::language::text(
                            language,
                            "kudu_settings_backup_heading",
                        ))
                        .strong(),
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.label(crate::language::text(
                            language,
                            "kudu_settings_backup_directory",
                        ));
                        if preferences.backup_path.is_empty() {
                            ui.monospace(crate::language::text(
                                language,
                                "kudu_settings_backup_default",
                            ));
                        } else {
                            ui.monospace(shorten_backup_path(&preferences.backup_path, 72))
                                .on_hover_text(&preferences.backup_path);
                        }
                        if ui
                            .button(crate::language::text(
                                language,
                                "kudu_settings_choose_directory",
                            ))
                            .clicked()
                        {
                            if let Some(path) = rfd::FileDialog::new()
                                .set_title(crate::language::text(
                                    language,
                                    "kudu_settings_choose_title",
                                ))
                                .pick_folder()
                            {
                                match validate_selected_backup_directory(&path, language) {
                                    Ok(path) => {
                                        pending_update =
                                            Some(("backupPath".to_owned(), json!(path)));
                                        self.error = None;
                                    }
                                    Err(error) => {
                                        self.error =
                                            Some(localize_validation_error(&error, language))
                                    }
                                }
                            }
                        }
                        if !preferences.backup_path.is_empty()
                            && ui
                                .small_button(crate::language::text(
                                    language,
                                    "kudu_settings_restore_default",
                                ))
                                .clicked()
                        {
                            pending_update = Some(("backupPath".to_owned(), json!("")));
                        }
                    });
                    ui.small(crate::language::text(language, "kudu_settings_backup_note"));

                    #[cfg(windows)]
                    {
                        let mut backup_mode = preferences.backup_mode;
                        ui.horizontal(|ui| {
                            ui.label(crate::language::text(language, "kudu_settings_backup_mode"));
                            ComboBox::from_id_salt("kudu_settings_registry_backup_mode")
                                .selected_text(backup_mode.label(language))
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut backup_mode,
                                        RegistryBackupMode::Targeted,
                                        RegistryBackupMode::Targeted.label(language),
                                    );
                                    ui.selectable_value(
                                        &mut backup_mode,
                                        RegistryBackupMode::Full,
                                        RegistryBackupMode::Full.label(language),
                                    );
                                });
                        });
                        if backup_mode != preferences.backup_mode {
                            pending_update =
                                Some(("backupMode".to_owned(), json!(backup_mode.value())));
                        }
                        ui.small(crate::language::text(
                            language,
                            "kudu_settings_backup_mode_note",
                        ));
                    }
                });

                ui.add_space(8.0);
                ui.group(|ui| {
                    ui.label(
                        RichText::new(crate::language::text(
                            language,
                            "kudu_settings_recycle_heading",
                        ))
                        .strong(),
                    );
                    let mut protect_recycle_bin = preferences.protect_recycle_bin;
                    if ui
                        .checkbox(
                            &mut protect_recycle_bin,
                            crate::language::text(language, "kudu_settings_protect_recycle_bin"),
                        )
                        .changed()
                    {
                        pending_update = Some((
                            "cleaner.protectRecycleBin".to_owned(),
                            json!(protect_recycle_bin),
                        ));
                    }
                    ui.small(crate::language::text(
                        language,
                        "kudu_settings_recycle_note",
                    ));
                });

                ui.add_space(8.0);
                ui.group(|ui| {
                    ui.label(
                        RichText::new(crate::language::text(
                            language,
                            "kudu_settings_recent_heading",
                        ))
                        .strong(),
                    );
                    let mut recent_minutes = preferences.skip_recent_minutes;
                    ui.horizontal(|ui| {
                        ui.label(crate::language::text(
                            language,
                            "kudu_settings_recent_label",
                        ));
                        ComboBox::from_id_salt("kudu_settings_skip_recent")
                            .selected_text(format_recent_minutes(recent_minutes, language))
                            .show_ui(ui, |ui| {
                                for minutes in [30_u64, 60, 120, 1_440] {
                                    ui.selectable_value(
                                        &mut recent_minutes,
                                        minutes,
                                        format_recent_minutes(minutes, language),
                                    );
                                }
                            });
                    });
                    ui.small(crate::language::text(language, "kudu_settings_recent_note"));
                    if recent_minutes != preferences.skip_recent_minutes {
                        pending_update = Some((
                            "cleaner.skipRecentMinutes".to_owned(),
                            json!(recent_minutes),
                        ));
                    }
                });

                ui.add_space(8.0);
                ui.group(|ui| {
                    ui.label(
                        RichText::new(crate::language::text(
                            language,
                            "kudu_settings_browser_heading",
                        ))
                        .strong(),
                    );
                    let mut close_browsers = preferences.close_browsers_before_clean;
                    if ui
                        .checkbox(
                            &mut close_browsers,
                            crate::language::text(language, "kudu_settings_close_browsers"),
                        )
                        .changed()
                    {
                        pending_update = Some((
                            "cleaner.closeBrowsersBeforeClean".to_owned(),
                            json!(close_browsers),
                        ));
                    }
                    ui.small(crate::language::text(
                        language,
                        "kudu_settings_browser_note",
                    ));
                });

                ui.add_space(8.0);
                ui.group(|ui| {
                    ui.label(
                        RichText::new(crate::language::text(
                            language,
                            "kudu_settings_deletion_log_heading",
                        ))
                        .strong(),
                    );
                    let mut keep_deletion_log = preferences.keep_deletion_log;
                    if ui
                        .checkbox(
                            &mut keep_deletion_log,
                            crate::language::text(language, "kudu_settings_keep_deletion_log"),
                        )
                        .changed()
                    {
                        pending_update = Some((
                            "cleaner.keepDeletionLog".to_owned(),
                            json!(keep_deletion_log),
                        ));
                    }
                    ui.small(crate::language::text(
                        language,
                        "kudu_settings_deletion_log_note",
                    ));
                });

                ui.add_space(8.0);
                ui.group(|ui| {
                    ui.label(
                        RichText::new(crate::language::text(
                            language,
                            "kudu_settings_exclusions_heading",
                        ))
                        .strong(),
                    );
                    if preferences.exclusions.is_empty() {
                        ui.label(crate::language::text(
                            language,
                            "kudu_settings_exclusions_empty",
                        ));
                    }
                    let mut remove_index = None;
                    for (index, exclusion) in preferences.exclusions.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.monospace(exclusion);
                            if ui
                                .small_button(crate::language::text(
                                    language,
                                    "kudu_settings_remove_exclusion",
                                ))
                                .clicked()
                            {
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
                                .hint_text(crate::language::text(
                                    language,
                                    "kudu_settings_exclusion_hint",
                                )),
                        );
                        if ui
                            .button(crate::language::text(
                                language,
                                "kudu_settings_add_exclusion",
                            ))
                            .clicked()
                        {
                            match validate_kudu_exclusion(&self.exclusion_input) {
                                Ok(exclusion) if preferences.exclusions.contains(&exclusion) => {
                                    self.error = Some(
                                        crate::language::text(
                                            language,
                                            "kudu_settings_exclusion_exists",
                                        )
                                        .to_owned(),
                                    );
                                }
                                Ok(exclusion) => {
                                    let mut exclusions = preferences.exclusions.clone();
                                    exclusions.push(exclusion);
                                    pending_update =
                                        Some(("exclusions".to_owned(), json!(exclusions)));
                                    self.exclusion_input.clear();
                                    self.error = None;
                                }
                                Err(error) => {
                                    self.error = Some(localize_validation_error(&error, language))
                                }
                            }
                        }
                    });
                    ui.small(crate::language::text(
                        language,
                        "kudu_settings_exclusions_note",
                    ));
                });

                ui.add_space(8.0);
                ui.small(crate::language::text(
                    language,
                    "kudu_settings_cloud_handoff",
                ));
            },
        );
        if let Some((path, value)) = pending_update {
            self.start_save(&path, value, language);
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
                    self.error = Some(localize_provider_error(&error, self.language));
                    self.load_receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.loading = false;
                    self.error = Some(
                        crate::language::text(self.language, "kudu_settings_load_stopped")
                            .to_owned(),
                    );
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
                    self.message = Some(
                        crate::language::text(self.language, "kudu_settings_saved").to_owned(),
                    );
                    self.save_receiver = None;
                }
                Ok(Err(error)) => {
                    self.saving = false;
                    self.settings = None;
                    self.error = Some(localize_provider_error(&error, self.language));
                    self.save_receiver = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.saving = false;
                    self.settings = None;
                    self.error = Some(
                        crate::language::text(self.language, "kudu_settings_save_stopped")
                            .to_owned(),
                    );
                    self.save_receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
    }

    fn start_load(&mut self, language: crate::language::Language) {
        if self.loading || self.saving {
            return;
        }
        self.settings = None;
        self.loading = true;
        self.error = None;
        self.message = None;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(load_settings(provider.as_ref(), language));
        });
        self.load_receiver = Some(receiver);
    }

    fn start_save(&mut self, dotted_path: &str, value: Value, language: crate::language::Language) {
        if self.loading || self.saving {
            return;
        }
        self.saving = true;
        self.error = None;
        self.message = None;
        let provider = Arc::clone(&self.provider);
        let dotted_path = dotted_path.to_owned();
        self.language = language;
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(save_setting(
                provider.as_ref(),
                &dotted_path,
                value,
                language,
            ));
        });
        self.save_receiver = Some(receiver);
    }
}

fn localize_provider_error(error: &str, language: crate::language::Language) -> String {
    if error == "Kudu 设置在编辑期间发生变化，请重新加载后重试。" {
        crate::language::text(language, "kudu_settings_external_change").to_owned()
    } else {
        error.to_owned()
    }
}

fn load_settings(
    provider: &dyn KuduSettingsProvider,
    language: crate::language::Language,
) -> SettingsResult {
    let locale = provider.system_locale();
    let config = provider.read_config()?;
    let settings = resolve_settings_for_locale(config, locale.as_deref())?;
    parse_kudu_preferences(&settings)
        .ok_or_else(|| crate::language::text(language, "kudu_settings_invalid_load").to_owned())?;
    Ok(settings)
}

fn save_setting(
    provider: &dyn KuduSettingsProvider,
    dotted_path: &str,
    value: Value,
    language: crate::language::Language,
) -> SettingsResult {
    let locale = provider.system_locale();
    let updated = provider.update_setting(dotted_path, value)?;
    let settings = resolve_settings_for_locale(Some(updated), locale.as_deref())?;
    parse_kudu_preferences(&settings)
        .ok_or_else(|| crate::language::text(language, "kudu_settings_invalid_saved").to_owned())?;
    Ok(settings)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(windows)]
enum RegistryBackupMode {
    Targeted,
    Full,
}

#[cfg(windows)]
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

    fn label(self, language: crate::language::Language) -> &'static str {
        crate::language::text(
            language,
            match self {
                Self::Targeted => "kudu_settings_backup_targeted",
                Self::Full => "kudu_settings_backup_full",
            },
        )
    }
}

struct KuduPreferences {
    backup_path: String,
    #[cfg(windows)]
    backup_mode: RegistryBackupMode,
    protect_recycle_bin: bool,
    skip_recent_minutes: u64,
    close_browsers_before_clean: bool,
    keep_deletion_log: bool,
    exclusions: Vec<String>,
}

fn parse_kudu_preferences(settings: &Value) -> Option<KuduPreferences> {
    let cleaner = settings.get("cleaner")?;
    let backup_path = settings.get("backupPath")?.as_str()?.to_owned();
    validate_kudu_backup_path(&backup_path).ok()?;
    #[cfg(windows)]
    let backup_mode = RegistryBackupMode::parse(settings.get("backupMode")?.as_str()?)?;
    let protect_recycle_bin = cleaner.get("protectRecycleBin")?.as_bool()?;
    let skip_recent_minutes = cleaner.get("skipRecentMinutes")?.as_u64()?;
    let close_browsers_before_clean = cleaner.get("closeBrowsersBeforeClean")?.as_bool()?;
    let keep_deletion_log = cleaner.get("keepDeletionLog")?.as_bool()?;
    let exclusions = settings
        .get("exclusions")?
        .as_array()?
        .iter()
        .map(|value| value.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()?;
    Some(KuduPreferences {
        backup_path,
        #[cfg(windows)]
        backup_mode,
        protect_recycle_bin,
        skip_recent_minutes,
        close_browsers_before_clean,
        keep_deletion_log,
        exclusions,
    })
}

fn validate_selected_backup_directory(
    path: &Path,
    language: crate::language::Language,
) -> Result<String, String> {
    if !path.is_dir() {
        return Err(
            crate::language::text(language, "kudu_settings_backup_not_directory").to_owned(),
        );
    }
    let path = path.to_str().ok_or_else(|| {
        crate::language::text(language, "kudu_settings_backup_invalid_path").to_owned()
    })?;
    validate_kudu_backup_path(path).map_err(|error| localize_validation_error(&error, language))
}

fn localize_validation_error(error: &str, language: crate::language::Language) -> String {
    let key = match error {
        "排除项不能为空，且长度不得超过 32 KiB。" => {
            Some("kudu_settings_exclusion_invalid_length")
        }
        "排除项不能包含目录回退片段。" => Some("kudu_settings_exclusion_parent_path"),
        "排除项必须是绝对路径，或格式为 *.ext 的扩展名规则。" => {
            Some("kudu_settings_exclusion_invalid_format")
        }
        "Kudu 备份目录长度无效或包含控制字符。" => {
            Some("kudu_settings_backup_invalid_length")
        }
        "Kudu 备份目录必须是无目录回退片段的绝对路径。" => {
            Some("kudu_settings_backup_must_be_absolute")
        }
        _ => None,
    };
    key.map(|key| crate::language::text(language, key).to_owned())
        .unwrap_or_else(|| error.to_owned())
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

fn format_recent_minutes(minutes: u64, language: crate::language::Language) -> String {
    let (key, count) = match minutes {
        30 => ("kudu_settings_recent_minutes", 30),
        60 => ("kudu_settings_recent_hour", 1),
        120 => ("kudu_settings_recent_hours", 2),
        1_440 => ("kudu_settings_recent_day", 1),
        _ => {
            return crate::language::text(language, "kudu_settings_recent_legacy")
                .replace("{}", &minutes.to_string())
        }
    };
    crate::language::text(language, key).replace("{}", &count.to_string())
}
