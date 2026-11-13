use app_core::kudu_config::KuduSettingsProvider;
use app_core::kudu_game_mode::{
    KuduGameModeActivationResult, KuduGameModeConfig, KuduGameModeOptimization,
    KuduGameModeProvider, KuduGameModeRestoreResult, KuduGameModeStatus,
};
use eframe::egui;
use std::borrow::Cow;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

const OPTIONS: &[(KuduGameModeOptimization, &str, &str)] = &[
    (
        KuduGameModeOptimization::ServiceWsearch,
        "game_mode_opt_windows_search",
        "game_mode_desc_windows_search",
    ),
    (
        KuduGameModeOptimization::ServiceSysmain,
        "game_mode_opt_sysmain",
        "game_mode_desc_sysmain",
    ),
    (
        KuduGameModeOptimization::ServiceWuauserv,
        "game_mode_opt_windows_update",
        "game_mode_desc_windows_update",
    ),
    (
        KuduGameModeOptimization::ServiceSpooler,
        "game_mode_opt_print_spooler",
        "game_mode_desc_print_spooler",
    ),
    (
        KuduGameModeOptimization::ServiceDiagtrack,
        "game_mode_opt_diagnostic_tracking",
        "game_mode_desc_diagnostic_tracking",
    ),
    (
        KuduGameModeOptimization::ProcessKillBrowsers,
        "game_mode_opt_close_browsers",
        "game_mode_desc_close_browsers",
    ),
    (
        KuduGameModeOptimization::ProcessKillChat,
        "game_mode_opt_close_chat",
        "game_mode_desc_close_chat",
    ),
    (
        KuduGameModeOptimization::ProcessKillUpdaters,
        "game_mode_opt_close_updaters",
        "game_mode_desc_close_updaters",
    ),
    (
        KuduGameModeOptimization::ProcessKillCustom,
        "game_mode_opt_close_custom",
        "game_mode_desc_close_custom",
    ),
    (
        KuduGameModeOptimization::MemoryClearStandby,
        "game_mode_opt_legacy_memory",
        "game_mode_desc_legacy_memory",
    ),
    (
        KuduGameModeOptimization::SystemFocusAssist,
        "game_mode_opt_suppress_notifications",
        "game_mode_desc_suppress_notifications",
    ),
    (
        KuduGameModeOptimization::SystemPowerPlan,
        "game_mode_opt_high_performance",
        "game_mode_desc_high_performance",
    ),
    (
        KuduGameModeOptimization::SystemPreventSleep,
        "game_mode_opt_prevent_sleep",
        "game_mode_desc_prevent_sleep",
    ),
    (
        KuduGameModeOptimization::SystemDisableGameBar,
        "game_mode_opt_disable_game_dvr",
        "game_mode_desc_disable_game_dvr",
    ),
    (
        KuduGameModeOptimization::SystemDisableFseOpt,
        "game_mode_opt_disable_fullscreen",
        "game_mode_desc_disable_fullscreen",
    ),
    (
        KuduGameModeOptimization::SystemDisableTransparency,
        "game_mode_opt_disable_transparency",
        "game_mode_desc_disable_transparency",
    ),
    (
        KuduGameModeOptimization::NetworkFlushDns,
        "game_mode_opt_flush_dns",
        "game_mode_desc_flush_dns",
    ),
    (
        KuduGameModeOptimization::NetworkDisableNagle,
        "game_mode_opt_disable_nagle",
        "game_mode_desc_disable_nagle",
    ),
];

type Channel<T> = mpsc::Receiver<Result<T, String>>;

