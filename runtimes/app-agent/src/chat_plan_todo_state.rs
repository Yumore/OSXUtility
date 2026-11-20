use crate::ChatPlanTodoItem;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatPlanTodoState {
    pub plan: Option<crate::ChatPlanTodoPlan>,
    pub todos: Option<Vec<ChatPlanTodoItem>>,
}
