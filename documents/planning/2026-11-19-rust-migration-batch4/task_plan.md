# Task Plan: Rust Migration Batch 4 (2026-11-19)

Use this file as the durable roadmap for the task. Create it before complex work and keep it current as phases change.

## Goal

State the intended end result in one clear sentence.

Deliver four reviewed, bounded Rust parity slices in parallel and integrate their documentation, validation, and delivery into the ongoing cross-platform Rust migration.

## Next Step

Record the single action that should happen next. Update it whenever the active phase or immediate action changes.

Create the single local batch commit, push it to `origin/main`, and verify remote/worktree state.

## Current Phase

Name the phase currently being worked on.

Phase 3

## Phases

Break the task into three to seven verifiable phases. Use only `pending`, `in_progress`, or `complete` for each status and update the value when work advances.

### Phase 1: Requirements & Discovery

- [x] Understand user intent
- [x] Identify constraints and requirements
- [x] Document findings in findings.md
- **Status:** complete

### Phase 2: Planning & Structure

- [x] Define four disjoint work lanes
- [x] Create batch planning structure under documents/planning
- [x] Document decisions with rationale
- **Status:** complete

### Phase 3: Implementation

- [x] Finish coordinator lane for Linux build-and-package
- [x] Integrate three delegated parity slices
- [x] Update demand, logger, and master migration plan
- **Status:** complete

### Phase 4: Testing & Verification

- [x] Independently review all batch changes
- [x] Run formatting, diff checks, and applicable Cargo checks
- [x] Document evidence and unverified platform behavior
- **Status:** complete

### Phase 5: Delivery

- [x] Stage only batch-related files
- [ ] Create one local commit and push authorized changes
- [ ] Verify remote and worktree state
- **Status:** in_progress

## Key Questions

Record important questions and replace them with answers as they are resolved.

1. Which one bounded Linux release path can be integrated without changing the existing package-only CLI contract?
2. Which platform/runtime gaps must remain explicitly unverified on this macOS host?

## Decisions Made

Record significant choices and the reason for each one.

| Decision | Rationale |
|----------|-----------|
| Preserve existing package-only invocation while adding an explicit Rust build mode | Avoid breaking callers and keep target selection explicit. |
| Keep legacy cleanup gated on parity evidence | Current migration inventory still has unresolved first-party PowerShell, Python, and upstream JS/TS scope. |

## Errors Encountered

Record each distinct error, the attempt number, and the resolution. Change the approach before retrying a failed action.

| Error | Attempt | Resolution |
|-------|---------|------------|
| planning-with-files default plan listing looked only under `.planning/` | 1 | Follow the AGENTS.md requirement and keep task plans under `documents/planning/`; use explicit paths. |
| Initial demand-document patch anchor did not exist | 1 | Read the actual document tail and inserted the batch record at the current end. |

## Notes

- Update phase status as work progresses: `pending` to `in_progress` to `complete`.
- Re-read the goal and next step before major decisions.
- Log errors promptly so failed approaches are not repeated.
