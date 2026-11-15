#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatExtensionRenderResult {
    pub key: String,
    pub text: String,
    pub markdown: bool,
}
