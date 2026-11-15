use crate::language::{self, Language};
use app_agent::ai::Model;
use app_material::ThemeMode;
use eframe::egui;
use std::collections::BTreeSet;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use zeroize::{Zeroize, Zeroizing};

const API_KEY_FIELD_ID: &str = "agent_api_key";

#[derive(Clone, Copy)]
enum Action {
    SaveDefault,
    SaveCredential,
    RemoveCredential,
}

#[derive(Default)]
pub(crate) struct AgentSettingsPanel {
    loaded: bool,
    loading: Option<Receiver<Result<LoadedSettings, ()>>>,
    selected_model: Option<(String, String)>,
    providers_with_credentials: BTreeSet<String>,
    selected_provider: String,
    api_key: String,
    action: Option<Receiver<Result<Action, ()>>>,
    notice: Option<Result<Action, ()>>,
}

struct LoadedSettings {
    default_model: Option<(String, String)>,
    providers_with_credentials: BTreeSet<String>,
}

impl AgentSettingsPanel {
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        models: &[Model],
    ) {
        self.poll();
        if !self.loaded && self.loading.is_none() {
            self.load();
        }
        if let Some(receiver) = self.loading.as_ref() {
            match receiver.try_recv() {
                Ok(Ok(settings)) => {
                    self.selected_model = settings.default_model;
                    self.providers_with_credentials = settings.providers_with_credentials;
                    self.loading = None;
                    self.loaded = true;
                }
                Ok(Err(())) | Err(TryRecvError::Disconnected) => {
                    self.loading = None;
                    self.loaded = true;
                    self.notice = Some(Err(()));
                }
                Err(TryRecvError::Empty) => {}
            }
        }

        ui.heading(language::text(language, "agent_settings_title"));
        ui.label(language::text(language, "agent_settings_description"));
        if self.loading.is_some() {
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(language::text(language, "agent_catalog_loading"));
            });
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }

        ui.add_space(12.0);
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(language, "agent_settings_default_model"));
            let selected_label = self
                .selected_model
                .as_ref()
                .and_then(|(provider, id)| {
                    models
                        .iter()
                        .find(|model| &model.provider == provider && &model.id == id)
                        .map(|model| format!("{} · {}/{}", model.name, provider, id))
                })
                .or_else(|| {
                    self.selected_model
                        .as_ref()
                        .map(|(provider, id)| format!("{provider}/{id}"))
                })
                .unwrap_or_else(|| {
                    language::text(language, "agent_settings_no_default").to_owned()
                });
            egui::ComboBox::from_id_salt("agent_default_model")
                .selected_text(selected_label)
                .show_ui(ui, |ui| {
                    for model in models {
                        ui.selectable_value(
                            &mut self.selected_model,
                            Some((model.provider.clone(), model.id.clone())),
                            format!("{} · {}/{}", model.name, model.provider, model.id),
                        );
                    }
                });
            ui.add_space(8.0);
            if ui
                .add_enabled(
                    self.selected_model.is_some() && self.action.is_none(),
                    egui::Button::new(language::text(language, "agent_settings_save_default")),
                )
                .clicked()
            {
                if let Some((provider, model)) = self.selected_model.clone() {
                    self.save_default(provider, model);
                }
            }
        });

        ui.add_space(8.0);
        super::material_card(ui, theme, |ui| {
            ui.strong(language::text(language, "agent_settings_credentials"));
            ui.label(language::text(
                language,
                "agent_settings_credentials_description",
            ));
            let providers = provider_choices(models, &self.providers_with_credentials);
            if providers.is_empty() {
                ui.label(language::text(language, "agent_settings_no_providers"));
                return;
            }
            if !providers
                .iter()
                .any(|provider| provider == &self.selected_provider)
            {
                self.selected_provider = providers[0].clone();
            }
            let previous_provider = self.selected_provider.clone();
            egui::ComboBox::from_id_salt("agent_credential_provider")
                .selected_text(&self.selected_provider)
                .show_ui(ui, |ui| {
                    for provider in &providers {
                        ui.selectable_value(
                            &mut self.selected_provider,
                            provider.clone(),
                            provider,
                        );
                    }
                });
            if previous_provider != self.selected_provider {
                self.clear_secret(ui.ctx());
            }
            let has_credential = self
                .providers_with_credentials
                .contains(&self.selected_provider);
            ui.label(format!(
                "{}: {}",
                language::text(language, "agent_settings_credential_status"),
                language::text(
                    language,
                    if has_credential {
                        "agent_settings_configured"
                    } else {
                        "agent_settings_not_configured"
                    }
                )
            ));
            ui.add(
                egui::TextEdit::singleline(&mut self.api_key)
                    .id(egui::Id::new(API_KEY_FIELD_ID))
                    .password(true)
                    .desired_width(320.0)
                    .hint_text(language::text(language, "agent_settings_api_key_hint")),
            );
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !self.api_key.trim().is_empty() && self.action.is_none(),
                        egui::Button::new(language::text(language, "agent_settings_save_key")),
                    )
                    .clicked()
                {
                    let secret = std::mem::take(&mut self.api_key);
                    self.clear_secret(ui.ctx());
                    self.save_credential(self.selected_provider.clone(), secret);
                }
                if ui
                    .add_enabled(
                        has_credential && self.action.is_none(),
                        egui::Button::new(language::text(language, "agent_settings_remove_key")),
                    )
                    .clicked()
                {
                    self.remove_credential(self.selected_provider.clone());
                }
            });
        });

        if self.action.is_some() {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(language::text(language, "agent_settings_saving"));
            });
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        if let Some(notice) = self.notice {
            ui.add_space(8.0);
            match notice {
                Ok(action) => ui.label(language::text(
                    language,
                    match action {
                        Action::SaveDefault => "agent_settings_default_saved",
                        Action::SaveCredential => "agent_settings_key_saved",
                        Action::RemoveCredential => "agent_settings_key_removed",
                    },
                )),
                Err(()) => ui.colored_label(
                    app_material::warning(),
                    language::text(language, "agent_settings_error"),
                ),
            };
        }
    }

    fn load(&mut self) {
        let (sender, receiver) = mpsc::channel();
        self.loading = Some(receiver);
        let _ = std::thread::Builder::new()
            .name("pi-rust-agent-settings".to_owned())
            .spawn(move || {
                let settings = app_agent::cli::settings::load_settings().map_err(|_| ())?;
                let mut auth = app_agent::cli::config::read_auth().map_err(|_| ())?;
                let default_model = settings.default_provider.zip(settings.default_model);
                let providers_with_credentials = auth.keys().cloned().collect();
                for credential in auth.values_mut() {
                    zeroize_credential(credential);
                }
                let _ = sender.send(Ok(LoadedSettings {
                    default_model,
                    providers_with_credentials,
                }));
                Ok::<(), ()>(())
            });
    }

    fn save_default(&mut self, provider: String, model: String) {
        self.run_action(Action::SaveDefault, move || {
            let mut settings = app_agent::cli::settings::load_settings().map_err(|_| ())?;
            settings.default_provider = Some(provider);
            settings.default_model = Some(model);
            app_agent::cli::settings::save_settings(&settings).map_err(|_| ())?;
            Ok(())
        });
    }

    fn save_credential(&mut self, provider: String, secret: String) {
        self.notice = None;
        let (sender, receiver) = mpsc::channel();
        self.action = Some(receiver);
        let _ = std::thread::Builder::new()
            .name("pi-rust-save-credential".to_owned())
            .spawn(move || {
                let secret = Zeroizing::new(secret);
                let credential = app_agent::cli::config::Credential::ApiKey {
                    key: Some(secret.as_str().to_owned()),
                    env: None,
                };
                let result = app_agent::cli::config::upsert_credential(&provider, credential)
                    .map_err(|_| ());
                let _ = sender.send(result.map(|()| Action::SaveCredential));
            });
    }

    fn remove_credential(&mut self, provider: String) {
        self.run_action(Action::RemoveCredential, move || {
            app_agent::cli::config::delete_credential(&provider)
                .map(|_| ())
                .map_err(|_| ())
        });
    }

    fn run_action(
        &mut self,
        action: Action,
        operation: impl FnOnce() -> Result<(), ()> + Send + 'static,
    ) {
        self.notice = None;
        let (sender, receiver) = mpsc::channel();
        self.action = Some(receiver);
        let _ = std::thread::Builder::new()
            .name("pi-rust-agent-settings-action".to_owned())
            .spawn(move || {
                let result = operation().map(|()| action);
                let _ = sender.send(result);
            });
    }

    fn poll(&mut self) {
        let result = match self.action.as_ref().map(Receiver::try_recv) {
            Some(Ok(result)) => Some(result),
            Some(Err(TryRecvError::Empty)) | None => None,
            Some(Err(TryRecvError::Disconnected)) => Some(Err(())),
        };
        if let Some(result) = result {
            self.action = None;
            self.notice = Some(result);
            if result.is_ok() {
                self.loaded = false;
                self.load();
            }
        }
    }

    pub(crate) fn clear_secret(&mut self, context: &egui::Context) {
        self.api_key.zeroize();
        context.data_mut(|data| {
            data.remove::<egui::text_edit::TextEditState>(egui::Id::new(API_KEY_FIELD_ID))
        });
    }
}

impl Drop for AgentSettingsPanel {
    fn drop(&mut self) {
        self.api_key.zeroize();
    }
}

fn provider_choices(models: &[Model], configured: &BTreeSet<String>) -> Vec<String> {
    models
        .iter()
        .map(|model| model.provider.clone())
        .chain(configured.iter().cloned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn zeroize_credential(credential: &mut app_agent::cli::config::Credential) {
    match credential {
        app_agent::cli::config::Credential::ApiKey { key, env } => {
            if let Some(key) = key {
                key.zeroize();
            }
            if let Some(env) = env {
                for value in env.values_mut() {
                    value.zeroize();
                }
            }
        }
        app_agent::cli::config::Credential::Oauth {
            access, refresh, ..
        } => {
            access.zeroize();
            refresh.zeroize();
        }
    }
}
