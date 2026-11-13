use crate::application_collections::{self, ApplicationCollection};
use crate::applications::InstalledApp;
use crate::material_card;
use app_material::ThemeMode;
use eframe::egui;
use std::collections::BTreeSet;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

enum CollectionAction {
    Add(String),
    Remove(String),
    Delete(String),
}

pub(super) struct ApplicationCollectionsPanel {
    attempted: bool,
    loaded: bool,
    collections: Vec<ApplicationCollection>,
    selected_collection_id: Option<String>,
    receiver: Option<Receiver<Result<application_collections::LoadReport, String>>>,
    error: Option<String>,
    read_only: bool,
    notice: Option<String>,
    create_dialog: bool,
    new_collection_name: String,
    pending_application_keys: BTreeSet<String>,
    create_error: Option<String>,
    history_events: Vec<(String, String, String)>,
}

impl ApplicationCollectionsPanel {
    pub(super) fn poll(&mut self, context: &egui::Context) {
        let received = self.receiver.as_ref().map(Receiver::try_recv);
        match received {
            Some(Ok(Ok(report))) => {
                self.collections = report.collections;
                self.selected_collection_id = report.selected_collection_id;
                self.notice = report.migration_notice;
                self.loaded = true;
                self.error = None;
                self.receiver = None;
                self.ensure_selected_collection_exists();
            }
            Some(Ok(Err(error))) => {
                self.error = Some(error);
                self.read_only = true;
                self.loaded = true;
                self.receiver = None;
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.error =
                    Some("Application collection loading stopped unexpectedly.".to_owned());
                self.read_only = true;
                self.loaded = true;
                self.receiver = None;
            }
            Some(Err(mpsc::TryRecvError::Empty)) => {
                context.request_repaint_after(Duration::from_millis(120));
            }
            None => {}
        }
    }

