# Task Plan: Rust Migration Batch 34 - Pi Material `/reload`

## Goal

Expose pi-rust's `/reload` built-in in Material chat by invoking the existing bounded resource reload path, opening its status panel, and preserving the UI's idle-only behavior.

## Next Step

Start the next audited parity slice in a new task-specific planning directory. The full migration remains active.

## Current Phase

Complete

## Phases

### Phase 1: Requirements & Discovery

- [x] Verify `/reload` is a reserved Pi built-in currently reported as unsupported.
- [x] Trace `ChatClient::reload_resources`, the existing Resources panel action/status, and slash command dispatch.
- [x] Preserve idle-only reload semantics and full-project migration objective.
- **Status:** complete

### Phase 2: Planning & Structure

- [x] Reuse the existing reload request and result handling rather than introducing a second reload mechanism.
- [x] Open the Resources panel after slash dispatch so progress and warning details remain visible.
- [x] Add the command to autocomplete and `/help`; support all three locales.
- **Status:** complete

### Phase 3: Implementation

- [x] Dispatch `/reload` only when the chat is idle; otherwise show the existing idle-only warning.
- [x] Reuse the existing loading/result status and add localized command help text.
- [x] Keep attached-file slash dispatch behavior consistent with other local commands.
- **Status:** complete

### Phase 4: Verification

- [x] Run focused Rust formatting/localization/static checks and locked offline macOS host Cargo check; do not run tests.
- [x] Review duplicate/re-entrant reload handling and command/help consistency.
- [x] Separate host compile evidence from GUI/runtime behavior.
- **Status:** complete

### Phase 5: Delivery

- [x] Update existing Pi and cross-platform migration demand/logger records.
- [x] Commit and push under standing authorization; verify remote/worktree state.
- [x] Record the continuation point; overall migration remains incomplete.
- **Status:** complete

### Delivery Record

- Feature and documentation commit: `0f3a57c5` (`feat(migration): add Pi Material reload command`), pushed to `origin/main`.
- Remote comparison after push: `HEAD == origin/main`; worktree was clean at delivery.

## Decisions

| Decision | Rationale |
|----------|-----------|
| Reuse `ChatClient::reload_resources` and the Resources panel result state. | This preserves existing extension approval, lease, and warning behavior. |
| Open the Resources section when `/reload` runs. | Users need the existing spinner and detailed reload outcome without a separate command result implementation. |
| Reject reload during active chat operations with the existing idle-only notice. | The Resources button is already disabled while the chat is busy; slash dispatch must keep the same rule. |