pub(super) struct KuduGameModePanel {
    provider: Arc<dyn KuduGameModeProvider>,
    settings: Arc<dyn KuduSettingsProvider>,
    config: KuduGameModeConfig,
    process_kill_input: String,
    game_process_input: String,
    config_loaded: bool,
    load_started: bool,
    loading: bool,
    saving: bool,
    activating: bool,
    restoring: bool,
    discarding: bool,
    confirm_activation: bool,
    confirm_discard: bool,
    dirty: bool,
    load_receiver: Option<Channel<(KuduGameModeConfig, KuduGameModeStatus)>>,
    save_receiver: Option<Channel<()>>,
    activate_receiver: Option<Channel<KuduGameModeActivationResult>>,
    restore_receiver: Option<Channel<KuduGameModeRestoreResult>>,
    discard_receiver: Option<Channel<()>>,
    detect_receiver: Option<Channel<Option<String>>>,
    status_receiver: Option<Channel<KuduGameModeStatus>>,
    status: Option<KuduGameModeStatus>,
    detected_game: Option<String>,
    pending_auto_game: Option<String>,
    suppressed_game: Option<String>,
    next_detection: Instant,
    next_status_refresh: Instant,
    error: Option<String>,
    notice: Option<String>,
    result_summary: Option<String>,
    history_event: Option<(String, String, String)>,
}

impl KuduGameModePanel {
    pub(super) fn new(
        provider: Arc<dyn KuduGameModeProvider>,
        settings: Arc<dyn KuduSettingsProvider>,
    ) -> Self {
        Self {
            provider,
            settings,
            config: KuduGameModeConfig::default(),
            process_kill_input: String::new(),
            game_process_input: String::new(),
            config_loaded: false,
            load_started: false,
            loading: false,
            saving: false,
            activating: false,
            restoring: false,
            discarding: false,
            confirm_activation: false,
            confirm_discard: false,
            dirty: false,
            load_receiver: None,
            save_receiver: None,
            activate_receiver: None,
            restore_receiver: None,
            discard_receiver: None,
            detect_receiver: None,
            status_receiver: None,
            status: None,
            detected_game: None,
            pending_auto_game: None,
            suppressed_game: None,
            next_detection: Instant::now(),
            next_status_refresh: Instant::now() + Duration::from_secs(10),
            error: None,
            notice: None,
            result_summary: None,
            history_event: None,
        }
    }

    pub(super) fn busy(&self) -> bool {
        self.loading || self.saving || self.activating || self.restoring || self.discarding
    }

    pub(super) fn take_history_event(&mut self) -> Option<(String, String, String)> {
        self.history_event.take()
    }

