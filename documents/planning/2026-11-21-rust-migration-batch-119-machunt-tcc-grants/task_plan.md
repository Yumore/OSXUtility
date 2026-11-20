# Task Plan: Rust Migration Batch 119 Machunt TCC Grants

Use this file as the durable roadmap for the task. Create it before complex work and keep it current as phases change.

## Goal

Migrate Machunt section 15 grant enumeration to bounded, read-only Rust queries, display available service/application grants, report query coverage, and preserve grants as informational review data.

## Next Step

Commit the reviewed Batch 119 files, push to the authorized remote, and verify branch synchronization.

## Current Phase

Phase 5: Delivery

## Phases

Break the task into three to seven verifiable phases. Use only `pending`, `in_progress`, or `complete` for each status and update the value when work advances.

### Phase 1: Requirements & Discovery

- [x] Confirm the Rust and retained Bash section 15 behaviors
- [x] Review process timeout/output bounds and report/UI rendering
- [x] Record privacy and database-read safety boundaries in findings.md
- **Status:** complete

### Phase 2: Planning & Structure

- [x] Use a fixed executable and fixed SQL; pass paths as argv, never through a shell
- [x] Bound query time, output bytes, displayed rows, and note lengths
- [x] Keep grants informational and represent failed coverage as INCOMPLETE
- **Status:** complete

### Phase 3: Implementation

- [x] Query available User and, when privileged, System TCC databases in read-only mode
- [x] Add bounded service/application grant rows and structured coverage status
- [x] Preserve existing missing-tool/unreadable-database scoring behavior
- **Status:** complete

### Phase 4: Testing & Verification

- [x] Run focused formatting, `git diff --check`, plan validation, and locked offline macOS host Cargo check
- [x] Independently review read-only behavior, malformed/partial output, redaction, and row limits
- [x] Record unrun live TCC, GUI, and non-macOS validation
- **Status:** complete

### Phase 5: Delivery

- [ ] Stage only Batch 119 Rust and documentation changes
- [ ] Create one local commit, push under existing authorization, and verify synchronization
- **Status:** in_progress

## Key Questions

1. Does Rust currently enumerate permission grants? No; it checks only sqlite3 availability and DB readability.
2. Should grants change risk score? No; the source treats them as informational and asks the user to review unknown apps.
3. What should happen on failed/partial queries? Preserve any valid rows, mark coverage INCOMPLETE, and prevent incomplete JSON output.

## Decisions Made

Record significant choices and the reason for each one.

| Decision | Rationale |
|----------|-----------|
| Keep grant rows informational. | The Bash source lists grants without severity deductions; a permission grant alone is not a threat. |
| Execute fixed read-only SQLite queries without a shell. | Avoid database writes, shell interpolation, and unbounded output. |
| Preflight SQLite header versions and existing WAL sidecars before read-only queries. | Skip WAL databases without readable sidecars to prevent SQLite from creating auxiliary files. |

## Errors Encountered

Record each distinct error, the attempt number, and the resolution. Change the approach before retrying a failed action.

| Error | Attempt | Resolution |
|-------|---------|------------|
| Planning template replacement mismatch | 1 | Re-read initialized wording and retry with the correct template text. |
| Combined UI and language patch could not find an unrelated insertion anchor | 1 | Split the patch by file and anchor each edit to the current function bodies. |
| Multi-hunk TCC type-separation patch could not match a rustfmt-adjusted context | 1 | Re-read exact current ranges and split type extraction into small patches. |
| Cargo check could not resolve the `grant` child module at its initial nested path | 1 | Move the module file to the path rustc reports for the explicit parent module path, then recompile. |
| Planning patch for the WAL safety finding used a decision row that does not exist in task_plan.md | 1 | Record the external behavior in findings.md and add a concise decision using the exact current table anchor. |

## Notes

- Update phase status as work progresses: `pending` to `in_progress` to `complete`.
- Re-read the goal and next step before major decisions.
- Log errors promptly so failed approaches are not repeated.
