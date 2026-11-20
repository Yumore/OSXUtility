use crate::extension_diagnostic::ChatExtensionDiagnostic;
use crate::extension_diagnostic_kind::ChatExtensionDiagnosticKind;
use rpi_extensions::PluginDiagnostics;
use std::sync::Mutex;

const MAX_DIAGNOSTICS: usize = 32;
const MAX_DIAGNOSTIC_CHARS: usize = 512;

#[derive(Default)]
pub(crate) struct ExtensionDiagnosticBuffer {
    entries: Mutex<Vec<ChatExtensionDiagnostic>>,
}

impl ExtensionDiagnosticBuffer {
    pub(crate) fn snapshot(&self) -> Vec<ChatExtensionDiagnostic> {
        self.entries
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    fn push(&self, kind: ChatExtensionDiagnosticKind, message: &str) {
        let message = message
            .chars()
            .take(MAX_DIAGNOSTIC_CHARS)
            .map(|character| {
                if character.is_control() {
                    ' '
                } else {
                    character
                }
            })
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if message.is_empty() {
            return;
        }

        let mut entries = self
            .entries
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if entries.len() < MAX_DIAGNOSTICS {
            entries.push(ChatExtensionDiagnostic { kind, message });
        }
    }
}

impl PluginDiagnostics for ExtensionDiagnosticBuffer {
    fn warn(&self, message: &str) {
        self.push(ChatExtensionDiagnosticKind::Warning, message);
    }

    fn unsupported(&self, message: &str) {
        self.push(ChatExtensionDiagnosticKind::Unsupported, message);
    }
}
