use crate::cli;
use std::path::Path;

/// Read the pi-rust trust decision for a workspace. Unspecified projects are
/// treated as untrusted by the app.
pub fn workspace_is_trusted(workspace: &Path) -> Result<bool, String> {
    cli::config::project_trust_decision(workspace)
        .map(|decision| decision.unwrap_or(false))
        .map_err(|error| error.to_string())
}

/// Persist the user's explicit trust choice in pi-rust's shared trust store.
pub fn set_workspace_trust(workspace: &Path, trusted: bool) -> Result<(), String> {
    set_workspace_trust_decision(workspace, Some(trusted))
}

/// Persist or clear the explicit pi-rust trust decision for a workspace.
pub fn set_workspace_trust_decision(workspace: &Path, trusted: Option<bool>) -> Result<(), String> {
    cli::config::set_project_trust(workspace, trusted).map_err(|error| error.to_string())
}
