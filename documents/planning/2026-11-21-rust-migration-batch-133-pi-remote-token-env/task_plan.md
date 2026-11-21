# Task Plan: Batch 133 pi-rust Remote Token Environment Fallback

## Goal
Close one verified unported `--connect` path: the Material remote session page should use `RPI_SERVER_TOKEN` when the token field is empty, matching the pinned upstream token precedence (`--token` equivalent first, then trimmed non-empty environment value). Preserve the existing secret-handling and three-language UI contract; no server, device, or provider API work is included.

## Next Step
Implement and verify the scoped fallback, then record and deliver the batch.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm the master ledger's remaining CLI/connect audit item and inspect prior pi-rust batches to avoid duplication.
- [x] Confirm upstream `vendor/pi-rust/rpi-cli/src/app.rs` resolves `--token` before a trimmed non-empty `RPI_SERVER_TOKEN`.
- [x] Confirm `AgentRemotePanel::connect` currently uses only the in-memory masked field and already wraps handshake copies in `Zeroizing`.
- [x] Confirm RPC server lifecycle and telemetry switches are documented as intentionally out of scope.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Limit code changes to the Material remote panel, its three-language strings, and batch/master records.
- [x] Preserve the existing panel field value verbatim when the user supplies a non-whitespace token; apply the same trim/empty filter as upstream only to the environment fallback.
- [x] Treat whitespace-only environment values as absent. Empty token remains allowed for unauthenticated endpoints, as in upstream.
- **Status:** complete

### Phase 3: Implementation
- [x] Add a pure token-resolution helper with focused tests.
- [x] Use it in `connect()` and add a discoverable three-language hint near the masked token field.
- [x] Do not persist, log, or expose the environment token or field value.
- **Status:** complete

### Phase 4: Verification
- [x] Run focused Rust 2021 rustfmt check and `git diff --check`.
- [x] Run locked offline macOS Cargo check for the affected app package.
- [x] Confirm no token value is written to configuration, logs, Activity, or exports by this change.
- [x] Record the pre-existing unrelated test-harness compile error without modifying that file.
- **Status:** complete

### Phase 5: Delivery
- [x] Update batch records and the master migration ledger.
- [x] Review the final diff, stage only this batch's files, and leave the pre-existing `.DS_Store` modification untouched.
- [x] Commit and push only after verification passes; record the resulting commit and remote synchronization.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Keep the panel field's exact non-whitespace value. | Existing behavior sends the entered token verbatim; this batch only adds an env fallback and should not alter manual token semantics. |
| Trim and reject empty/whitespace environment values. | This mirrors the pinned upstream `resolve_connect_token` filter. |
| Show a localized hint without displaying the environment value. | The fallback must be discoverable, but the secret must never be rendered or persisted. |
| Do not add an RPC server or telemetry control. | The pinned upstream has no production telemetry callsites, and the server is a separate external extension with a plaintext protocol. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| None yet. | |
