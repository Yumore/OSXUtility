# Task Plan: Rust Migration Batch 5 (2026-11-19)

Use this file as the durable roadmap for the task. Create it before complex work and keep it current as phases change.

## Goal

Advance the full Rust migration through four independently reviewed feature audits while retaining the existing cross-platform egui Material UI, themes, and three-language support.

## Next Step

This batch is delivered. Continue the full migration from the master plan’s remaining Kudu, Cleaner Plus, and first-party PowerShell gaps.

## Current Phase

Phase 5

## Phases

Break the task into three to seven verifiable phases. Use only `pending`, `in_progress`, or `complete` for each status and update the value when work advances.

### Phase 1: Requirements & Discovery

- [x] Understand user intent
- [x] Identify constraints and requirements
- [x] Document findings in findings.md
- **Status:** complete

### Phase 2: Planning & Structure

- [x] Define three non-overlapping delegated source domains and one coordinator lane
- [x] Create batch plan under documents/planning
- [x] Document migration and cleanup gates
- **Status:** complete

### Phase 3: Implementation

- [x] Resolve each lane as a bounded parity fix or a documented no-gap audit
- [x] Keep third-party sources and compatibility entrypoints until provenance/parity gates pass
- [x] Update demand, logger, and master migration records
- **Status:** complete

### Phase 4: Testing & Verification

- [x] Independently review all changes
- [x] Run formatting, diff checks, and applicable locked Cargo checks
- [x] Record platform and runtime evidence limits
- **Status:** complete

### Phase 5: Delivery

- [x] Stage only batch changes
- [x] Commit and push the authorized batch
- [x] Verify the remote and worktree state
- **Status:** complete

## Key Questions

Record important questions and replace them with answers as they are resolved.

1. Which current upstream feature contract has a concrete live Rust parity gap in each lane?
2. Which Windows/Linux behavior remains impossible to verify on the available macOS target?

## Decisions Made

Record significant choices and the reason for each one.

| Decision | Rationale |
|----------|-----------|
| Keep source cleanup gated on behavior parity, provenance, caller reachability, and release packaging | The full migration objective includes source retirement only after the replacement is evidenced. |
| Treat no-gap audits as valid outcomes and preserve the existing implementation | Avoid speculative code and false full-coverage claims. |

## Errors Encountered

Record each distinct error, the attempt number, and the resolution. Change the approach before retrying a failed action.

| Error | Attempt | Resolution |
|-------|---------|------------|
| Initial task-plan patch anchor did not match the copied template | 1 | Read the template and applied the changes against its exact text. |
| Initial progress-log patch used a non-existent test-table row | 1 | Inspected the file and reapplied against the correct section boundaries. |
| README update used an incorrect duplicated path segment | 1 | Reapplied the patch to the workspace README path. |
| Zsh rejected an unmatched `runtimes/app-unified/src/language*` glob | 1 | Re-ran the localization search with the actual source directory. |
| `git diff --check` found a trailing blank line after the demand log append | 1 | Trimmed the appended file to a single final newline. |
| `rustup` was unavailable in the shell | 1 | Used the successful Cargo check target as the scoped host-validation evidence; did not claim Windows target availability. |

## Notes

- Update phase status as work progresses: `pending` to `in_progress` to `complete`.
- Re-read the goal and next step before major decisions.
- Log errors promptly so failed approaches are not repeated.
