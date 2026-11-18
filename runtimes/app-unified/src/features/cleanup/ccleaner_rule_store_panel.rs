use crate::language::Language;
use crate::material_card;
use app_core::cancellation::CancellationToken;
use app_core::ccleaner_rule_store::CcleanerRuleStoreItem;
use app_core::ccleaner_rules::CcleanerRule;
use app_material::ThemeMode;
use app_platform_windows::{CachedRulePack, RulePackImportOutcome, WindowsCcleanerRuleStore};
use eframe::egui;
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

enum WorkerMessage {
    Index(Result<Vec<CcleanerRuleStoreItem>, String>),
    CacheList(Result<Vec<CachedRulePack>, String>),
    Import(Result<RulePackImportOutcome, String>),
    Delete(Result<String, String>),
    Clear(Result<usize, String>),
    OpenCache(Result<(), String>),
}

/// Remote C Cleaner Plus rule packs and the local, validated pack cache.
pub(super) struct CcleanerRuleStorePanel {
    provider: Arc<WindowsCcleanerRuleStore>,
    language: Language,
    items: Vec<CcleanerRuleStoreItem>,
    selected_filename: Option<String>,
    index_loaded: bool,
    loading_index: bool,
    importing: bool,
    busy: bool,
    cancellation: CancellationToken,
    receiver: Option<mpsc::Receiver<WorkerMessage>>,
    error: Option<String>,
    notice: Option<String>,
    imported_rule_set: Option<(
        Option<Vec<CcleanerRule>>,
        Vec<CcleanerRule>,
        Option<Vec<bool>>,
    )>,
    cache_dialog_open: bool,
    cache_loading: bool,
    cached_packs: Vec<CachedRulePack>,
    cache_selected_filename: Option<String>,
    cache_error: Option<String>,
    cache_notice: Option<String>,
    confirm_delete: Option<String>,
    confirm_clear: bool,
}

impl CcleanerRuleStorePanel {
    pub(super) fn new(provider: Arc<WindowsCcleanerRuleStore>) -> Self {
        Self {
            provider,
            language: Language::SimplifiedChinese,
            items: Vec::new(),
            selected_filename: None,
            index_loaded: false,
            loading_index: false,
            importing: false,
            busy: false,
            cancellation: CancellationToken::default(),
            receiver: None,
            error: None,
            notice: None,
            imported_rule_set: None,
            cache_dialog_open: false,
            cache_loading: false,
            cached_packs: Vec::new(),
            cache_selected_filename: None,
            cache_error: None,
            cache_notice: None,
            confirm_delete: None,
            confirm_clear: false,
        }
    }

    pub(super) fn is_busy(&self) -> bool {
        self.busy
    }

    pub(super) fn refresh_on_entry(&mut self) {
        if !self.index_loaded && !self.busy {
            self.start_index_load(false);
        }
    }

    pub(super) fn take_imported_rule_set(
        &mut self,
    ) -> Option<(
        Option<Vec<CcleanerRule>>,
        Vec<CcleanerRule>,
        Option<Vec<bool>>,
    )> {
        self.imported_rule_set.take()
    }

