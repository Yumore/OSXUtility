# Findings & Decisions

## Requirements
- Revoke file approval so future session reloads and forks cannot re-enable the extension without fresh approval.
- For an already-running Material chat, stop future extension routing after a safe replacement boundary and report when the active session needs a reload/restart.
- Do not directly unload a native dynamic library while any extension callback or snapshot can still reference it.
- Preserve high-level pi-rust session reload, action bridge invalidation, and the user's unrelated `release_package.rs` edit.

## Research Findings
- The demand ledger (`documents/demands/2026-11-15-pi-rust-full-integration.md`, `rpi-extensions`) says revocation currently affects future sessions only; it also says loader/callback diagnostics remain incomplete.
- Before this batch, the settings UI revoked approval through `app_agent::set_native_extension_approval(path, sha256, false)` without notifying active chat clients.
- Before this batch, `app-agent` captured `approved_extensions` when a chat started; `/reload` reused that list and did not reread approvals. Batch 129 refreshes the exact approved set before every Material resource reload.
- Vendored upstream `rpi-cli::session::reload_extension_resources_with_diagnostics` performs a staged resource/session rebuild, invalidates and swaps the action bridge, and pins the old `ExtensionSession` until the swap. For a revocation, app-agent first invalidates the old snapshot and bridge, so the upstream `SessionShutdown` event dispatch sees an inactive snapshot and does not call the revoked plugin.
- B128 is at `512fa05b0e1c74cf72ab1fa92cd22f52b7b567b1`; branch was aligned with origin at discovery. The existing `release_package.rs` edit was already present and is unrelated.
- Native approval removal now broadcasts to every live in-process `ChatClient`; the registry entry is removed when that client shuts down. Removing a stale fingerprint and package updates that remove an old artifact path also trigger reconciliation. Multiple queued notifications are collapsed before reloading.
- Approval reconciliation waits for active OAuth completion and extension-command completion, and requests an active agent prompt to abort. Once idle, it rereads approvals, rebuilds only the explicit approved extension path list, prioritizes reconciliation ahead of queued user commands, and calls the pinned high-level reload.
- If a removed approval cannot be safely reconciled, the app invalidates the old registry active flag and ActionBridge, begins extension background shutdown, and closes that chat worker. In-flight callbacks keep their library alive until they return; the app does not force-unload or terminate native code.
- New approvals are not automatically broadcast; the current manual reload or next session can load them. A reload refreshes approvals regardless, so external changes are observed on manual reload.

## Technical Decisions
| Decision | Rationale |
|----------|-----------|
| Use the upstream safe reload lifecycle as the only candidate for replacing an active extension session. | The extension session owns native library handles and callback snapshots. |
| Fail closed if a revoked extension set cannot be prepared or validated. | Keeping a session with an old approval snapshot would leave revoked native routes available. |

## Issues Encountered
| Issue | Resolution |
|-------|------------|
| Initial plan files contained only the planning skill template. | Replaced the files with batch-specific scope and validated the five-phase format. |

## Resources
- `documents/demands/2026-11-15-pi-rust-full-integration.md`
- `runtimes/app-agent/src/chat.rs`
- `runtimes/app-agent/src/native_extension_trust.rs`
- `runtimes/app-agent/src/native_extension_packages.rs`
- `runtimes/app-unified/src/features/agent/agent_settings_ui.rs`
- `vendor/pi-rust/rpi-cli/src/session.rs`
