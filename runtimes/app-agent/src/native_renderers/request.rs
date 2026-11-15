use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatExtensionRenderKind {
    Markdown,
    Message,
    Entry,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatExtensionRenderRequest {
    pub key: String,
    pub kind: ChatExtensionRenderKind,
    pub payload: Value,
}
