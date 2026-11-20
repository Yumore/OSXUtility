# Task Plan: Kudu schedule history trigger origin

## Goal
Record user-triggered “Run now” Kudu scans as manual in scan history on Windows and POSIX while preserving scheduled-run history and old trigger deserialization.

## Next Step
Continue with the next verified Rust migration gap; the project-wide migration remains open.

## Current Phase
Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm the existing history contract and schedule runner behavior
- [x] Verify “Run now” is tracked as a manual trigger by both platform providers
- [x] Document compatibility and platform constraints in findings.md
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Scope the change to trigger origin and history classification
- **Status:** complete

### Phase 3: Implementation
- [x] Carry scheduled/manual origin through the shared trigger
- [x] Persist the origin to both POSIX and Windows scan history
- [x] Keep older serialized triggers defaulting to scheduled
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Run focused formatting and diff checks
- [x] Run locked offline macOS host Cargo check
- [x] Review cross-platform code and inspect Windows target availability
- **Status:** complete

### Phase 5: Delivery
- [x] Update demand and migration logger
- [x] Commit and push this focused batch
- [x] Verify `main == origin/main` and a clean worktree
- **Status:** complete

## Decisions Made
| Decision | Rationale |
|----------|-----------|
| Add `scheduled` to `KuduScheduleRunTrigger` | Both schedule providers already know whether a queued run came from the manual Run now action. |
| Default missing serialized `scheduled` to `true` | Preserves the previous history classification for trigger payloads created before this field existed. |
| Keep manual and scheduled runs in the existing scan-history store | Both are executions of a saved schedule and share the same scan summary schema. |

## Errors Encountered
| Error | Resolution |
|-------|------------|
| Initial multi-file patch failed to match a source hunk | Split the patch into smaller per-file edits and verified all call sites. |
