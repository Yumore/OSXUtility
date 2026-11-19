# Task Plan: Rust Migration Batch 23 - Feature Parity

Use this file as the durable roadmap for the task. Create it before complex work and keep it current as phases change.

## Goal

Deliver a bounded set of source-proven Rust feature migrations while preserving egui + Material, three-language UI, platform behavior, and legacy-source deletion gates.

## Next Step

Update the existing demand/logger with exact validation limits, create separate feature/docs commits, push, and verify the remote head.

## Current Phase

Phase 4 - Testing & Verification

## Phases

Break the task into three to seven verifiable phases. Use only `pending`, `in_progress`, or `complete` for each status and update the value when work advances.

### Phase 1: Requirements & Discovery

- [x] Carry forward the active project-wide Rust migration goal and Batch 15 localization correction.
- [x] Verify current branch, remote, worktree, and migration constraints.
- [x] Verify source-proven gaps for the selected Pi, Android CLI, and Cleaner Plus lanes.
- **Status:** complete

### Phase 2: Planning & Structure

- [x] Assign source-disjoint Pi chat, Android CLI, and Cleaner Plus page lanes; root owns shared localization and project documents.
- [x] Keep feature parity/reachability deletion gates and avoid tests unless requested.
- **Status:** complete

### Phase 3: Implementation

- [ ] Implement only confirmed, bounded source-to-Rust parity gaps.
- [ ] Retain legacy/upstream sources until complete parity and reachability reviews pass.
- **Status:** complete

### Phase 4: Testing & Verification

- [x] Independently review changed code and the affected UI/CLI paths.
- [x] Run targeted formatting and diff checks; run one scoped host Cargo check after checking no build is already running.
- [x] Record target-platform/runtime/UI limitations without overstating host validation.
- **Status:** complete

### Phase 5: Delivery

- [x] Update the existing demand/logger and this plan with evidence.
- [x] Commit each reviewed feature separately: `20920aec`, `d29ec26b`, `b1331fc1`.
- [ ] Commit documentation separately, push under standing authorization, and verify the remote head and clean worktree.
- **Status:** in_progress

## Key Questions

Record important questions and replace them with answers as they are resolved.

1. Which source-proven parity gaps can be completed without weakening platform, confirmation, persistence, or recovery contracts?
2. Which legacy sources remain reachable after the batch and therefore must stay?

## Decisions Made

Record significant choices and the reason for each one.

| Decision | Rationale |
|----------|-----------|
| Keep workers within source-disjoint files; root owns localization, documentation, review, and delivery. | Avoid conflicts and preserve one consistent catalog and evidence trail. |

## Errors Encountered

Record each distinct error, the attempt number, and the resolution. Change the approach before retrying a failed action.

| Error | Attempt | Resolution |
|-------|---------|------------|
| Initializer created a temporary `.planning/` plan contrary to repository document policy. | 1       | Moved the selected plan and pointer into `documents/planning/`; removed the empty temporary directory. |

## Notes

- Update phase status as work progresses: `pending` to `in_progress` to `complete`.
- Re-read the goal and next step before major decisions.
- Log errors promptly so failed approaches are not repeated.
