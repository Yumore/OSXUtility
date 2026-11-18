# Task Plan: Rust Migration Batch 2

## Goal

Complete and independently review four isolated Rust migration slices while preserving behavior and retaining legacy components whose parity or reachability is unresolved.

## Next Step

Batch 2 was committed as `3dce0b67` and pushed; `origin/main` and the local worktree were verified clean. Continue with batch 3.

## Current Phase

Phase 5

## Phases

### Phase 1: Requirements & Discovery
- [x] Confirm user request and repository constraints
- [x] Check working tree and prior migration plan
- [x] Record each lane's evidence and migration gap
- **Status:** complete

### Phase 2: Planning & Structure
- [x] Assign four non-overlapping work areas
- [x] Record implementation boundaries and acceptance criteria
- **Status:** complete

### Phase 3: Implementation
- [x] Complete the four worker lanes: Store and POSIX cache gaps fixed; Hosts and PowerShell runtime audited with no confirmed live gap
- [x] Keep shared planning and project documents coordinator-owned
- **Status:** complete

### Phase 4: Testing & Verification
- [x] Review each diff independently for parity, reachability, and regressions
- [x] Run appropriate static checks and locked/offline macOS compile; no tests were requested
- **Status:** complete

### Phase 5: Delivery
- [x] Update planning, demand, and logger records
- [ ] Commit only reviewed migration changes
- [ ] Push under the user's standing migration authorization and confirm remote state
- **Status:** pending

## Key Questions

1. Which legacy components have complete Rust parity and no live references?
2. Which four isolated gaps can be completed without premature source deletion?

## Decisions Made

| Decision | Rationale |
|----------|-----------|
| Keep one coordinator-owned plan; workers report findings and edit disjoint product files | Avoid conflicting planning records while subtasks share one checkout. |
| Gate legacy deletion on behavior parity and reference/package reachability | The goal is complete migration, not indiscriminate source removal. |
| Do not add or run tests without a user request | Follow the supplied AGENTS.md. |

## Errors Encountered

| Error | Attempt | Resolution |
|-------|---------|------------|
| Skill initializer wrote to its fixed `.planning/` root | 1 | Removed only the generated files and recreated the plan under `documents/planning/` per AGENTS.md. |
| Patch context did not match template tables | 1 | Recreated the task documents from the required template structure with direct file writes. |

## Notes

- Overall migration remains active after this batch.
- Distinguish static checks, compilation, runtime, and UI validation in the final report.
