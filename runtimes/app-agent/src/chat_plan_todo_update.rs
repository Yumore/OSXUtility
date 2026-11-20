use crate::{ChatPlanTodoItem, ChatPlanTodoPlan};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatPlanTodoUpdate {
    Plan {
        text: String,
        active: bool,
        expanded: Option<bool>,
    },
    Todos(Vec<ChatPlanTodoItem>),
}

impl ChatPlanTodoUpdate {
    pub(crate) fn apply_to(self, state: &mut crate::ChatPlanTodoState) {
        match self {
            Self::Plan {
                text,
                active,
                expanded,
            } => {
                let expanded = expanded
                    .or_else(|| state.plan.as_ref().map(|plan| plan.expanded))
                    .unwrap_or(false);
                state.plan = Some(ChatPlanTodoPlan {
                    text,
                    active,
                    expanded,
                });
            }
            Self::Todos(items) => state.todos = Some(items),
        }
    }
}