    pub(super) fn poll(&mut self, context: &egui::Context) {
        let result = self.receiver.as_ref().map(mpsc::Receiver::try_recv);
        match result {
            Some(Ok(message)) => {
                self.receiver = None;
                self.busy = false;
                match message {
                    WorkerMessage::Index(result) => {
                        self.loading_index = false;
                        match result {
                            Ok(items) => {
                                self.selected_filename = self
                                    .selected_filename
                                    .as_ref()
                                    .filter(|filename| {
                                        items.iter().any(|item| &item.filename == *filename)
                                    })
                                    .cloned()
                                    .or_else(|| items.first().map(|item| item.filename.clone()));
                                self.items = items;
                                self.index_loaded = true;
                                self.error = None;
                            }
                            Err(error) => self.error = Some(error),
                        }
                    }
                    WorkerMessage::CacheList(result) => {
                        self.cache_loading = false;
                        match result {
                            Ok(packs) => {
                                self.cache_selected_filename = self
                                    .cache_selected_filename
                                    .as_ref()
                                    .filter(|filename| {
                                        packs.iter().any(|pack| &pack.filename == *filename)
                                    })
                                    .cloned()
                                    .or_else(|| packs.first().map(|pack| pack.filename.clone()));
                                self.cached_packs = packs;
                                self.cache_error = None;
                            }
                            Err(error) => self.cache_error = Some(error),
                        }
                    }
                    WorkerMessage::Import(result) => {
                        self.importing = false;
                        match result {
                            Ok(outcome) => self.apply_import_result(outcome),
                            Err(error) => self.error = Some(error),
                        }
                    }
                    WorkerMessage::Delete(result) => match result {
                        Ok(filename) => {
                            self.cache_notice = Some(render_template(
                                text(self.language(), "rule_store_cache_deleted"),
                                &[("filename", filename.as_str())],
                            ));
                            self.refresh_cache();
                        }
                        Err(error) => self.cache_error = Some(error),
                    },
                    WorkerMessage::Clear(result) => match result {
                        Ok(count) => {
                            self.confirm_clear = false;
                            self.cache_notice = Some(render_template(
                                text(self.language(), "rule_store_cache_cleared"),
                                &[("count", &count.to_string())],
                            ));
                            self.refresh_cache();
                        }
                        Err(error) => self.cache_error = Some(error),
                    },
                    WorkerMessage::OpenCache(result) => match result {
                        Ok(()) => {
                            self.cache_error = None;
                            self.cache_notice =
                                Some(text(self.language(), "rule_store_cache_opened").to_owned());
                        }
                        Err(error) => self.cache_error = Some(error),
                    },
                }
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.receiver = None;
                self.busy = false;
                self.loading_index = false;
                self.importing = false;
                self.cache_loading = false;
                self.error = Some(text(self.language(), "rule_store_error_worker").to_owned());
            }
            Some(Err(mpsc::TryRecvError::Empty)) => {
                context.request_repaint_after(Duration::from_millis(120));
            }
            None => {}
        }
        if self.busy {
            context.request_repaint_after(Duration::from_millis(120));
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        host_busy: bool,
    ) {
        self.language = language;
        self.poll(ui.ctx());
        material_card(ui, theme, |ui| {
            ui.heading(text(language, "rule_store_title"));
            ui.label(text(language, "rule_store_description"));
            ui.add_space(8.0);

            if let Some(error) = &self.error {
                ui.colored_label(app_material::error(), error);
            }
            if let Some(notice) = &self.notice {
                ui.colored_label(app_material::success(), notice);
            }

            let controls_enabled = !host_busy && !self.busy;
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        controls_enabled,
                        egui::Button::new(text(language, "rule_store_refresh")),
                    )
                    .clicked()
                {
                    self.start_index_load(true);
                }
                if ui
                    .add_enabled(
                        controls_enabled,
                        egui::Button::new(text(language, "rule_store_manage_cache")),
                    )
                    .clicked()
                {
                    self.cache_dialog_open = true;
                    self.refresh_cache();
                }
                if ui
                    .add_enabled(
                        self.busy && (self.loading_index || self.importing),
                        egui::Button::new(text(language, "rule_store_stop")),
                    )
                    .clicked()
                {
                    self.cancellation.cancel();
                    self.notice = Some(text(language, "rule_store_stop_requested").to_owned());
                }
            });
            ui.add_space(8.0);

            let mut import_filename = None;
            ui.columns(2, |columns| {
                material_card(&mut columns[0], theme, |ui| {
                    ui.strong(text(language, "rule_store_available"));
                    ui.separator();
                    if self.loading_index && self.items.is_empty() {
                        crate::loading(ui, text(language, "rule_store_loading"));
                    } else if self.items.is_empty() {
                        ui.label(if self.error.is_some() {
                            text(language, "rule_store_empty_error")
                        } else {
                            text(language, "rule_store_empty")
                        });
                    }
                    let mut selected_filename = None;
                    egui::ScrollArea::vertical()
                        .id_salt("ccleaner_rule_store_items")
                        .max_height(430.0)
                        .show(ui, |ui| {
                            for item in &self.items {
                                let selected = self.selected_filename.as_deref()
                                    == Some(item.filename.as_str());
                                let response = ui.selectable_label(selected, &item.title);
                                ui.small(format!("{} · {}", item.source, item.summary));
                                if response.clicked() {
                                    selected_filename = Some(item.filename.clone());
                                }
                                if response.double_clicked() && controls_enabled {
                                    import_filename = Some(item.filename.clone());
                                }
                                ui.separator();
                            }
                        });
                    if let Some(filename) = selected_filename {
                        self.selected_filename = Some(filename);
                    }
                });

                material_card(&mut columns[1], theme, |ui| {
                    ui.strong(text(language, "rule_store_details"));
                    ui.separator();
                    if self.loading_index && self.selected_item().is_none() {
                        crate::loading(ui, text(language, "rule_store_loading_details"));
                    } else if let Some(item) = self.selected_item().cloned() {
                        ui.heading(&item.title);
                        ui.small(render_template(
                            text(language, "rule_store_metadata"),
                            &[("source", &item.source), ("filename", &item.filename)],
                        ));
                        ui.add_space(8.0);
                        if !item.summary.is_empty() {
                            ui.label(&item.summary);
                            ui.add_space(6.0);
                        }
                        egui::ScrollArea::vertical()
                            .id_salt("ccleaner_rule_store_details")
                            .max_height(260.0)
                            .show(ui, |ui| {
                                ui.label(&item.detail);
                            });
                        ui.add_space(10.0);
                        if self.importing {
                            crate::loading(ui, text(language, "rule_store_importing"));
                        }
                        if ui
                            .add_enabled(
                                controls_enabled,
                                egui::Button::new(text(language, "rule_store_download_import")),
                            )
                            .clicked()
                        {
                            self.start_import(item);
                        }
                    } else if self.loading_index {
                        crate::loading(ui, text(language, "rule_store_loading_details"));
                    } else {
                        ui.label(text(language, "rule_store_select_prompt"));
                    }
                });
            });
            if let Some(filename) = import_filename {
                self.selected_filename = Some(filename.clone());
                if let Some(item) = self
                    .items
                    .iter()
                    .find(|item| item.filename == filename)
                    .cloned()
                {
                    self.start_import(item);
                }
            }
        });

        self.show_cache_dialog(ui.ctx(), theme, language, host_busy);
    }

    fn language(&self) -> Language {
        self.language
    }

    fn selected_item(&self) -> Option<&CcleanerRuleStoreItem> {
        self.items
            .iter()
            .find(|item| self.selected_filename.as_deref() == Some(item.filename.as_str()))
    }

    fn start_index_load(&mut self, notify: bool) {
        if self.busy {
            return;
        }
        self.cancellation = CancellationToken::default();
        self.loading_index = true;
        self.busy = true;
        self.error = None;
        if notify {
            self.notice = None;
        }
        let provider = Arc::clone(&self.provider);
        let cancellation = self.cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        thread::spawn(move || {
            let result = provider
                .load_index(&cancellation)
                .map_err(|error| error.to_string());
            let _ = sender.send(WorkerMessage::Index(result));
        });
    }

    fn start_import(&mut self, item: CcleanerRuleStoreItem) {
        if self.busy {
            return;
        }
        self.cancellation = CancellationToken::default();
        self.importing = true;
        self.busy = true;
        self.error = None;
        self.notice = None;
        let provider = Arc::clone(&self.provider);
        let cancellation = self.cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        thread::spawn(move || {
            let result = provider
                .download_and_import_rule_pack(&item, &cancellation)
                .map_err(|error| error.to_string());
            let _ = sender.send(WorkerMessage::Import(result));
        });
    }

    fn apply_import_result(&mut self, outcome: RulePackImportOutcome) {
        self.imported_rule_set = Some((
            outcome.builtin_rules,
            outcome.custom_rules,
            outcome.rule_type_order,
        ));
        let (added, skipped) = (
            outcome.added_rules.to_string(),
            outcome.skipped_duplicates.to_string(),
        );
        let mut message = if outcome.added_rules == 0 && !outcome.state_applied {
            render_template(
                text(self.language(), "rule_store_import_no_changes"),
                &[("skipped", &skipped)],
            )
        } else {
            let mut message = render_template(
                text(self.language(), "rule_store_import_complete"),
                &[("added", &added), ("skipped", &skipped)],
            );
            if outcome.state_applied {
                message.push(' ');
                message.push_str(text(self.language(), "rule_store_state_restored"));
            }
            message
        };
        if outcome.used_cached_fallback {
            message.push(' ');
            message.push_str(text(self.language(), "rule_store_cached_fallback"));
        }
        self.notice = Some(message);
        self.error = None;
        if let Some(warning) = outcome.warning {
            self.error = Some(render_template(
                text(self.language(), "rule_store_state_warning"),
                &[("detail", &warning)],
            ));
        }
    }

    fn refresh_cache(&mut self) {
        if self.busy {
            return;
        }
        self.cache_loading = true;
        self.cache_error = None;
        self.cache_notice = None;
        self.busy = true;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        thread::spawn(move || {
            let result = provider
                .list_cached_rule_packs()
                .map_err(|error| error.to_string());
            let _ = sender.send(WorkerMessage::CacheList(result));
        });
    }

    fn start_delete(&mut self, filename: String) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.cache_error = None;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        thread::spawn(move || {
            let result = provider
                .delete_cached_rule_pack(&filename)
                .map(|()| filename)
                .map_err(|error| error.to_string());
            let _ = sender.send(WorkerMessage::Delete(result));
        });
    }

    fn start_clear(&mut self) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.cache_error = None;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        thread::spawn(move || {
            let result = provider
                .clear_cached_rule_packs()
                .map_err(|error| error.to_string());
            let _ = sender.send(WorkerMessage::Clear(result));
        });
    }

    fn start_open_cache(&mut self) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.cache_error = None;
        let provider = Arc::clone(&self.provider);
        let (sender, receiver) = mpsc::channel();
        self.receiver = Some(receiver);
        thread::spawn(move || {
            let result = provider
                .open_cache_directory()
                .map_err(|error| error.to_string());
            let _ = sender.send(WorkerMessage::OpenCache(result));
        });
    }

    fn show_cache_dialog(
        &mut self,
        context: &egui::Context,
        theme: ThemeMode,
        language: Language,
        host_busy: bool,
    ) {
        if !self.cache_dialog_open {
            return;
        }
        let mut open = self.cache_dialog_open;
        egui::Window::new(text(language, "rule_store_cache_title"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(540.0)
            .show(context, |ui| {
                ui.label(text(language, "rule_store_cache_description"));
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !host_busy && !self.busy,
                            egui::Button::new(text(language, "rule_store_cache_open")),
                        )
                        .clicked()
                    {
                        self.start_open_cache();
                    }
                    if ui
                        .add_enabled(
                            !host_busy && !self.busy,
                            egui::Button::new(text(language, "rule_store_cache_refresh")),
                        )
                        .clicked()
                    {
                        self.refresh_cache();
                    }
                    if ui
                        .add_enabled(
                            !host_busy && !self.busy && !self.cached_packs.is_empty(),
                            egui::Button::new(text(language, "rule_store_cache_clear")),
                        )
                        .clicked()
                    {
                        self.confirm_clear = true;
                        self.confirm_delete = None;
                    }
                });
                if let Some(error) = &self.cache_error {
                    ui.colored_label(app_material::error(), error);
                }
                if let Some(notice) = &self.cache_notice {
                    ui.colored_label(app_material::success(), notice);
                }
                if self.cache_loading {
                    crate::loading(ui, text(language, "rule_store_cache_loading"));
                } else if self.cached_packs.is_empty() {
                    ui.label(text(language, "rule_store_cache_empty"));
                }
                let mut selected_filename = None;
                egui::ScrollArea::vertical()
                    .id_salt("ccleaner_rule_store_cache")
                    .max_height(300.0)
                    .show(ui, |ui| {
                        for pack in &self.cached_packs {
                            ui.horizontal(|ui| {
                                let selected = self.cache_selected_filename.as_deref()
                                    == Some(pack.filename.as_str());
                                if ui.selectable_label(selected, &pack.filename).clicked() {
                                    selected_filename = Some(pack.filename.clone());
                                    self.confirm_delete = None;
                                }
                                ui.small(format_size(pack.size_bytes));
                                if ui
                                    .add_enabled(
                                        !host_busy && !self.busy,
                                        egui::Button::new(text(
                                            language,
                                            "rule_store_cache_delete",
                                        )),
                                    )
                                    .clicked()
                                {
                                    self.confirm_delete = Some(pack.filename.clone());
                                    self.confirm_clear = false;
                                }
                            });
                        }
                    });
                if let Some(filename) = selected_filename {
                    self.cache_selected_filename = Some(filename);
                }
                if let Some(filename) = self.confirm_delete.clone() {
                    material_card(ui, theme, |ui| {
                        ui.label(render_template(
                            text(language, "rule_store_cache_confirm_delete"),
                            &[("filename", &filename)],
                        ));
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    !host_busy && !self.busy,
                                    egui::Button::new(text(language, "rule_store_confirm")),
                                )
                                .clicked()
                            {
                                self.confirm_delete = None;
                                self.start_delete(filename.clone());
                            }
                            if ui.button(text(language, "rule_store_cancel")).clicked() {
                                self.confirm_delete = None;
                            }
                        });
                    });
                }
                if self.confirm_clear {
                    material_card(ui, theme, |ui| {
                        ui.label(text(language, "rule_store_cache_confirm_clear"));
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    !host_busy && !self.busy,
                                    egui::Button::new(text(language, "rule_store_confirm")),
                                )
                                .clicked()
                            {
                                self.confirm_clear = false;
                                self.start_clear();
                            }
                            if ui.button(text(language, "rule_store_cancel")).clicked() {
                                self.confirm_clear = false;
                            }
                        });
                    });
                }
            });
        self.cache_dialog_open = open;
    }
}

fn text(language: Language, key: &str) -> &'static str {
    crate::language::text(language, key)
}

fn render_template(template: &str, values: &[(&str, &str)]) -> String {
    values
        .iter()
        .fold(template.to_owned(), |text, (key, value)| {
            text.replace(&format!("{{{key}}}"), value)
        })
}

fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}
