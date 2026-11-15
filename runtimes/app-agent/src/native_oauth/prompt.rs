#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatOAuthPrompt {
    pub title: String,
    pub url: Option<String>,
    pub instructions: Vec<String>,
}
