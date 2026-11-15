#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatOAuthProvider {
    pub id: String,
    pub plugin: String,
    pub name: String,
    pub description: String,
    pub connected: bool,
}
