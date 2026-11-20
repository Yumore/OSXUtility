# Task Plan: pi-rust plan/todo summaries and branch restore

## Goal
Map pinned pi-rust plan-mode and todo state into one current Material summary, updating it from successful tool/`/plan` results and restoring the active branch's latest snapshots after startup, navigation, and fork.

## Next Step
Commit the reviewed Batch 94 changes and push them with the explicitly requested migration code update.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm pinned plan/todo payloads and custom entry kinds
- [x] Verify Material currently has only generic tool cards and filters plan/todo custom history
- [x] Record inherited worktree changes that must remain untouched
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Map startup, compaction, navigation, fork, live tool results, and `/plan` command update paths
- [x] Define typed update and snapshot payloads with explicit size bounds
- [x] Define a single Material panel state reducer and branch/session reset behavior
- **Status:** complete

### Phase 3: Implementation
- [x] Add app-agent typed plan/todo state and live update events
- [x] Restore latest active-branch custom entries on startup/navigation/fork and compaction
- [x] Add one bounded Material summary panel with Simplified Chinese, Traditional Chinese, and English text
- [x] Keep failed/malformed updates on the generic tool/command error path
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused Rust formatting and `git diff --check`
- [x] Run locked offline macOS host Cargo check
- [x] Independently review branch isolation, update ordering, size limits, and failure behavior
- [x] Do not run tests
- **Status:** complete

### Phase 5: Delivery
- [x] Update Pi integration demand/log and migration status
- [x] Report validation limits and stage only Batch 94 paths for delivery
- [ ] Commit one local Batch 94 commit and push it to the requested remote
- **Status:** review complete; delivery in progress

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Plan text is capped at 32 KiB and 256 lines; todo snapshots at 200 rows, 2 KiB per label, 32 bytes per status, and 64 KiB aggregate. | Bounds extension-controlled text before it crosses into the UI and keeps summary layout predictable. |
| Keep one `ChatPlanTodoState` containing optional plan and todo snapshots; live events carry typed partial updates that merge into that state. | Matches upstream's one-current-panel-per-kind behavior while preserving both current summaries. |
| Restore at most the latest active-ancestry entry for each supported custom type, then replay those candidates by sequence. | Mirrors pinned pi-rust and ensures the legacy `todo-state` only wins when its sequence is newer than `todo`. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
