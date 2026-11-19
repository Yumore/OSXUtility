# Task Plan: Rust Migration Batch 52 - Pi Trust Command

## Goal

Map pinned pi-rust `/trust [yes|no|clear]` to the Material Agent's current-workspace trust store, reusing the existing trust-aware session restart path.

## Current Phase

Phase 4: Testing & Verification

## Phases

### Phase 1: Requirements & Discovery
- [x] Inspect the pinned upstream trust command, Rust trust store API, and Material workspace-trust flow.
- [x] Confirm how clear/no decisions affect the current runtime session and when a restart is needed.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Preserve upstream aliases and default-to-yes behavior.
- [x] Keep workspace trust separate from per-extension approvals and per-tool approvals.
- **Status:** complete

### Phase 3: Implementation
- [x] Add a trust-decision API that can persist true, false, or cleared state.
- [x] Route `/trust [yes|no|clear]` through the existing trust store and restart only when effective trust changes.
- [x] Add localized help, autocomplete, usage, busy, and result messages.
- [x] Update demand and logger records.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused Rust 2021 formatting, localization inspection, `git diff --check`, and plan validation.
- [x] Run one locked offline macOS host Cargo check; do not run tests unless requested.
- [x] Independently review decision aliases, failure handling, and restart behavior.
- **Status:** complete

### Phase 5: Delivery
- [x] Commit the reviewed slice and supporting documentation.
- [x] Push under standing user authorization and verify local/remote state.
- [x] Report remaining Rust migration gaps.
- **Status:** complete

## Decisions

| Decision | Rationale |
|----------|-----------|
| Persist `clear` as a removed decision while treating it as untrusted in the running app. | This preserves pi-rust's distinction between no decision and explicit false while retaining the app's safe default. |
| Restart the Agent only when effective trust changes. | Trust affects loaded project settings/resources and approved native extensions; the existing Material toggle reconnects on such changes. |
| Keep extension and tool approvals independent. | Workspace trust alone must not grant native extension or per-call tool approval. |

## Errors Encountered

| Error | Attempt | Resolution |
|-------|---------|------------|
| Focused `rustfmt --check` found three formatting differences in edited files. | 1 | Ran Rust 2021 `rustfmt` on the six touched Rust files and reran the check successfully. |
