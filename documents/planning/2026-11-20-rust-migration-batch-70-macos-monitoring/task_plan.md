# Task Plan: Rust Migration Batch 70 - macOS Monitoring Details

## Goal
Restore the legacy macOS menu-bar detailed memory/process glance and memory-purge action in the Rust menu helper, while retaining the existing Rust monitoring, automation, and egui Material entry points.

## Next Step
No additional Batch 70 implementation remains; whole-project Rust parity work continues in later batches.

## Current Phase
Phase 5 - Delivery

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm the project-wide goal, current branch/remote state, and existing Batch 70 demand record.
- [x] Read the deleted Swift view/service from the commit immediately before their removal.
- [x] Trace the equivalent Rust metrics, process details, menu-bar actions, preferences, and supported platform paths.
- [x] Identify remaining behavior gaps and keep non-macOS UI behavior intact.
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Define a source-backed Rust parity slice and its reachable menu-bar entry point.
- [x] Record the feature and validation boundaries in the existing demand/logger documents.
- **Status:** complete

### Phase 3: Implementation
- [x] Implement the selected monitoring behavior in the Rust macOS tray helper.
- [x] Add or update Simplified Chinese, Traditional Chinese, and English strings.
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting, localization checks, and `git diff --check`.
- [x] Run a locked offline macOS host `cargo check` after confirming no build is active; do not run tests.
- [x] Independently review source parity, platform gating, UI reachability, and unrelated changes.
- **Status:** complete

### Phase 5: Delivery
- [x] Create one scoped commit after review and push under existing user authorization.
- [x] Verify remote synchronization and report runtime/UI validation limits.
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Reconstruct removed Swift behavior from Git history immediately before the deleting commit. | The current tracked workspace has no Swift files, while the demand document names concrete parity gaps. |
| Keep the existing memory timeline, smart suggestions, and purge implementation as the shared Rust source of truth; restore only their missing menu-bar quick-access surface. | Rust already exposes those features in Automation and Monitoring pages, with the purge authorization and process-safety flows in place. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Initial `git show` probes looked for deleted Swift files at the commits that removed them, so paths were absent. | Locate the deleting commits and read the parent revisions instead. |
