use crate::extension_diagnostic_kind::ChatExtensionDiagnosticKind;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatExtensionDiagnostic {
    pub kind: ChatExtensionDiagnosticKind,
    pub message: String,
}
