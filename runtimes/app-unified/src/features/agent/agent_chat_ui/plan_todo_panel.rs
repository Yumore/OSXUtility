use crate::agent_markdown_view::MarkdownMessage;
use crate::language::{self, Language};
use app_agent::{ChatPlanTodoPlan, ChatPlanTodoState};
use app_material::ThemeMode;
use eframe::egui::{self, RichText};

#[derive(Default)]
pub(crate) struct PlanTodoPanel {
    state: ChatPlanTodoState,
    rendered_plan_text: Option<String>,
    rendered_plan: Option<MarkdownMessage>,
    requested_plan_open: Option<bool>,
}

impl PlanTodoPanel {
    pub(crate) fn set_state(&mut self, state: ChatPlanTodoState) {
        let previous_expanded = self.state.plan.as_ref().map(|plan| plan.expanded);
        let next_expanded = state.plan.as_ref().map(|plan| plan.expanded);
        if previous_expanded != next_expanded {
            self.requested_plan_open = next_expanded;
        }
        let next_plan_text = state.plan.as_ref().map(|plan| plan.text.as_str());
        if self.rendered_plan_text.as_deref() != next_plan_text {
            self.rendered_plan_text = next_plan_text.map(str::to_owned);
            self.rendered_plan = self.rendered_plan_text.as_deref().map(|text| {
                let mut markdown = MarkdownMessage::new();
                markdown.set_content(text);
                markdown
            });
        }
        self.state = state;
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, theme: ThemeMode, language: Language) {
        if self.state.plan.is_none() && self.state.todos.is_none() {
            return;
        }
        let requested_plan_open = self.requested_plan_open.take();
        crate::material_card(ui, theme, |ui| {
            ui.strong(language::text(language, "agent_chat_plan_todo_title"));
            if let Some(plan) = &self.state.plan {
                show_plan(
                    ui,
                    plan,
                    self.rendered_plan.as_ref(),
                    requested_plan_open,
                    language,
                );
            }
            if let Some(todos) = &self.state.todos {
                ui.add_space(4.0);
                ui.strong(language::text(language, "agent_chat_plan_todo_tasks"));
                egui::ScrollArea::vertical()
                    .id_salt("agent_chat_current_todos")
                    .max_height(240.0)
                    .show(ui, |ui| {
                        for item in todos {
                            ui.horizontal_wrapped(|ui| {
                                let completed = item.status == "completed";
                                let marker = if completed { "✓" } else { "•" };
                                ui.label(RichText::new(marker).strong());
                                let text = RichText::new(&item.text);
                                let text = if completed {
                                    text.strikethrough()
                                } else {
                                    text
                                };
                                ui.add(egui::Label::new(text).selectable(true));
                                ui.weak(todo_status_label(&item.status, language));
                            });
                        }
                    });
            }
        });
    }
}

fn show_plan(
    ui: &mut egui::Ui,
    plan: &ChatPlanTodoPlan,
    markdown: Option<&MarkdownMessage>,
    requested_open: Option<bool>,
    language: Language,
) {
    ui.horizontal(|ui| {
        ui.strong(language::text(language, "agent_chat_plan_todo_plan"));
        ui.weak(language::text(
            language,
            if plan.active {
                "agent_chat_plan_todo_active"
            } else {
                "agent_chat_plan_todo_complete"
            },
        ));
    });
    egui::CollapsingHeader::new(language::text(
        language,
        "agent_chat_plan_todo_plan_details",
    ))
    .id_salt("agent_chat_current_plan")
    .default_open(plan.expanded)
    .open(requested_open)
    .show(ui, |ui| {
        if let Some(markdown) = markdown {
            egui::ScrollArea::vertical()
                .id_salt("agent_chat_current_plan_text")
                .max_height(320.0)
                .show(ui, |ui| markdown.show_selectable(ui, language));
        }
    });
}

fn todo_status_label(status: &str, language: Language) -> String {
    let key = match status {
        "pending" => Some("agent_chat_plan_todo_pending"),
        "in_progress" => Some("agent_chat_plan_todo_in_progress"),
        "completed" => Some("agent_chat_plan_todo_complete"),
        _ => None,
    };
    key.map(|key| language::text(language, key).to_owned())
        .unwrap_or_else(|| status.to_owned())
}
