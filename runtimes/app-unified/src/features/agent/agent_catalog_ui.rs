use crate::language::{self, Language};
use app_agent::ai::Model;
use app_material::ThemeMode;
use eframe::egui::{self, RichText};
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum AgentView {
    #[default]
    Catalog,
    Chat,
    Remote,
    Settings,
}

#[derive(Default)]
pub(crate) struct AgentCatalogPanel {
    models: Vec<Model>,
    query: String,
    pending: Option<Receiver<Result<Vec<Model>, ()>>>,
    loaded: bool,
    error: bool,
    view: AgentView,
    chat: super::agent_chat_ui::AgentChatPanel,
    remote: super::agent_remote_ui::AgentRemotePanel,
    settings: super::agent_settings_ui::AgentSettingsPanel,
}

impl AgentCatalogPanel {
    pub(crate) fn take_session_errors(&mut self) -> Vec<(&'static str, String)> {
        let mut errors = self.settings.take_session_errors();
        errors.extend(self.chat.take_session_errors());
        errors
    }

    pub(crate) fn clear_secret(&mut self, context: &egui::Context) {
        self.settings.clear_secret(context);
        if self.view == AgentView::Remote {
            self.remote.disconnect(context);
        }
        self.remote.poll(context);
    }

    pub(crate) fn cancel_auto_send_when_hidden(&mut self) {
        self.chat.cancel_auto_send_when_hidden();
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        theme: ThemeMode,
        language: Language,
        preferences: &mut crate::user_preferences::UserPreferences,
    ) {
        self.remote.poll(ui.ctx());
        self.poll();
        if !self.loaded && self.pending.is_none() {
            self.load();
        }

        ui.heading(language::text(language, "agent_page_title"));
        let previous_view = self.view;
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut self.view,
                AgentView::Catalog,
                language::text(language, "agent_view_catalog"),
            );
            ui.selectable_value(
                &mut self.view,
                AgentView::Chat,
                language::text(language, "agent_view_chat"),
            );
            ui.selectable_value(
                &mut self.view,
                AgentView::Remote,
                language::text(language, "agent_view_remote"),
            );
            ui.selectable_value(
                &mut self.view,
                AgentView::Settings,
                language::text(language, "agent_view_settings"),
            );
        });
        if previous_view != self.view {
            self.settings.clear_secret(ui.ctx());
            if previous_view == AgentView::Remote {
                self.remote.disconnect(ui.ctx());
            }
            if self.view != AgentView::Remote {
                self.remote.clear_secret(ui.ctx());
            }
        }
        if self.view != AgentView::Chat {
            self.chat.cancel_auto_send_when_hidden();
        }

        if self.view == AgentView::Settings {
            self.settings
                .show(ui, theme, language, &self.models, preferences);
            if self.settings.take_settings_changed() {
                self.load();
                self.chat.mark_settings_changed();
            }
            return;
        }
        if self.view == AgentView::Chat {
            self.chat.show(ui, theme, language, preferences);
            if self.chat.take_settings_view_requested() {
                if let Some(provider_id) = self.chat.take_settings_provider_target() {
                    self.settings.request_provider_removal(provider_id);
                }
                if let Some(provider_id) = self.chat.take_settings_credential_provider_target() {
                    self.settings.request_credential_provider(provider_id);
                }
                if let Some(provider_id) = self.chat.take_settings_credential_removal_target() {
                    self.settings.request_credential_removal(provider_id);
                }
                self.view = AgentView::Settings;
                ui.ctx().request_repaint();
            }
            return;
        }
        if self.view == AgentView::Remote {
            self.remote.show(ui, theme, language);
            return;
        }

        ui.label(language::text(language, "agent_catalog_description"));
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.label(language::text(language, "agent_catalog_search"));
            ui.text_edit_singleline(&mut self.query);
            if ui
                .button(language::text(language, "agent_catalog_refresh"))
                .clicked()
            {
                self.load();
            }
        });

        if self.pending.is_some() {
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(language::text(language, "agent_catalog_loading"));
            });
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }

        if self.error {
            ui.add_space(12.0);
            ui.colored_label(
                app_material::warning(),
                language::text(language, "agent_catalog_error"),
            );
            return;
        }

        let query = self.query.trim().to_lowercase();
        let visible: Vec<_> = self
            .models
            .iter()
            .filter(|model| {
                query.is_empty()
                    || model.id.to_lowercase().contains(&query)
                    || model.name.to_lowercase().contains(&query)
                    || format!("{:?}", model.provider)
                        .to_lowercase()
                        .contains(&query)
                    || format!("{:?}", model.api).to_lowercase().contains(&query)
            })
            .collect();

        ui.add_space(8.0);
        ui.label(format!(
            "{}: {} / {}",
            language::text(language, "agent_catalog_count"),
            visible.len(),
            self.models.len()
        ));
        if visible.is_empty() {
            ui.add_space(12.0);
            ui.label(language::text(language, "agent_catalog_empty"));
            return;
        }

        egui::ScrollArea::vertical()
            .id_salt("agent_model_catalog")
            .show(ui, |ui| {
                for model in visible {
                    super::material_card(ui, theme, |ui| show_model(ui, model, language));
                    ui.add_space(8.0);
                }
            });
    }

    fn load(&mut self) {
        let (sender, receiver) = mpsc::channel();
        self.pending = Some(receiver);
        self.error = false;
        let _ = std::thread::Builder::new()
            .name("pi-rust-model-catalog".to_owned())
            .spawn(move || {
                let result = app_agent::catalog_all().map_err(|_| ());
                let _ = sender.send(result);
            });
    }

    fn poll(&mut self) {
        let result = match self.pending.as_ref().map(Receiver::try_recv) {
            Some(Ok(result)) => Some(result),
            Some(Err(TryRecvError::Empty)) | None => None,
            Some(Err(TryRecvError::Disconnected)) => Some(Err(())),
        };
        if let Some(result) = result {
            self.pending = None;
            self.loaded = true;
            match result {
                Ok(models) => self.models = models,
                Err(()) => self.error = true,
            }
        }
    }
}

fn show_model(ui: &mut egui::Ui, model: &Model, language: Language) {
    ui.horizontal_wrapped(|ui| {
        ui.strong(RichText::new(&model.name));
        ui.weak(&model.provider);
    });
    ui.monospace(&model.id);
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(format!(
            "{}: {:?}",
            language::text(language, "agent_catalog_api"),
            model.api
        ));
        ui.label(format!(
            "{}: {} / {}",
            language::text(language, "agent_catalog_context"),
            model.context_window,
            model.max_tokens
        ));
        ui.label(format!(
            "{}: {}",
            language::text(language, "agent_catalog_reasoning"),
            language::text(
                language,
                if model.reasoning {
                    "agent_catalog_supported"
                } else {
                    "agent_catalog_unsupported"
                }
            )
        ));
        ui.label(format!(
            "{}: {:?}",
            language::text(language, "agent_catalog_input"),
            model.input
        ));
    });
}
