# Task Plan: Rust Migration Batch 68 - Kudu Performance Diagnostics

## Goal
Migrate the reachable Kudu Performance Diagnostics feature into the unified Rust egui + Material app with cross-platform capture, session management/export, and the consent-based Cloud analysis lifecycle. Preserve source behavior and keep upstream sources until parity and reachability are verified.

## Full Objective
Continue the project-wide Rust migration, preserve platform behavior and feature parity, and remove first-party legacy components only after parity and reachability reviews. This feature migration does not complete the project-wide objective.

## Current Phase
Phase 6 - Verification and delivery

## Phases

### Phase 1: Source and platform audit
- [x] Verify the feature is reachable in the pinned Kudu renderer and absent from current Rust crates/UI.
- [x] Trace upstream recording, persisted session, privacy, capability, consent, upload, refresh, deletion, and export behavior.
- [x] Confirm Rust credential, secure storage, metrics, navigation, and localization seams for the supported Windows/macOS/Linux app targets.
- **Status:** complete; Windows/Linux runtime validation remains unavailable on this macOS host.

### Phase 2: Architecture and parity contract
- [x] Define a typed, bounded Rust model and strict validators matching the upstream schema.
- [x] Define cross-platform sampler, encrypted session store, serialized controller, and fixed-endpoint Cloud adapter seams.
- [x] Define UI state transitions, explicit upload preview/consent, process collection controls, and localized messages.
- **Status:** complete

### Phase 3: Core model and sampler
- [x] Port versioned recording/session/report models, strict bounds, upload allow-list projection, and summary statistics.
- [x] Port one-second capture for 120/300/900 seconds with optional, sparse top-five process samples and safe cancellation.
- **Status:** complete; metric definitions differ slightly by OS and are recorded in findings.

### Phase 4: Storage and Cloud lifecycle
- [x] Persist encrypted, bounded sessions; recover interrupted records; preserve pin/delete and Cloud-reference rules.
- [x] Port capability query, fixed-origin bounded requests, response validation, upload preview digest/account binding, and consent-before-request behavior.
- [x] Port refresh, Cloud deletion, and local export while excluding local notes and credentials from uploads.
- **Status:** implemented; macOS host compile passes, but Cloud/network behavior remains unexercised.

### Phase 5: Unified Material UI
- [x] Add the feature route/navigation, capture flow, recording details/history, report display, process table, and all user actions.
- [x] Add matching Simplified Chinese, Traditional Chinese, and English strings; show loading/errors without blocking the UI thread.
- **Status:** implemented; visual/runtime verification remains pending.

### Phase 6: Verification and delivery
- [x] Run focused Rust formatting and `git diff --check`; locked offline host compile passed after the final sampler warning cleanup.
- [x] Independently review privacy bounds, failure/partial states, and cross-platform cfg/reachability; incorporate the follow-up audit findings.
- [ ] Update the migration demand/logger, commit one scoped batch, push under existing authorization, and verify remote synchronization.
- **Status:** delivery in progress; final diff review and remote synchronization pending

## Validation Limits
- Do not run tests unless explicitly requested.
- Do not connect to the Cloud endpoint, upload recordings, query process lists for a live recording, or perform destructive Cloud actions during validation.
- Do not claim Windows/macOS/Linux runtime parity from a host compile.
