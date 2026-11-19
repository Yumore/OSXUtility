# Findings & Decisions

## Requirements

- Pinned pi-rust `/trust` defaults to `yes`; accepted values are `yes|y|true`, `no|n|false`, and `clear|reset|none`.
- The decision is saved against the current project path in pi-rust's trust store.
- Material already reconnects the current Agent session when the workspace trust checkbox changes.
- Workspace trust does not replace native extension file approval or tool-call approval.

## Existing Implementation

- `rpi-cli::config::set_project_trust(path, Option<bool>)` implements atomic trust persistence and clearing.
- `app-agent::workspace_is_trusted` maps unspecified trust to false; `set_workspace_trust` currently only exposes boolean decisions.
- The Material chat panel has a per-workspace trust checkbox and restarts the session after successfully writing it.
- `trust` is already reserved from extension slash-command dispatch but currently shows the unsupported built-in notice.
- Upstream pi-rust commit `668d7d7b570954715f7781bf22e005ad83d51b2e` is MIT licensed.

## Scope

- This slice adds the native command and a three-state trust store facade.
- It does not change extension approval lists, tool confirmations, or workspace path selection.