    pub(super) fn take_history_event(&mut self) -> Option<(String, String, String)> {
        if self.history_events.is_empty() {
            None
        } else {
            Some(self.history_events.remove(0))
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: crate::language::Language,
    ) {
        if !self.attempted {
            self.load();
        }
        material_card(ui, theme, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading(crate::language::text(language, "app_collections_title"));
                if ui
                    .add_enabled(
                        self.loaded && !self.read_only,
                        egui::Button::new(crate::language::text(language, "app_collections_new")),
                    )
                    .clicked()
                {
                    self.open_create_dialog(None);
                }
                if self.receiver.is_some() {
                    crate::loading(
                        ui,
                        crate::language::text(language, "app_collections_loading"),
                    );
                }
            });
            if let Some(error) = &self.error {
                ui.colored_label(
                    app_material::error(),
                    localized_collection_message(language, error),
                );
            }
            if let Some(notice) = &self.notice {
                ui.colored_label(
                    app_material::success(),
                    localized_collection_message(language, notice),
                );
            }
            ui.small(crate::language::text(
                language,
                "app_collections_description",
            ));
            if self.loaded && !self.read_only {
                let mut selected_id = None;
                let mut action = None;
                ui.horizontal_wrapped(|ui| {
                    let selected_all = self.selected_collection_id.is_none();
                    if ui
                        .selectable_label(
                            selected_all,
                            crate::language::text(language, "app_collections_all"),
                        )
                        .clicked()
                    {
                        selected_id = Some(None);
                    }
                    for collection in &self.collections {
                        let response = ui.selectable_label(
                            self.selected_collection_id.as_deref() == Some(&collection.id),
                            &collection.name,
                        );
                        if response.clicked() {
                            selected_id = Some(Some(collection.id.clone()));
                        }
                        response.context_menu(|ui| {
                            if ui
                                .button(crate::language::text(language, "app_collections_delete"))
                                .clicked()
                            {
                                action = Some(CollectionAction::Delete(collection.id.clone()));
                                ui.close();
                            }
                        });
                    }
                });
                if let Some(selected_id) = selected_id {
                    self.select_collection(selected_id);
                }
                if let Some(action) = action {
                    self.apply_action(action, "");
                }
            }
        });
        self.show_create_dialog(ui.ctx(), language);
    }

    pub(super) fn app_is_visible(&self, application: &InstalledApp) -> bool {
        let Some(collection_id) = &self.selected_collection_id else {
            return true;
        };
        let Some(collection) = self
            .collections
            .iter()
            .find(|item| &item.id == collection_id)
        else {
            return true;
        };
        application
            .collection_key()
            .is_some_and(|key| collection.application_keys.contains(key))
    }

    pub(super) fn show_application_menu(
        &mut self,
        ui: &mut egui::Ui,
        application: &InstalledApp,
        language: crate::language::Language,
    ) {
        if !self.loaded || self.read_only {
            ui.add_enabled(
                false,
                egui::Button::new(crate::language::text(language, "app_collections_button")),
            );
            return;
        }
        let Some(key) = application.collection_key().map(str::to_owned) else {
            ui.add_enabled(
                false,
                egui::Button::new(crate::language::text(language, "app_collections_button")),
            );
            return;
        };
        let mut action = None;
        ui.menu_button(
            crate::language::text(language, "app_collections_button"),
            |ui| {
                if self.collections.is_empty() {
                    ui.label(crate::language::text(language, "app_collections_empty"));
                } else {
                    for collection in &self.collections {
                        let contains = collection.application_keys.contains(&key);
                        if ui
                            .button(if contains {
                                format!(
                                    "{} {}",
                                    crate::language::text(language, "app_collections_remove_from"),
                                    collection.name
                                )
                            } else {
                                format!(
                                    "{} {}",
                                    crate::language::text(language, "app_collections_add_to"),
                                    collection.name
                                )
                            })
                            .clicked()
                        {
                            action = Some(if contains {
                                CollectionAction::Remove(collection.id.clone())
                            } else {
                                CollectionAction::Add(collection.id.clone())
                            });
                            ui.close();
                        }
                    }
                    ui.separator();
                }
                if ui
                    .button(crate::language::text(
                        language,
                        "app_collections_create_for_app",
                    ))
                    .clicked()
                {
                    self.open_create_dialog(Some(key.clone()));
                    ui.close();
                }
            },
        );
        if let Some(action) = action {
            self.apply_action(action, &key);
        }
    }

    fn load(&mut self) {
        if self.attempted {
            return;
        }
        self.attempted = true;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(application_collections::load());
        });
        self.receiver = Some(receiver);
    }

    fn open_create_dialog(&mut self, application_key: Option<String>) {
        self.pending_application_keys.clear();
        if let Some(key) = application_key {
            self.pending_application_keys.insert(key);
        }
        self.new_collection_name.clear();
        self.create_error = None;
        self.create_dialog = true;
    }

    fn show_create_dialog(&mut self, context: &egui::Context, language: crate::language::Language) {
        if !self.create_dialog {
            return;
        }
        let mut create = false;
        let mut cancel = false;
        egui::Window::new(crate::language::text(
            language,
            "app_collections_dialog_title",
        ))
        .id(egui::Id::new("application_collection_create"))
        .collapsible(false)
        .resizable(false)
        .show(context, |ui| {
            ui.label(crate::language::text(
                language,
                "app_collections_choose_name",
            ));
            ui.add(
                egui::TextEdit::singleline(&mut self.new_collection_name)
                    .hint_text(crate::language::text(language, "app_collections_name_hint")),
            );
            if let Some(error) = &self.create_error {
                ui.colored_label(
                    app_material::error(),
                    localized_collection_message(language, error),
                );
            }
            ui.horizontal(|ui| {
                if ui
                    .button(crate::language::text(language, "app_collections_create"))
                    .clicked()
                {
                    create = true;
                }
                if ui
                    .button(crate::language::text(language, "app_collections_cancel"))
                    .clicked()
                {
                    cancel = true;
                }
            });
        });
        if cancel {
            self.create_dialog = false;
            self.pending_application_keys.clear();
            self.new_collection_name.clear();
        }
        if create {
            self.create_collection();
        }
    }

    fn create_collection(&mut self) {
        let name = self.new_collection_name.trim().to_owned();
        if name.is_empty() || name.len() > 256 || name.chars().any(char::is_control) {
            self.create_error = Some("Enter a collection name of at most 256 bytes.".to_owned());
            return;
        }
        if self
            .collections
            .iter()
            .any(|collection| collection.name.to_lowercase() == name.to_lowercase())
        {
            self.create_error = Some("A collection with this name already exists.".to_owned());
            return;
        }
        let id = match new_collection_id() {
            Ok(id) => id,
            Err(error) => {
                self.create_error = Some(error);
                return;
            }
        };
        let collection = ApplicationCollection {
            id,
            name,
            application_keys: std::mem::take(&mut self.pending_application_keys),
        };
        let mut updated = self.collections.clone();
        updated.push(collection.clone());
        if let Err(error) = application_collections::save(&updated) {
            self.pending_application_keys = collection.application_keys;
            self.create_error = Some(error);
            return;
        }
        self.collections = updated;
        self.selected_collection_id = Some(collection.id.clone());
        self.notice = Some(format!("Created collection {}.", collection.name));
        self.history_events.push((
            "Create application collection".to_owned(),
            collection.name.clone(),
            format!(
                "Created a collection with {} application(s).",
                collection.application_keys.len()
            ),
        ));
        self.create_dialog = false;
        self.new_collection_name.clear();
        self.create_error = None;
        self.error = None;
        if let Err(error) = application_collections::save_selected_collection_id(
            self.selected_collection_id.as_deref(),
        ) {
            self.error = Some(error);
        }
    }

    fn apply_action(&mut self, action: CollectionAction, application_key: &str) {
        let mut updated = self.collections.clone();
        let mut delete_selected = false;
        let (action_name, collection_id) = match action {
            CollectionAction::Add(id) => {
                let Some(collection) = updated.iter_mut().find(|item| item.id == id) else {
                    return;
                };
                if !collection
                    .application_keys
                    .insert(application_key.to_owned())
                {
                    return;
                }
                ("Add application to collection", id)
            }
            CollectionAction::Remove(id) => {
                let Some(collection) = updated.iter_mut().find(|item| item.id == id) else {
                    return;
                };
                if !collection.application_keys.remove(application_key) {
                    return;
                }
                ("Remove application from collection", id)
            }
            CollectionAction::Delete(id) => {
                let Some(index) = updated.iter().position(|item| item.id == id) else {
                    return;
                };
                updated.remove(index);
                delete_selected = self.selected_collection_id.as_deref() == Some(&id);
                ("Delete application collection", id)
            }
        };
        let collection_name = self
            .collections
            .iter()
            .find(|item| item.id == collection_id)
            .map(|item| item.name.clone())
            .unwrap_or_else(|| collection_id.clone());
        match application_collections::save(&updated) {
            Ok(()) => {
                self.collections = updated;
                self.notice = Some(format!("Updated collection {collection_name}."));
                self.history_events.push((
                    action_name.to_owned(),
                    collection_name,
                    if application_key.is_empty() {
                        "Removed the local application collection.".to_owned()
                    } else {
                        format!("Updated application membership for {application_key}.")
                    },
                ));
                self.error = None;
                if delete_selected {
                    self.selected_collection_id = None;
                    if let Err(error) = application_collections::save_selected_collection_id(None) {
                        self.error = Some(error);
                    }
                }
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn ensure_selected_collection_exists(&mut self) {
        if self
            .selected_collection_id
            .as_ref()
            .is_some_and(|id| !self.collections.iter().any(|item| &item.id == id))
        {
            self.selected_collection_id = None;
        }
    }

    fn select_collection(&mut self, id: Option<String>) {
        self.selected_collection_id = id.clone();
        match application_collections::save_selected_collection_id(id.as_deref()) {
            Ok(()) => self.error = None,
            Err(error) => self.error = Some(error),
        }
    }
}

fn localized_collection_message(language: crate::language::Language, message: &str) -> String {
    for (prefix, key) in [
        ("Created collection ", "app_collections_created"),
        ("Updated collection ", "app_collections_updated"),
    ] {
        if let Some(name) = message
            .strip_prefix(prefix)
            .and_then(|text| text.strip_suffix('.'))
        {
            return format!("{} {name}.", crate::language::text(language, key));
        }
    }

    match message {
        "Application collection loading stopped unexpectedly." => {
            crate::language::text(language, "app_collections_load_stopped").to_owned()
        }
        "Enter a collection name of at most 256 bytes." => {
            crate::language::text(language, "app_collections_invalid_name").to_owned()
        }
        "A collection with this name already exists." => {
            crate::language::text(language, "app_collections_duplicate_name").to_owned()
        }
        _ => message.to_owned(),
    }
}

impl Default for ApplicationCollectionsPanel {
    fn default() -> Self {
        Self {
            attempted: false,
            loaded: false,
            collections: Vec::new(),
            selected_collection_id: None,
            receiver: None,
            error: None,
            read_only: false,
            notice: None,
            create_dialog: false,
            new_collection_name: String::new(),
            pending_application_keys: BTreeSet::new(),
            create_error: None,
            history_events: Vec::new(),
        }
    }
}

fn new_collection_id() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|error| format!("Could not create a unique collection ID: {error}"))?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = bytes
        .iter()
        .map(|value| format!("{value:02x}"))
        .collect::<String>();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}
