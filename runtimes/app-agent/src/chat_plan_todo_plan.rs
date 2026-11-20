#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatPlanTodoPlan {
    pub text: String,
    pub active: bool,
    pub expanded: bool,
}
