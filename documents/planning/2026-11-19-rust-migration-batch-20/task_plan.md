# Task Plan: Rust Migration Batch 20 - Cross-Product Parity

Use this file as the durable roadmap for the task. Create it before complex work and keep it current as phases change.

## Goal

Continue the whole-project migration to Rust while preserving the shared egui + Material UI, Windows/macOS/Linux behavior, feature parity, and safe legacy-removal gates.

## Next Step

Commit the reviewed feature changes and their documentation separately, push the batch, then verify the remote head and clean worktree.

## Current Phase

Phase 5: Delivery

## Phases

Break the task into three to seven verifiable phases. Use only `pending`, `in_progress`, or `complete` for each status and update the value when work advances.

### Phase 1: Requirements & Discovery

- [x] Revalidate the remote branch, worktree, prior migration notes, and active long-term goal.
- [x] Select separate feature domains with source-proven parity gaps.
- [x] Record evidence and boundaries in `findings.md`.
- **Status:** complete

### Phase 2: Planning & Structure

- [x] Define independent lanes for Windows Kudu MRU, macOS non-SQLite security parity, and pi-rust loader/runtime diagnostics; root owns Android `status-json` parity and integration.
- [x] Record selected slices, dependencies, and validation scope.
- [x] Keep all planning artifacts under `documents/planning/`.
- **Status:** complete

### Phase 3: Implementation

- [x] Implement source-proven Rust behavior while preserving platform boundaries.
- [x] Do not remove legacy sources without per-feature parity and reachability evidence.
- **Status:** complete

### Phase 4: Testing & Verification

- [x] Independently review integrated code and affected runtime paths.
- [x] Run non-test validation (formatting, diff checks, scoped compile) appropriate to changed code.
- [x] Record what was not verified; tests remain opt-in unless requested.
- **Status:** complete

### Phase 5: Delivery

- [x] Update engineering demand/log documents and planning records.
- [ ] Commit features and documentation separately; push under standing authorization.
- [ ] Verify remote head and worktree.
- **Status:** in_progress

## Key Questions

1. Which remaining implementation gaps have a bounded, safe API contract and authoritative upstream evidence?
2. Which unresolved areas are blocked by missing identity, cancellation, dispatch, or lifecycle contracts?

## Decisions Made

Record significant choices and the reason for each one.

| Decision | Rationale |
|----------|-----------|
| Keep the migration objective whole-project and active across batches. | A complete migration cannot be inferred from a batch of features or source counts. |
| Delegate source-disjoint discovery and implementation lanes. | The user explicitly asked to use parallel subtasks for continuing Rust migration. |
| Preserve legacy components until per-feature parity and reachability are proven. | Prevents deleting behavior that remains active or has no Rust equivalent. |

## Errors Encountered

Record each distinct error, the attempt number, and the resolution. Change the approach before retrying a failed action.

| Error | Attempt | Resolution |
|-------|---------|------------|
| Planning initializer defaults to `.planning/`, conflicting with repository `AGENTS.md`. | 1 | Initialized the templates directly under `documents/planning/`; recorded the compatibility choice in findings. |
| Several multi-file documentation patches had stale context after partial application. | 1 | Inspected the exact current content and used targeted replacements or appends; verified the resulting schema and migration records. |
| The initial Machunt scanner review found two unused imports. | 1 | Removed them and repeated the host Cargo check; the warnings no longer appear. |

## Notes

- Update phase status as work progresses: `pending` to `in_progress` to `complete`.
- Re-read the goal and next step before major decisions.
- Log errors promptly so failed approaches are not repeated.
