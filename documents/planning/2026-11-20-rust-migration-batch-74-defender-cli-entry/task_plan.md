# Task Plan: Rust Migration Batch 74 - Defender CLI Entry

## Goal

Make the Rust `antidefender-cli.exe` the documented Windows maintenance CLI entrypoint and remove the first-party PowerShell argument-forwarding wrapper after parity and reachability review.

## Next Step

Continue the project-wide Rust parity audit; do not treat this adapter cleanup as completion of the Windows PowerShell or whole-project migration.

## Current Phase

Phase 5 - Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm clean synchronized baseline.
- [x] Inspect wrapper implementation, Rust mode parser/dispatcher, build output, and repository references.
- [x] Reconcile current user-facing examples and source hash manifest.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define direct Rust CLI examples that preserve the documented mode and parameter semantics.
- [x] Keep historical/archive records distinguishable from current invocation guidance.
- **Status:** complete

### Phase 3: Implementation
- [x] Update current Windows maintenance CLI documentation to invoke `antidefender-cli.exe` directly.
- [x] Remove the PowerShell argument-forwarding wrapper and stale tracked hash entry.
- [x] Update the existing static hygiene script to stop opening the removed wrapper.
- **Status:** complete

### Phase 4: Verification & Independent Review
- [x] Compare every former wrapper mode with the Rust parser and dispatch table.
- [x] Verify no current product, build, or release path references the wrapper.
- [x] Run source/doc consistency checks and `git diff --check`; do not run tests unless requested.
- **Status:** complete

### Phase 5: Delivery
- [x] Update the project demand and logger records.
- [x] Independently review the focused diff.
- [x] Create one focused local commit for the batch.
- [ ] Push using the user's existing authorization and verify remote synchronization.
- **Status:** in progress

## Scope Boundaries

- The Cargo-built CLI, PowerShell build bootstrap, archived scripts, and third-party/vendor sources are not rewritten in this batch.
- Historical documents may retain accurate dated descriptions; current user instructions must point to the Rust CLI.
- Windows execution/build validation is unavailable on this macOS host and must not be claimed.