    pub(super) fn poll(
        &mut self,
        context: &egui::Context,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        if !self.load_started {
            self.start_load();
        }

        if let Some(result) = take_result(
            &mut self.load_receiver,
            game_mode_text(language, "game_mode_reader_stopped"),
        ) {
            self.loading = false;
            match result {
                Ok((config, status)) => {
                    self.process_kill_input = config.custom_process_kill_list.join("\n");
                    self.game_process_input = config.custom_game_processes.join("\n");
                    self.config = config;
                    self.status = Some(status);
                    self.config_loaded = true;
                    self.dirty = false;
                    self.error = None;
                }
                Err(error) => self.error = Some(game_mode_error(language, &error).into_owned()),
            }
        }

        if let Some(result) = take_result(
            &mut self.save_receiver,
            game_mode_text(language, "game_mode_writer_stopped"),
        ) {
            self.saving = false;
            match result {
                Ok(()) => {
                    self.dirty = false;
                    self.notice =
                        Some(game_mode_text(language, "game_mode_settings_saved").to_owned());
                    self.error = None;
                }
                Err(error) => self.error = Some(game_mode_error(language, &error).into_owned()),
            }
        }

        if let Some(result) = take_result(
            &mut self.activate_receiver,
            game_mode_text(language, "game_mode_activation_stopped"),
        ) {
            self.activating = false;
            match result {
                Ok(result) => {
                    self.result_summary = Some(game_mode_format(
                        language,
                        "game_mode_activation_summary",
                        &[
                            ("succeeded", result.succeeded.to_string()),
                            ("failed", result.failed.to_string()),
                            ("details", first_error_suffix(language, &result.errors)),
                        ],
                    ));
                    self.error = (result.succeeded == 0 && result.failed > 0).then(|| {
                        result
                            .errors
                            .first()
                            .map(|error| game_mode_error(language, &error.reason).into_owned())
                            .unwrap_or_default()
                    });
                    self.notice = None;
                    self.status = result.snapshot.as_ref().map(|snapshot| snapshot.status());
                    if result.succeeded > 0 {
                        self.dirty = false;
                        self.detected_game = self.pending_auto_game.take();
                    } else {
                        self.pending_auto_game = None;
                        self.detected_game = None;
                    }
                    self.history_event = Some((
                        "Windows game mode activation".to_owned(),
                        "Windows Game Mode".to_owned(),
                        format!(
                            "{} optimizations succeeded; {} failed.",
                            result.succeeded, result.failed
                        ),
                    ));
                    self.refresh_status();
                }
                Err(error) => {
                    self.error = Some(game_mode_error(language, &error).into_owned());
                    self.pending_auto_game = None;
                    self.detected_game = None;
                    self.history_event = Some((
                        "Windows game mode activation failed".to_owned(),
                        "Windows Game Mode".to_owned(),
                        "Activation failed; see the game mode panel for details.".to_owned(),
                    ));
                }
            }
        }

        if let Some(result) = take_result(
            &mut self.restore_receiver,
            game_mode_text(language, "game_mode_recovery_stopped"),
        ) {
            self.restoring = false;
            match result {
                Ok(result) => {
                    self.result_summary = Some(game_mode_format(
                        language,
                        "game_mode_recovery_summary",
                        &[
                            ("restored", result.restored.to_string()),
                            ("failed", result.failed.to_string()),
                            ("details", first_error_suffix(language, &result.errors)),
                        ],
                    ));
                    self.error = (result.failed > 0).then(|| {
                        result
                            .errors
                            .first()
                            .map(|error| game_mode_error(language, &error.reason).into_owned())
                            .unwrap_or_default()
                    });
                    self.notice = None;
                    self.status = None;
                    self.history_event = Some((
                        "Windows game mode recovery".to_owned(),
                        "Windows Game Mode".to_owned(),
                        format!(
                            "{} settings restored; {} failed.",
                            result.restored, result.failed
                        ),
                    ));
                    self.refresh_status();
                }
                Err(error) => {
                    self.error = Some(game_mode_error(language, &error).into_owned());
                    self.history_event = Some((
                        "Windows game mode recovery failed".to_owned(),
                        "Windows Game Mode".to_owned(),
                        "Recovery failed; see the game mode panel for details.".to_owned(),
                    ));
                }
            }
        }

        if let Some(result) = take_result(
            &mut self.discard_receiver,
            game_mode_text(language, "game_mode_discard_stopped"),
        ) {
            self.discarding = false;
            match result {
                Ok(()) => {
                    self.status = None;
                    self.notice =
                        Some(game_mode_text(language, "game_mode_snapshot_discarded").to_owned());
                    self.history_event = Some((
                        "Windows game mode recovery discarded".to_owned(),
                        "Windows Game Mode".to_owned(),
                        "The pending recovery snapshot was discarded by the user.".to_owned(),
                    ));
                    self.refresh_status();
                }
                Err(error) => {
                    self.error = Some(game_mode_error(language, &error).into_owned());
                    self.history_event = Some((
                        "Windows game mode recovery discard failed".to_owned(),
                        "Windows Game Mode".to_owned(),
                        "Recovery snapshot was not discarded; see the game mode panel for details."
                            .to_owned(),
                    ));
                }
            }
        }

        if let Some(result) = take_result(
            &mut self.detect_receiver,
            game_mode_text(language, "game_mode_detector_stopped"),
        ) {
            match result {
                Ok(game) => self.handle_detection_result(game, other_operations_busy),
                Err(error) => self.error = Some(game_mode_error(language, &error).into_owned()),
            }
        }

        if let Some(result) = take_result(
            &mut self.status_receiver,
            game_mode_text(language, "game_mode_status_reader_stopped"),
        ) {
            match result {
                Ok(status) => self.status = Some(status),
                Err(error) => self.error = Some(game_mode_error(language, &error).into_owned()),
            }
        }

        let now = Instant::now();
        if self.config_loaded
            && self.config.auto_detect
            && self.detect_receiver.is_none()
            && now >= self.next_detection
        {
            self.start_detection();
            self.next_detection = now + Duration::from_secs(10);
        }
        if self.config_loaded && self.status_receiver.is_none() && now >= self.next_status_refresh {
            self.refresh_status();
            self.next_status_refresh = now + Duration::from_secs(10);
        }
        if self.busy() || self.detect_receiver.is_some() || self.status_receiver.is_some() {
            context.request_repaint_after(Duration::from_millis(200));
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: app_material::ThemeMode,
        other_operations_busy: bool,
        language: crate::language::Language,
    ) {
        if !self.load_started {
            self.start_load();
        }
        crate::material_card(ui, theme, |ui| {
            ui.heading(game_mode_text(language, "game_mode_title"));
            ui.label(game_mode_text(language, "game_mode_description"));
            if self.loading {
                crate::loading(ui, game_mode_text(language, "game_mode_loading"));
            }
            if let Some(error) = &self.error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some(notice) = &self.notice {
                ui.colored_label(app_material::success(), notice);
            }
            if let Some(summary) = &self.result_summary {
                ui.strong(summary);
            }
            self.render_status(ui, language);
            let active = self.status.as_ref().is_some_and(|status| status.active);
            let pending = self
                .status
                .as_ref()
                .is_some_and(|status| status.pending_restore);
            let can_edit =
                self.config_loaded && !self.busy() && !active && !pending && !other_operations_busy;
            let mut changed = false;
            ui.add_enabled_ui(can_edit, |ui| {
                ui.collapsing(game_mode_text(language, "game_mode_services"), |ui| {
                    changed |= render_options(ui, &mut self.config, &OPTIONS[0..5], language);
                });
                ui.collapsing(game_mode_text(language, "game_mode_processes"), |ui| {
                    changed |= render_options(ui, &mut self.config, &OPTIONS[5..9], language);
                    ui.label(game_mode_text(language, "game_mode_process_names"));
                    if ui
                        .add(
                            egui::TextEdit::multiline(&mut self.process_kill_input).desired_rows(2),
                        )
                        .changed()
                    {
                        self.config.custom_process_kill_list =
                            parse_name_list(&self.process_kill_input);
                        changed = true;
                    }
                });
                ui.collapsing(game_mode_text(language, "game_mode_memory"), |ui| {
                    changed |= render_options(ui, &mut self.config, &OPTIONS[9..10], language);
                });
                ui.collapsing(game_mode_text(language, "game_mode_system"), |ui| {
                    changed |= render_options(ui, &mut self.config, &OPTIONS[10..16], language);
                });
                ui.collapsing(game_mode_text(language, "game_mode_network"), |ui| {
                    changed |= render_options(ui, &mut self.config, &OPTIONS[16..18], language);
                });
                ui.separator();
                changed |= ui
                    .checkbox(
                        &mut self.config.auto_detect,
                        game_mode_text(language, "game_mode_auto_activate"),
                    )
                    .changed();
                changed |= ui
                    .checkbox(
                        &mut self.config.auto_deactivate,
                        game_mode_text(language, "game_mode_auto_restore"),
                    )
                    .changed();
                ui.label(game_mode_text(language, "game_mode_game_process_names"));
                if ui
                    .add(egui::TextEdit::multiline(&mut self.game_process_input).desired_rows(2))
                    .changed()
                {
                    self.config.custom_game_processes = parse_name_list(&self.game_process_input);
                    changed = true;
                }
            });
            if changed {
                self.dirty = true;
                self.notice =
                    Some(game_mode_text(language, "game_mode_unsaved_changes").to_owned());
            }
            if self.config.auto_detect {
                ui.small(game_mode_text(language, "game_mode_automatic_warning"));
            }
            if self
                .config
                .enabled_optimizations
                .contains(&KuduGameModeOptimization::MemoryClearStandby)
            {
                ui.small(game_mode_text(language, "game_mode_legacy_memory_warning"));
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        can_edit && !self.saving && self.dirty,
                        egui::Button::new(game_mode_text(language, "game_mode_save")),
                    )
                    .clicked()
                {
                    self.start_save(language);
                }
                if ui
                    .add_enabled(
                        can_edit
                            && !self.activating
                            && !self.config.enabled_optimizations.is_empty(),
                        egui::Button::new(game_mode_text(language, "game_mode_enable")),
                    )
                    .clicked()
                {
                    match self.config.validate() {
                        Ok(()) => self.confirm_activation = true,
                        Err(error) => {
                            self.error = Some(game_mode_error(language, error).into_owned())
                        }
                    }
                }
                if ui
                    .add_enabled(
                        active && !self.busy() && !other_operations_busy,
                        egui::Button::new(game_mode_text(language, "game_mode_restore")),
                    )
                    .clicked()
                {
                    if let Some(game) = self.detected_game.clone() {
                        self.suppressed_game = Some(game);
                    }
                    self.confirm_activation = false;
                    self.start_restore();
                }
                if ui
                    .add_enabled(
                        pending && !self.busy() && !other_operations_busy,
                        egui::Button::new(game_mode_text(language, "game_mode_retry")),
                    )
                    .clicked()
                {
                    self.start_restore();
                }
                if ui
                    .add_enabled(
                        pending && !self.busy() && !other_operations_busy,
                        egui::Button::new(game_mode_text(language, "game_mode_discard")),
                    )
                    .clicked()
                {
                    self.confirm_discard = true;
                }
                if ui
                    .add_enabled(
                        !self.busy(),
                        egui::Button::new(game_mode_text(language, "game_mode_reload")),
                    )
                    .clicked()
                {
                    self.config_loaded = false;
                    self.load_started = false;
                    self.dirty = false;
                    self.notice = None;
                    self.result_summary = None;
                    self.detect_receiver = None;
                    self.status_receiver = None;
                    self.error = None;
                }
            });
            if self.confirm_activation {
                egui::Window::new(game_mode_text(language, "game_mode_confirm_title"))
                    .collapsible(false)
                    .resizable(false)
                    .show(ui.ctx(), |ui| {
                        ui.label(game_mode_text(language, "game_mode_confirm_description"));
                        ui.horizontal(|ui| {
                            if ui
                                .button(game_mode_text(language, "game_mode_review"))
                                .clicked()
                            {
                                self.confirm_activation = false;
                            }
                            if ui
                                .add_enabled(
                                    !other_operations_busy && !self.busy(),
                                    egui::Button::new(game_mode_text(
                                        language,
                                        "game_mode_confirm_enable",
                                    )),
                                )
                                .clicked()
                            {
                                self.confirm_activation = false;
                                self.start_activation(false);
                            }
                        });
                    });
            }
            if self.confirm_discard {
                egui::Window::new(game_mode_text(language, "game_mode_discard_title"))
                    .collapsible(false)
                    .resizable(false)
                    .show(ui.ctx(), |ui| {
                        ui.colored_label(
                            app_material::error(),
                            game_mode_text(language, "game_mode_discard_warning"),
                        );
                        ui.horizontal(|ui| {
                            if ui
                                .button(game_mode_text(language, "game_mode_keep_recovery"))
                                .clicked()
                            {
                                self.confirm_discard = false;
                            }
                            if ui
                                .add_enabled(
                                    !other_operations_busy && !self.busy(),
                                    egui::Button::new(game_mode_text(
                                        language,
                                        "game_mode_discard_confirm",
                                    )),
                                )
                                .clicked()
                            {
                                self.confirm_discard = false;
                                self.start_discard();
                            }
                        });
                    });
            }
        });
    }

    fn render_status(&self, ui: &mut egui::Ui, language: crate::language::Language) {
        match self.status.as_ref() {
            Some(status) if status.active => {
                ui.colored_label(
                    app_material::warning(),
                    game_mode_text(language, "game_mode_status_active"),
                );
                if let Some(time) = &status.activated_at {
                    ui.small(game_mode_format(
                        language,
                        "game_mode_started",
                        &[("value", time.clone())],
                    ));
                }
                if let Some(game) = &self.detected_game {
                    ui.small(game_mode_format(
                        language,
                        "game_mode_detected_game",
                        &[("value", game.clone())],
                    ));
                }
            }
            Some(status) if status.pending_restore => {
                ui.colored_label(
                    app_material::warning(),
                    game_mode_text(language, "game_mode_status_recovery"),
                );
                if let Some(reason) = &status.pending_reason {
                    ui.small(game_mode_format(
                        language,
                        "game_mode_recovery_status",
                        &[("value", game_mode_error(language, reason).into_owned())],
                    ));
                }
            }
            Some(_) => {
                ui.colored_label(
                    app_material::success(),
                    game_mode_text(language, "game_mode_status_ready"),
                );
            }
            None => {
                ui.small(game_mode_text(language, "game_mode_status_loading"));
            }
        }
    }

    fn start_load(&mut self) {
        self.load_started = true;
        self.loading = true;
        let settings = Arc::clone(&self.settings);
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.load_receiver = Some(receiver);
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
                    .map_err(|error| format!("Could not parse game mode settings: {error}"))?
                    .unwrap_or_default();
                config.validate().map_err(str::to_owned)?;
                Ok((config, provider.status()?))
            })();
            let _ = sender.send(result);
        });
    }

    fn start_save(&mut self, language: crate::language::Language) {
        if let Err(error) = self.config.validate() {
            self.error = Some(game_mode_error(language, error).into_owned());
            return;
        }
        self.saving = true;
        self.notice = None;
        self.error = None;
        let settings = Arc::clone(&self.settings);
        let config = self.config.clone();
        let (sender, receiver) = mpsc::channel();
        self.save_receiver = Some(receiver);
        thread::spawn(move || {
            let _ = sender.send(persist_config(settings.as_ref(), &config));
        });
    }

    fn start_activation(&mut self, automatic: bool) {
        if self.busy() || !self.config_loaded {
            return;
        }
        if !automatic {
            self.pending_auto_game = None;
        }
        self.activating = true;
        self.notice = None;
        self.error = None;
        self.result_summary = None;
        let settings = Arc::clone(&self.settings);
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

    fn start_restore(&mut self) {
        if self.busy() {
            return;
        }
        self.restoring = true;
        self.notice = None;
        self.error = None;
        self.result_summary = None;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.restore_receiver = Some(receiver);
        thread::spawn(move || {
            let _ = sender.send(provider.deactivate());
        });
    }

    fn start_discard(&mut self) {
        if self.busy() {
            return;
        }
        self.discarding = true;
        self.notice = None;
        self.error = None;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.discard_receiver = Some(receiver);
        thread::spawn(move || {
            let _ = sender.send(provider.discard_pending_restore());
        });
    }

    fn start_detection(&mut self) {
        let provider = Arc::clone(&self.provider);
        let game_processes = self.config.custom_game_processes.clone();
        let (sender, receiver) = mpsc::channel();
        self.detect_receiver = Some(receiver);
        thread::spawn(move || {
            let _ = sender.send(provider.detect_running_game(&game_processes));
        });
    }

    fn handle_detection_result(&mut self, game: Option<String>, other_operations_busy: bool) {
        match game {
            Some(game) => {
                if self.detected_game.is_some()
                    || self
                        .suppressed_game
                        .as_deref()
                        .is_some_and(|suppressed| suppressed.eq_ignore_ascii_case(&game))
                {
                    return;
                }
                if self.status.as_ref().is_some_and(|status| status.active) {
                    self.detected_game = Some(game);
                } else if self.config.auto_detect
                    && !self.busy()
                    && !other_operations_busy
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
                    && !self.busy()
                    && !other_operations_busy
                {
                    self.start_restore();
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

fn take_result<T>(
    receiver: &mut Option<Channel<T>>,
    disconnected: &str,
) -> Option<Result<T, String>> {
    let channel = receiver.as_ref()?;
    match channel.try_recv() {
        Ok(result) => {
            *receiver = None;
            Some(result)
        }
        Err(mpsc::TryRecvError::Disconnected) => {
            *receiver = None;
            Some(Err(disconnected.to_owned()))
        }
        Err(mpsc::TryRecvError::Empty) => None,
    }
}

fn render_options(
    ui: &mut egui::Ui,
    config: &mut KuduGameModeConfig,
    options: &[(KuduGameModeOptimization, &str, &str)],
    language: crate::language::Language,
) -> bool {
    let mut changed = false;
    for (optimization, label_key, description_key) in options {
        let label = game_mode_text(language, label_key);
        let description = game_mode_text(language, description_key);
        let mut selected = config.enabled_optimizations.contains(optimization);
        if ui
            .checkbox(&mut selected, label)
            .on_hover_text(description)
            .changed()
        {
            if selected {
                config.enabled_optimizations.push(*optimization);
            } else {
                config
                    .enabled_optimizations
                    .retain(|item| item != optimization);
            }
            changed = true;
        }
        ui.small(description);
    }
    changed
}

fn parse_name_list(value: &str) -> Vec<String> {
    let mut names = Vec::new();
    for name in value
        .split(['\n', ',', ';'])
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        if !names
            .iter()
            .any(|existing: &String| existing.eq_ignore_ascii_case(name))
        {
            names.push(name.to_owned());
        }
    }
    names
}

fn persist_config(
    settings: &dyn KuduSettingsProvider,
    config: &KuduGameModeConfig,
) -> Result<(), String> {
    config.validate().map_err(str::to_owned)?;
    settings
        .update_setting(
            "gameMode",
            serde_json::to_value(config)
                .map_err(|error| format!("Could not serialize game mode settings: {error}"))?,
        )
        .map(|_| ())
}

fn game_mode_text(language: crate::language::Language, key: &str) -> &'static str {
    crate::language::text(language, key)
}

fn game_mode_error<'a>(language: crate::language::Language, message: &'a str) -> Cow<'a, str> {
    let key = match message {
        "最多允许配置 30 项游戏模式优化。" => "game_mode_error_too_many_options",
        "游戏模式优化列表不能包含重复项目。" => {
            "game_mode_error_duplicate_options"
        }
        "自定义进程列表最多允许 50 项。" => "game_mode_error_too_many_processes",
        "进程名称只能包含字母、数字、空格、点、下划线和连字符，长度为 1–100。" => {
            "game_mode_error_invalid_process_name"
        }
        "游戏模式快照时间戳无效。" => "game_mode_error_snapshot_timestamp",
        "游戏模式快照项目数超出上限。" => "game_mode_error_snapshot_limit",
        "游戏模式快照包含不允许的服务状态。" => "game_mode_error_snapshot_service",
        "游戏模式快照包含无效的进程记录。" => "game_mode_error_snapshot_process",
        "游戏模式快照的电源计划标识无效。" => "game_mode_error_snapshot_power_plan",
        "游戏模式快照的专注助手状态无效。" => {
            "game_mode_error_snapshot_focus_assist"
        }
        "游戏模式快照包含不允许的网络接口状态。" => {
            "game_mode_error_snapshot_network"
        }
        "游戏模式快照包含不允许的注册表状态。" => {
            "game_mode_error_snapshot_registry"
        }
        "游戏模式快照中的恢复错误超出允许范围。" => {
            "game_mode_error_snapshot_recovery"
        }
        _ => return Cow::Borrowed(message),
    };
    Cow::Borrowed(game_mode_text(language, key))
}

fn game_mode_format(
    language: crate::language::Language,
    key: &str,
    values: &[(&str, String)],
) -> String {
    let mut output = String::new();
    let mut template = game_mode_text(language, key);
    while let Some(open) = template.find('{') {
        output.push_str(&template[..open]);
        let after_open = &template[open + 1..];
        let Some(close) = after_open.find('}') else {
            output.push_str(&template[open..]);
            template = "";
            break;
        };
        let name = &after_open[..close];
        if let Some((_, value)) = values.iter().find(|(candidate, _)| *candidate == name) {
            output.push_str(value);
        } else {
            output.push_str(&template[open..open + close + 2]);
        }
        template = &after_open[close + 1..];
    }
    output.push_str(template);
    output
}

fn first_error_suffix(
    language: crate::language::Language,
    errors: &[app_core::kudu_game_mode::KuduGameModeRestoreErrorItem],
) -> String {
    errors.first().map_or(String::new(), |error| {
        game_mode_format(
            language,
            "game_mode_first_error",
            &[("reason", error.reason.clone())],
        )
    })
}
