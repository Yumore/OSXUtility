use app_core::kudu_config::KuduSettingsProvider;
use app_core::kudu_game_mode::{
    KuduGameModeActivationResult, KuduGameModeConfig, KuduGameModeOptimization,
    KuduGameModeProvider, KuduGameModeRestoreResult, KuduGameModeStatus,
};
use eframe::egui;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

const OPTIONS: &[(KuduGameModeOptimization, &str, &str)] = &[
    (KuduGameModeOptimization::ServiceWsearch, "Windows Search", "Temporarily stop and disable the Windows Search service."),
    (KuduGameModeOptimization::ServiceSysmain, "SysMain", "Temporarily stop and disable the SysMain service."),
    (KuduGameModeOptimization::ServiceWuauserv, "Windows Update", "Temporarily stop and disable the Windows Update service."),
    (KuduGameModeOptimization::ServiceSpooler, "Print Spooler", "Temporarily stop and disable the print service."),
    (KuduGameModeOptimization::ServiceDiagtrack, "Diagnostic tracking", "Temporarily stop and disable Connected User Experiences."),
    (KuduGameModeOptimization::ProcessKillBrowsers, "Close browsers", "Close Chrome, Firefox, Edge, Opera, Brave, and Vivaldi."),
    (KuduGameModeOptimization::ProcessKillChat, "Close chat apps", "Close Discord, Slack, Teams, Telegram, WhatsApp, and similar apps."),
    (KuduGameModeOptimization::ProcessKillUpdaters, "Close software updaters", "Close common software update processes."),
    (KuduGameModeOptimization::ProcessKillCustom, "Close custom processes", "Close processes matching the custom process names below."),
    (KuduGameModeOptimization::MemoryClearStandby, "Legacy memory option", "Compatibility option only. The old .NET GC action did not clear the system standby list."),
    (KuduGameModeOptimization::SystemFocusAssist, "Suppress notifications", "Temporarily suppress Windows banner notifications and save the original setting."),
    (KuduGameModeOptimization::SystemPowerPlan, "High performance power plan", "Switch to the high performance plan and save the current plan."),
    (KuduGameModeOptimization::SystemPreventSleep, "Prevent sleep", "Keep the system and display awake while game mode is active."),
    (KuduGameModeOptimization::SystemDisableGameBar, "Disable Game DVR capture", "Temporarily turn off Game DVR capture settings."),
    (KuduGameModeOptimization::SystemDisableFseOpt, "Disable full-screen optimizations", "Temporarily adjust Windows full-screen game settings."),
    (KuduGameModeOptimization::SystemDisableTransparency, "Disable transparency", "Temporarily turn off Windows interface transparency."),
    (KuduGameModeOptimization::NetworkFlushDns, "Flush DNS cache", "Run ipconfig /flushdns. This action cannot be undone."),
    (KuduGameModeOptimization::NetworkDisableNagle, "Disable Nagle algorithm", "Temporarily change TCP settings for network interfaces; administrator rights may be required."),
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

    pub(super) fn poll(&mut self, context: &egui::Context, other_operations_busy: bool) {
        if !self.load_started {
            self.start_load();
        }

        if let Some(result) = take_result(
            &mut self.load_receiver,
            "Game mode settings reader stopped unexpectedly.",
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
                Err(error) => self.error = Some(error),
            }
        }

        if let Some(result) = take_result(
            &mut self.save_receiver,
            "Game mode settings writer stopped unexpectedly.",
        ) {
            self.saving = false;
            match result {
                Ok(()) => {
                    self.dirty = false;
                    self.notice =
                        Some("Game mode settings saved to Kudu configuration.".to_owned());
                    self.error = None;
                }
                Err(error) => self.error = Some(error),
            }
        }

        if let Some(result) = take_result(
            &mut self.activate_receiver,
            "Game mode activation worker stopped unexpectedly.",
        ) {
            self.activating = false;
            match result {
                Ok(result) => {
                    self.result_summary = Some(format!(
                        "Activation finished: {} succeeded, {} failed.{}",
                        result.succeeded,
                        result.failed,
                        first_error_suffix(&result.errors),
                    ));
                    self.error = (result.succeeded == 0 && result.failed > 0).then(|| {
                        result
                            .errors
                            .first()
                            .map(|error| error.reason.clone())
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
                    self.error = Some(error.clone());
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
            "Game mode recovery worker stopped unexpectedly.",
        ) {
            self.restoring = false;
            match result {
                Ok(result) => {
                    self.result_summary = Some(format!(
                        "Recovery finished: {} restored, {} failed.{}",
                        result.restored,
                        result.failed,
                        first_error_suffix(&result.errors),
                    ));
                    self.error = (result.failed > 0).then(|| {
                        result
                            .errors
                            .first()
                            .map(|error| error.reason.clone())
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
                    self.error = Some(error.clone());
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
            "Game mode recovery worker stopped unexpectedly.",
        ) {
            self.discarding = false;
            match result {
                Ok(()) => {
                    self.status = None;
                    self.notice = Some("Pending recovery snapshot discarded.".to_owned());
                    self.history_event = Some((
                        "Windows game mode recovery discarded".to_owned(),
                        "Windows Game Mode".to_owned(),
                        "The pending recovery snapshot was discarded by the user.".to_owned(),
                    ));
                    self.refresh_status();
                }
                Err(error) => {
                    self.error = Some(error);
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
            "Game process detector stopped unexpectedly.",
        ) {
            match result {
                Ok(game) => self.handle_detection_result(game, other_operations_busy),
                Err(error) => self.error = Some(error),
            }
        }

        if let Some(result) = take_result(
            &mut self.status_receiver,
            "Game mode status reader stopped unexpectedly.",
        ) {
            match result {
                Ok(status) => self.status = Some(status),
                Err(error) => self.error = Some(error),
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
    ) {
        if !self.load_started {
            self.start_load();
        }
        crate::material_card(ui, theme, |ui| {
            ui.heading("Windows game mode");
            ui.label("Apply selected Windows optimizations for a game session. Reversible changes are snapshotted first and can be restored here.");
            if self.loading {
                crate::loading(ui, "Loading game mode settings...");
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
            self.render_status(ui);
            let active = self.status.as_ref().is_some_and(|status| status.active);
            let pending = self
                .status
                .as_ref()
                .is_some_and(|status| status.pending_restore);
            let can_edit =
                self.config_loaded && !self.busy() && !active && !pending && !other_operations_busy;
            let mut changed = false;
            ui.add_enabled_ui(can_edit, |ui| {
                ui.collapsing("Services", |ui| {
                    changed |= render_options(ui, &mut self.config, &OPTIONS[0..5]);
                });
                ui.collapsing("Processes", |ui| {
                    changed |= render_options(ui, &mut self.config, &OPTIONS[5..9]);
                    ui.label(
                        "Process names to close (one per line; commas and semicolons also work)",
                    );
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
                ui.collapsing("Memory", |ui| {
                    changed |= render_options(ui, &mut self.config, &OPTIONS[9..10]);
                });
                ui.collapsing("System", |ui| {
                    changed |= render_options(ui, &mut self.config, &OPTIONS[10..16]);
                });
                ui.collapsing("Network", |ui| {
                    changed |= render_options(ui, &mut self.config, &OPTIONS[16..18]);
                });
                ui.separator();
                changed |= ui
                    .checkbox(
                        &mut self.config.auto_detect,
                        "Automatically enable when a game process is detected",
                    )
                    .changed();
                changed |= ui
                    .checkbox(
                        &mut self.config.auto_deactivate,
                        "Restore settings after the game exits",
                    )
                    .changed();
                ui.label("Game process names (one per line; empty uses the built-in list)");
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
                self.notice = Some("Game mode settings have unsaved changes.".to_owned());
            }
            if self.config.auto_detect {
                ui.small("Automatic activation can stop selected applications and services without a per-session prompt.");
            }
            if self
                .config
                .enabled_optimizations
                .contains(&KuduGameModeOptimization::MemoryClearStandby)
            {
                ui.small("The legacy memory option is retained for configuration compatibility and performs no system memory purge.");
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        can_edit && !self.saving && self.dirty,
                        egui::Button::new("Save settings"),
                    )
                    .clicked()
                {
                    self.start_save();
                }
                if ui
                    .add_enabled(
                        can_edit
                            && !self.activating
                            && !self.config.enabled_optimizations.is_empty(),
                        egui::Button::new("Enable game mode…"),
                    )
                    .clicked()
                {
                    match self.config.validate() {
                        Ok(()) => self.confirm_activation = true,
                        Err(error) => self.error = Some(error.to_owned()),
                    }
                }
                if ui
                    .add_enabled(
                        active && !self.busy() && !other_operations_busy,
                        egui::Button::new("Restore settings"),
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
                        egui::Button::new("Retry recovery"),
                    )
                    .clicked()
                {
                    self.start_restore();
                }
                if ui
                    .add_enabled(
                        pending && !self.busy() && !other_operations_busy,
                        egui::Button::new("Discard recovery snapshot…"),
                    )
                    .clicked()
                {
                    self.confirm_discard = true;
                }
                if ui
                    .add_enabled(!self.busy(), egui::Button::new("Reload"))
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
                egui::Window::new("Confirm game mode")
                    .collapsible(false)
                    .resizable(false)
                    .show(ui.ctx(), |ui| {
                        ui.label("Selected options may close applications, stop Windows services, and change system settings. Reversible values are saved first; DNS cache flushes and terminated processes cannot be undone.");
                        ui.horizontal(|ui| {
                            if ui.button("Review settings").clicked() { self.confirm_activation = false; }
                            if ui.add_enabled(!other_operations_busy && !self.busy(), egui::Button::new("Confirm and enable")).clicked() {
                                self.confirm_activation = false;
                                self.start_activation(false);
                            }
                        });
                    });
            }
            if self.confirm_discard {
                egui::Window::new("Discard recovery snapshot?")
                    .collapsible(false)
                    .resizable(false)
                    .show(ui.ctx(), |ui| {
                        ui.colored_label(app_material::error(), "This permanently deletes the recovery data. Windows settings may remain changed and become impossible to restore through this app.");
                        ui.horizontal(|ui| {
                            if ui.button("Keep recovery data").clicked() { self.confirm_discard = false; }
                            if ui.add_enabled(!other_operations_busy && !self.busy(), egui::Button::new("Discard snapshot")).clicked() {
                                self.confirm_discard = false;
                                self.start_discard();
                            }
                        });
                    });
            }
        });
    }

    fn render_status(&self, ui: &mut egui::Ui) {
        match self.status.as_ref() {
            Some(status) if status.active => {
                ui.colored_label(app_material::warning(), "Game mode is active");
                if let Some(time) = &status.activated_at {
                    ui.small(format!("Started: {time}"));
                }
                if let Some(game) = &self.detected_game {
                    ui.small(format!("Detected game: {game}"));
                }
            }
            Some(status) if status.pending_restore => {
                ui.colored_label(app_material::warning(), "Some settings still need recovery");
                if let Some(reason) = &status.pending_reason {
                    ui.small(format!("Recovery status: {reason}"));
                }
            }
            Some(_) => {
                ui.colored_label(app_material::success(), "Game mode is ready");
            }
            None => {
                ui.small("Game mode status has not loaded yet.");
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

    fn start_save(&mut self) {
        if let Err(error) = self.config.validate() {
            self.error = Some(error.to_owned());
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
) -> bool {
    let mut changed = false;
    for (optimization, label, description) in options {
        let mut selected = config.enabled_optimizations.contains(optimization);
        if ui
            .checkbox(&mut selected, *label)
            .on_hover_text(*description)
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
        ui.small(*description);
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

fn first_error_suffix(errors: &[app_core::kudu_game_mode::KuduGameModeRestoreErrorItem]) -> String {
    errors.first().map_or(String::new(), |error| {
        format!(" First error: {}", error.reason)
    })
}
