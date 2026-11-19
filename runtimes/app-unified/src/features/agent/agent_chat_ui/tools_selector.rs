use crate::language::{self, Language};
use app_agent::ChatToolState;
use eframe::egui;

pub(super) enum ToolsSelectorAction {
    Retry,
    Apply(Vec<String>),
}

#[derive(Default)]
pub(super) struct ToolsSelector {
    open: bool,
    loading: bool,
    saving: bool,
    load_failed: bool,
    save_failed: bool,
    available: Vec<String>,
    current: Vec<String>,
    draft: Vec<String>,
}

impl ToolsSelector {
    pub fn open(&mut self) {
        self.open = true;
        self.loading = true;
        self.saving = false;
        self.load_failed = false;
        self.save_failed = false;
        self.available.clear();
        self.current.clear();
        self.draft.clear();
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn is_loading(&self) -> bool {
        self.loading
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn loaded(&mut self, state: ChatToolState) {
        self.loading = false;
        self.saving = false;
        self.load_failed = false;
        self.save_failed = false;
        self.available = state.available;
        self.current = state.active;
        self.draft.clone_from(&self.current);
    }

    pub fn load_failed(&mut self) {
        self.loading = false;
        self.load_failed = true;
    }

    pub fn save_failed(&mut self) {
        self.saving = false;
        self.save_failed = true;
    }

    pub fn save_succeeded(&mut self, state: ChatToolState) {
        self.loaded(state);
        self.open = false;
    }

    pub fn show(
        &mut self,
        context: &egui::Context,
        language: Language,
    ) -> Option<ToolsSelectorAction> {
        if !self.open {
            return None;
        }

        let mut window_open = true;
        let mut action = None;
        egui::Window::new(language::text(language, "agent_chat_command_tools_title"))
            .id(egui::Id::new("agent_chat_tools_selector"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .open(&mut window_open)
            .show(context, |ui| {
                ui.label(language::text(
                    language,
                    "agent_chat_command_tools_description",
                ));

                if self.loading {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(language::text(language, "agent_chat_command_tools_loading"));
                    });
                } else if self.load_failed {
                    ui.label(language::text(
                        language,
                        "agent_chat_command_tools_load_failed",
                    ));
                    if ui
                        .button(language::text(language, "agent_chat_command_tools_retry"))
                        .clicked()
                    {
                        self.loading = true;
                        self.load_failed = false;
                        action = Some(ToolsSelectorAction::Retry);
                    }
                } else {
                    let mut shown = 0usize;
                    for name in app_agent::pi_tools_selector_names() {
                        if !self
                            .available
                            .iter()
                            .any(|available| available.as_str() == *name)
                        {
                            continue;
                        }
                        shown += 1;
                        let mut enabled = self.draft.iter().any(|active| active.as_str() == *name);
                        if ui.checkbox(&mut enabled, *name).changed() {
                            if enabled {
                                if !self.draft.iter().any(|active| active.as_str() == *name) {
                                    self.draft.push((*name).to_owned());
                                }
                            } else {
                                self.draft.retain(|active| active.as_str() != *name);
                            }
                        }
                    }
                    if shown == 0 {
                        ui.label(language::text(
                            language,
                            "agent_chat_command_tools_unavailable",
                        ));
                    }
                    if self.save_failed {
                        ui.colored_label(
                            ui.visuals().error_fg_color,
                            language::text(language, "agent_chat_command_tools_save_failed"),
                        );
                    }
                    if self.saving {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(language::text(language, "agent_chat_command_tools_saving"));
                        });
                    }

                    ui.horizontal(|ui| {
                        let apply_enabled = !self.saving && shown > 0;
                        if ui
                            .add_enabled(
                                apply_enabled,
                                egui::Button::new(language::text(
                                    language,
                                    "agent_chat_command_tools_apply",
                                )),
                            )
                            .clicked()
                        {
                            if same_tool_names(&self.draft, &self.current) {
                                self.open = false;
                            } else {
                                self.saving = true;
                                self.save_failed = false;
                                action = Some(ToolsSelectorAction::Apply(self.draft.clone()));
                            }
                        }
                        if ui
                            .add_enabled(
                                !self.saving,
                                egui::Button::new(language::text(
                                    language,
                                    "agent_chat_command_tools_cancel",
                                )),
                            )
                            .clicked()
                        {
                            self.open = false;
                        }
                    });
                }
            });

        if !window_open {
            self.open = self.saving;
        }
        action
    }
}

fn same_tool_names(left: &[String], right: &[String]) -> bool {
    left.len() == right.len() && left.iter().all(|name| right.contains(name))
}
