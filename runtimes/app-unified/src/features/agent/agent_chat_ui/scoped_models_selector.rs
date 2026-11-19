use crate::language::{self, Language};
use app_agent::ai::Model;
use eframe::egui;

pub(super) enum ScopedModelsAction {
    Save(Vec<String>),
    Retry,
}

#[derive(Default)]
pub(super) struct ScopedModelsSelector {
    open: bool,
    load_failed: bool,
    save_failed: bool,
    models: Vec<Model>,
    original: Vec<String>,
    draft: Vec<String>,
}

impl ScopedModelsSelector {
    pub fn open(&mut self, models: &[Model]) {
        self.open = true;
        self.models = models.to_vec();
        self.load_settings();
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn save_failed(&mut self) {
        self.save_failed = true;
    }

    pub fn save_succeeded(&mut self) {
        self.open = false;
        self.save_failed = false;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn show(
        &mut self,
        context: &egui::Context,
        language: Language,
    ) -> Option<ScopedModelsAction> {
        if !self.open {
            return None;
        }

        let mut window_open = true;
        let mut action = None;
        egui::Window::new(language::text(language, "agent_chat_scoped_models_title"))
            .id(egui::Id::new("agent_chat_scoped_models_selector"))
            .collapsible(false)
            .resizable(true)
            .default_width(440.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .open(&mut window_open)
            .show(context, |ui| {
                ui.label(language::text(
                    language,
                    "agent_chat_scoped_models_description",
                ));

                if self.load_failed {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        language::text(language, "agent_chat_scoped_models_load_failed"),
                    );
                    if ui
                        .button(language::text(language, "agent_chat_scoped_models_retry"))
                        .clicked()
                    {
                        action = Some(ScopedModelsAction::Retry);
                    }
                } else {
                    if self.models.is_empty() {
                        ui.label(language::text(
                            language,
                            "agent_chat_scoped_models_unavailable",
                        ));
                    } else {
                        egui::ScrollArea::vertical()
                            .max_height(320.0)
                            .show(ui, |ui| {
                                for model in &self.models {
                                    let key = scoped_model_key(model);
                                    let mut selected = self
                                        .draft
                                        .iter()
                                        .any(|value| value.eq_ignore_ascii_case(&key));
                                    if ui
                                        .checkbox(
                                            &mut selected,
                                            format!(
                                                "{} · {}/{}",
                                                model.name, model.provider, model.id
                                            ),
                                        )
                                        .changed()
                                    {
                                        if selected {
                                            push_unique(&mut self.draft, key);
                                        } else {
                                            self.draft
                                                .retain(|value| !value.eq_ignore_ascii_case(&key));
                                        }
                                    }
                                }
                            });
                    }

                    if self.save_failed {
                        ui.colored_label(
                            ui.visuals().error_fg_color,
                            language::text(language, "agent_chat_scoped_models_save_failed"),
                        );
                    }
                    ui.horizontal(|ui| {
                        if ui
                            .button(language::text(language, "agent_chat_scoped_models_clear"))
                            .clicked()
                        {
                            self.draft.clear();
                        }
                        ui.add_enabled_ui(
                            !self.models.is_empty() || !self.original.is_empty(),
                            |ui| {
                                if ui
                                    .button(language::text(
                                        language,
                                        "agent_chat_scoped_models_apply",
                                    ))
                                    .clicked()
                                {
                                    action = Some(ScopedModelsAction::Save(self.draft.clone()));
                                }
                            },
                        );
                        if ui
                            .button(language::text(language, "agent_chat_scoped_models_cancel"))
                            .clicked()
                        {
                            self.open = false;
                        }
                    });
                }
            });

        if !window_open {
            self.open = false;
        }
        action
    }

    pub fn retry_load(&mut self) {
        self.load_settings();
    }

    fn load_settings(&mut self) {
        let Ok(settings) = app_agent::cli::settings::load_settings() else {
            self.load_failed = true;
            self.save_failed = false;
            return;
        };
        self.original = normalize_scope(settings.scoped_models.unwrap_or_default(), &self.models);
        self.draft.clone_from(&self.original);
        self.load_failed = false;
        self.save_failed = false;
    }
}

pub(super) fn scoped_model_key(model: &Model) -> String {
    format!("{}/{}", model.provider, model.id)
}

fn normalize_scope(scope: Vec<String>, models: &[Model]) -> Vec<String> {
    let mut normalized = Vec::new();
    for value in scope {
        let matching = models.iter().filter(|model| {
            value.eq_ignore_ascii_case(&model.id)
                || value.eq_ignore_ascii_case(&scoped_model_key(model))
        });
        let mut found = false;
        for model in matching {
            found = true;
            push_unique(&mut normalized, scoped_model_key(model));
        }
        if !found {
            push_unique(&mut normalized, value);
        }
    }
    normalized
}

fn push_unique(values: &mut Vec<String>, value: String) {
    if !values
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(&value))
    {
        values.push(value);
    }
}
